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

/// GET a URL as JSON.
pub async fn get_json(url: &str) -> Result<Value, String> {
    let resp = client().get(url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} for {url}", resp.status()));
    }
    resp.json::<Value>().await.map_err(|e| e.to_string())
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

/// Stream a file download to `dest`, calling `on_progress(done_bytes, total_bytes)`
/// every ~64 KiB. Uses SHA-1 verification when `sha1` is Some.
pub async fn download_file(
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

    let resp = client().get(url).send().await.map_err(|e| e.to_string())?;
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
    while let Some(chunk) = stream.try_next().await.map_err(|e| e.to_string())? {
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
    fn sha1_matches_works() {
        // echo -n "" | sha1sum => da39a3ee5e6b4b0d3255bfef95601890afd80709
        assert!(sha1_matches(&[], "da39a3ee5e6b4b0d3255bfef95601890afd80709"));
        assert!(!sha1_matches(&[1], "da39a3ee5e6b4b0d3255bfef95601890afd80709"));
    }
}
