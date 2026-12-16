//! Shared HTTP client + helpers. One reqwest client for the whole app,
//! with a Crest user-agent and a 30 s timeout.

use serde_json::Value;
use std::time::Duration;

pub const USER_AGENT: &str = concat!(
    "CrestLauncher/",
    env!("CARGO_PKG_VERSION"),
    " (github.com/CrestLauncher/launcher)"
);

pub fn client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(30))
            .build()
            .expect("reqwest client")
    })
}

/// Like `client()` but never follows redirects automatically — used
/// where every hop must be re-validated.
fn no_redirect_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client")
    })
}

/// GET bytes, following at most 3 redirects and re-validating the
/// URL against `allowed` prefixes on every hop, with a hard size cap.
pub async fn get_bytes_validated(
    url: &str,
    allowed: &[&str],
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut current = url.to_string();
    for _ in 0..=3 {
        if !allowed.iter().any(|p| current.starts_with(p)) {
            return Err("Unsupported skin host".into());
        }
        let mut resp = no_redirect_client()
            .get(&current)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if resp.status().is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("redirect without Location")?
                .to_string();
            current = if loc.starts_with("http://") || loc.starts_with("https://") {
                loc
            } else {
                let origin = current.split('/').take(3).collect::<Vec<_>>().join("/");
                if let Some(rest) = loc.strip_prefix('/') {
                    format!("{origin}/{rest}")
                } else {
                    format!("{origin}/{loc}")
                }
            };
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!("HTTP {} for {current}", resp.status()));
        }
        let mut out = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
            if out.len() + chunk.len() > max_bytes {
                return Err("skin file too large".into());
            }
            out.extend_from_slice(&chunk);
        }
        return Ok(out);
    }
    Err("too many redirects".into())
}

/// Decode a response body as JSON, decompressing gzip when the server
/// sent it that way (our reqwest build has no gzip feature, so gzipped
/// bodies from CDNs like Fabric's meta would otherwise fail decoding).
fn decompress_bytes(bytes: &[u8], content_encoding: Option<&str>, url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    match content_encoding {
        Some(enc) if enc.to_ascii_lowercase().contains("gzip") => {
            let mut d = Vec::new();
            flate2::read::GzDecoder::new(bytes)
                .read_to_end(&mut d)
                .map_err(|e| format!("Failed to decompress gzip response from {url}: {e}"))?;
            Ok(d)
        }
        _ => Ok(bytes.to_vec()),
    }
}

fn decode_json_bytes(bytes: &[u8], content_encoding: Option<&str>, url: &str) -> Result<Value, String> {
    let decoded = decompress_bytes(bytes, content_encoding, url)?;
    serde_json::from_slice(&decoded).map_err(|e| {
        let snippet: String = String::from_utf8_lossy(&decoded[..decoded.len().min(120)])
            .chars()
            .take(80)
            .collect();
        format!("Failed to decode JSON from {url}: {e} (body starts: {snippet:?})")
    })
}

/// GET a URL as JSON (retries transport/decode failures — CDNs
/// occasionally truncate or gzip bodies on the way through).
pub async fn get_json(url: &str) -> Result<Value, String> {
    let mut last_err = String::new();
    for attempt in 0..3 {
        match client().get(url).send().await {
            Ok(resp) => {
                let status = resp.status();
                if !status.is_success() {
                    return Err(format!("HTTP {status} for {url}"));
                }
                let encoding = resp
                    .headers()
                    .get(reqwest::header::CONTENT_ENCODING)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                match resp.bytes().await {
                    Ok(bytes) => match decode_json_bytes(&bytes, encoding.as_deref(), url) {
                        Ok(v) => return Ok(v),
                        Err(e) => last_err = e,
                    },
                    Err(e) => last_err = format!("Failed to read response body from {url}: {e}"),
                }
            }
            Err(e) => last_err = format!("Request to {url} failed: {e}"),
        }
        if attempt < 2 {
            tokio::time::sleep(Duration::from_millis(300 * (attempt as u64 + 1))).await;
        }
    }
    Err(last_err)
}

/// Conditional GET for polling endpoints: sends `If-None-Match` when
/// an ETag is supplied. Returns (None, etag) on 304 Not Modified
/// (GitHub does not count 304s against the rate limit), or
/// (Some(json), etag) on 200. Single attempt — callers poll again.
pub async fn get_json_conditional(
    url: &str,
    etag: Option<&str>,
) -> Result<(Option<Value>, Option<String>), String> {
    let mut req = client().get(url);
    if let Some(e) = etag {
        req = req.header(reqwest::header::IF_NONE_MATCH, e);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let resp_etag = resp
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok((None, resp_etag));
    }
    if resp.status() == reqwest::StatusCode::FORBIDDEN
        || resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        // GitHub API quota for this IP is exhausted (60/hr
        // unauthenticated, shared on carrier NATs). Say so like a
        // human, with the reset window when the headers give one.
        let reset = resp
            .headers()
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<i64>().ok());
        return Err(match reset {
            Some(t) => {
                let mins = ((t - chrono::Utc::now().timestamp()).max(0) / 60) + 1;
                format!("GitHub rate limit reached — try again in ~{mins} min")
            }
            None => "GitHub rate limit reached — try again later".to_string(),
        });
    }
    if !resp.status().is_success() {
        return Err(format!("HTTP {} for {url}", resp.status()));
    }
    let encoding = resp
        .headers()
        .get(reqwest::header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read response body from {url}: {e}"))?;
    Ok((
        Some(decode_json_bytes(&bytes, encoding.as_deref(), url)?),
        resp_etag,
    ))
}

/// GET a URL as text, decompressing gzip bodies (same caveat as
/// get_json; used for the SkinMC catalog HTML, which can be ~750 KB
/// gzipped). Retries transient failures like get_json.
pub async fn get_text(url: &str) -> Result<String, String> {
    let mut last_err = String::new();
    for attempt in 0..3 {
        match client().get(url).send().await {
            Ok(resp) => {
                let status = resp.status();
                if !status.is_success() {
                    return Err(format!("HTTP {status} for {url}"));
                }
                let encoding = resp
                    .headers()
                    .get(reqwest::header::CONTENT_ENCODING)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                return match resp.bytes().await {
                    Ok(bytes) => decompress_bytes(&bytes, encoding.as_deref(), url)
                        .map(|b| String::from_utf8_lossy(&b).into_owned()),
                    Err(e) => Err(format!("Failed to read response body from {url}: {e}")),
                };
            }
            Err(e) => last_err = format!("Request to {url} failed: {e}"),
        }
        if attempt < 2 {
            tokio::time::sleep(Duration::from_millis(300 * (attempt as u64 + 1))).await;
        }
    }
    Err(last_err)
}

fn cookie_pairs(headers: &reqwest::header::HeaderMap) -> Vec<String> {
    headers
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|s| s.split(';').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// GET text plus the response's cookies (name=value pairs) so callers
/// can replay them on a follow-up POST (e.g. the CSRF-protected
/// minecraft-server-list.com search form). Our shared client has no
/// cookie store, hence the manual hand-off.
pub async fn get_text_with_cookies(url: &str) -> Result<(String, Vec<String>), String> {
    let resp = client()
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Request to {url} failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status} for {url}"));
    }
    let cookies = cookie_pairs(resp.headers());
    let encoding = resp
        .headers()
        .get(reqwest::header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read response body from {url}: {e}"))?;
    let text = decompress_bytes(&bytes, encoding.as_deref(), url)
        .map(|b| String::from_utf8_lossy(&b).into_owned())?;
    Ok((text, cookies))
}

/// POST a form and return the response text (gzip-aware), replaying
/// cookies from a previous get_text_with_cookies call.
pub async fn post_form_text(
    url: &str,
    form: &[(&str, &str)],
    cookies: &[String],
) -> Result<String, String> {
    let mut req = client().post(url).form(form);
    if !cookies.is_empty() {
        req = req.header("Cookie", cookies.join("; "));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Request to {url} failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status} for {url}"));
    }
    let encoding = resp
        .headers()
        .get(reqwest::header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read response body from {url}: {e}"))?;
    decompress_bytes(&bytes, encoding.as_deref(), url)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// GET bytes (used for skins, jars, icons).
pub async fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let resp = client().get(url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} for {url}", resp.status()));
    }
    resp.bytes().await.map_err(|e| e.to_string()).map(|b| b.to_vec())
}

/// GET JSON with a Bearer token.
pub async fn get_json_auth(url: &str, bearer: &str) -> Result<Value, String> {
    let resp = client()
        .get(url)
        .bearer_auth(bearer)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP {status} for {url}: {text}"));
    }
    resp.json::<Value>().await.map_err(|e| e.to_string())
}

/// POST JSON, return JSON.
pub async fn post_json(url: &str, body: &Value) -> Result<Value, String> {
    let resp = client()
        .post(url)
        .json(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP {status} for {url}: {text}"));
    }
    resp.json::<Value>().await.map_err(|e| e.to_string())
}

/// POST with an x-www-form-urlencoded body, return JSON.
pub async fn post_form(url: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    let resp = client()
        .post(url)
        .form(form)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP {status} for {url}: {text}"));
    }
    resp.json::<Value>().await.map_err(|e| e.to_string())
}

/// POST a single-file multipart form with a `variant` field
/// (CLASSIC/SLIM; used to set the Minecraft profile skin).
pub async fn post_multipart_file(
    url: &str,
    bearer: &str,
    filename: &str,
    variant: &str,
    bytes: &[u8],
) -> Result<Value, String> {
    let boundary = format!("----CrestSkinBoundary{}", uuid::Uuid::new_v4().simple());
    let mut body = Vec::with_capacity(bytes.len() + 512);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(
        format!(
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{variant}\r\n--{boundary}--\r\n"
        )
        .as_bytes(),
    );
    let resp = client()
        .post(url)
        .bearer_auth(bearer)
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP {status} for {url}: {text}"));
    }
    match resp.json::<Value>().await {
        Ok(v) => Ok(v),
        Err(_) => Ok(serde_json::json!({})),
    }
}

/// Stream a file download to `dest`, calling `on_progress(done_bytes, total_bytes)`
/// every ~256 KiB. Uses SHA-1 verification when `sha1` is Some. Retries
/// transient failures (connection resets/truncated bodies mid-stream are
/// common when many assets download in parallel from the Mojang CDN).
pub async fn download_file(
    url: &str,
    dest: &std::path::Path,
    sha1: Option<&str>,
    size: Option<u64>,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<(), String> {
    let mut last_err = String::new();
    for attempt in 0..4 {
        match download_file_once(url, dest, sha1, size, on_progress).await {
            Ok(()) => return Ok(()),
            Err(e) => last_err = e,
        }
        if attempt < 3 {
            tokio::time::sleep(Duration::from_millis(400 * (attempt as u64 + 1))).await;
        }
    }
    Err(format!("Failed to download {url} after 4 attempts: {last_err}"))
}

async fn download_file_once(
    url: &str,
    dest: &std::path::Path,
    sha1: Option<&str>,
    size: Option<u64>,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<(), String> {
    if let Some(expected) = sha1 {
        if dest.exists() {
            // Fast path: already downloaded and valid.
            if let Ok(bytes) = tokio::fs::read(dest).await {
                if sha1_matches(&bytes, expected) {
                    if let Some(total) = size {
                        on_progress(total, total);
                    }
                    return Ok(());
                }
            }
            let _ = tokio::fs::remove_file(dest).await;
        }
    } else if dest.exists() {
        let len = dest.metadata().map(|m| m.len()).unwrap_or(0);
        if let Some(total) = size {
            if len == total {
                return Ok(());
            }
        }
    }

    // Per-download ceiling (the client-wide 30s is meant for API
    // calls; large jars/assets on slow links need far longer). This
    // is a total-request cap, so it stays generous (1h) — the real
    // dead-connection guard is the 60s stall timeout on the stream
    // loop below. At ~100 KB/s a 190 MB JRE needs ~30 min: a 180s
    // total cap made such downloads retry from byte zero forever.
    let resp = client()
        .get(url)
        .timeout(Duration::from_secs(3600))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} for {url}", resp.status()));
    }
    let total = size.or_else(|| resp.content_length()).unwrap_or(0);
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| e.to_string())?;
    }
    use futures::TryStreamExt;
    let mut file = tokio::fs::File::create(dest).await.map_err(|e| e.to_string())?;
    let mut stream = resp.bytes_stream();
    let mut done: u64 = 0;
    use sha1::Digest;
    let mut hasher = sha1::Sha1::new();
    let mut last_report = 0u64;
    use tokio::io::AsyncWriteExt;
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(60), stream.try_next())
        .await
        .map_err(|_| format!("Download stalled (no data for 60s): {url}"))?
        .map_err(|e| e.to_string())?
    {
        if sha1.is_some() {
            hasher.update(&chunk);
        }
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        done += chunk.len() as u64;
        // Report at most every 256 KiB to avoid event spam.
        if done - last_report >= 256 * 1024 || done == total {
            on_progress(done, total);
            last_report = done;
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    if let Some(expected) = sha1 {
        let actual = hex::encode(hasher.finalize());
        if actual != expected.to_lowercase() {
            let _ = tokio::fs::remove_file(dest).await;
            return Err(format!("SHA-1 mismatch for {url}: expected {expected}, got {actual}"));
        }
    }
    Ok(())
}

fn sha1_matches(bytes: &[u8], expected: &str) -> bool {
    use sha1::Digest;
    let mut h = sha1::Sha1::new();
    h.update(bytes);
    hex::encode(h.finalize()) == expected.to_lowercase()
}

/// Percent 0..=100 helper. Reserved for byte-exact download progress;
/// current launch/install code emits coarse percentages directly.
#[allow(dead_code)]
pub fn pct(done: u64, total: u64) -> u8 {
    if total == 0 {
        100
    } else {
        ((done * 100) / total).min(100) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pct_works() {
        assert_eq!(pct(1, 4), 25);
        assert_eq!(pct(5, 4), 100);
        assert_eq!(pct(0, 0), 100);
    }

    #[test]
    fn decode_json_handles_gzip_and_plain() {
        use std::io::Write;
        let plain = br#"{"ok":true}"#;
        let mut enc =
            flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(plain).unwrap();
        let gz = enc.finish().unwrap();
        assert_eq!(
            decode_json_bytes(&gz, Some("gzip"), "https://example.test/x").unwrap(),
            serde_json::json!({"ok": true})
        );
        assert_eq!(
            decode_json_bytes(plain, None, "https://example.test/x").unwrap(),
            serde_json::json!({"ok": true})
        );
        assert!(decode_json_bytes(b"not json", None, "https://example.test/x").is_err());
    }

    #[test]
    fn sha1_matches_works() {
        // echo -n "" | sha1sum => da39a3ee5e6b4b0d3255bfef95601890afd80709
        assert!(sha1_matches(&[], "da39a3ee5e6b4b0d3255bfef95601890afd80709"));
        assert!(!sha1_matches(&[1], "da39a3ee5e6b4b0d3255bfef95601890afd80709"));
    }
}
