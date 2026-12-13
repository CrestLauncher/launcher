//! Recent servers + live server list pings using the Minecraft Server List
//! Ping protocol (handshake + status request) over TCP.

use crate::state::{self, RecentServer};
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use tauri::AppHandle;

/// Result of one SLP ping.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PingResult {
    pub address: String,
    pub online: bool,
    pub latency_ms: Option<u64>,
    pub version: Option<String>,
    pub players: Option<String>, // "50/200"
    pub motd: Option<String>,
    pub favicon: Option<String>, // data:image/png;base64,...
    /// Display name from the built-in directory (None for pings).
    pub name: Option<String>,
    /// Directory auth category: "premium" | "cracked" | "" (unknown).
    /// The SLP protocol itself never reveals a server's online-mode
    /// setting, so this only comes from the curated directory below.
    pub auth: String,
    /// Listing-site logo URL, used when the server sends no favicon.
    pub icon_url: Option<String>,
    /// Gamemode tags from the listing (e.g. Prison, Towny, Lifesteal).
    pub tags: Vec<String>,
}

/// Built-in server directory: (name, address, auth) where auth is
/// "premium" (online-mode only) or "cracked" (offline-mode, cracked
/// clients accepted). Addresses verified live via SLP when curated;
/// status/players/MOTD are always pinged fresh — only the auth
/// category is baked in.
const DIRECTORY: &[(&str, &str, &str)] = &[
    ("Hypixel", "mc.hypixel.net", "premium"),
    ("Wynncraft", "play.wynncraft.com", "premium"),
    ("CubeCraft", "play.cubecraft.net", "premium"),
    ("Mineplex", "play.mineplex.com", "premium"),
    ("DonutSMP", "play.donutsmp.net", "cracked"),
    ("PikaNetwork", "go.pika.host", "cracked"),
    ("JartexNetwork", "play.jartexnetwork.com", "cracked"),
    ("BlocksMC", "play.blocksmc.com", "cracked"),
    ("ExtremeCraft", "msl.extremecraft.net", "cracked"),
    ("LemonCloud", "mcsl.lemoncloud.net", "cracked"),
];

/// Recent servers list (for the home page + servers page).
#[tauri::command]
pub async fn recent_servers(_app: AppHandle) -> Result<Vec<RecentServer>, String> {
    let state = state::State::global();
    Ok(state.recent_servers.read().await.clone())
}

/// Remember a server the player joined. `players` ("50/200") and `tags`
/// (mode line) are stored so the home-page recents panel can show them.
#[tauri::command]
pub async fn add_recent_server(
    app: AppHandle,
    name: String,
    address: String,
    players: Option<String>,
    tags: Option<String>,
) -> Result<bool, String> {
    let state = state::State::global();
    let mut list = state.recent_servers.write().await;
    list.retain(|s| s.address != address);
    list.insert(
        0,
        RecentServer {
            name,
            address,
            tags: tags.unwrap_or_default(),
            players: players.unwrap_or_default(),
            last_used: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        },
    );
    list.truncate(10);
    state::save_recent_servers(&app, &list).await?;
    browse_cache().lock().await.clear();
    Ok(true)
}

/// Ping one server: "host:port" or "host" (default port 25565).
#[tauri::command]
pub async fn ping_server(_app: AppHandle, address: String) -> Result<PingResult, String> {
    slp_ping(&address).await
}

/// One directory entry (name/address/auth) before pinging.
#[derive(Clone, Debug)]
struct DirectoryEntry {
    name: String,
    address: String,
    auth: String, // "premium" | "cracked" | "" (unknown)
    icon_url: Option<String>,
    tags: Vec<String>,
}

/// Parse a minecraft-serverlist.com listing page. Entries come from
/// the page's JSON-LD ItemList (name + "hosted on IP address …" in the
/// description); the auth flag comes from each entry's "Cracked"
/// badge in the HTML, unless `force_auth` is set (the cracked listing
/// page, where every entry is cracked by definition).
fn parse_msl_page(html: &str, force_auth: Option<&str>) -> Vec<DirectoryEntry> {
    // Per-entry HTML anchors: each card's copy-IP element carries
    // data-server-id="<id>", and everything belonging to the entry
    // (gamemode `.js-tag` badges, name, Cracked badge) sits between
    // the previous card's anchor and its own. (Anchoring on the
    // <a href> links instead lands in featured/repeat blocks.)
    let anchor_re = regex::Regex::new(r#"data-server-id="(\d+)""#).unwrap();
    let tag_re = regex::Regex::new(r#"<div class="js-tag[^>]*>([^<]+)</div>"#).unwrap();
    let anchors: Vec<(usize, String)> = anchor_re
        .captures_iter(html)
        .map(|c| (c.get(0).unwrap().start(), c[1].to_string()))
        .collect();
    let mut cracked_ids = std::collections::HashSet::new();
    let mut tags_by_id: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for (i, (pos, id)) in anchors.iter().enumerate() {
        let start = if i == 0 {
            pos.saturating_sub(6000)
        } else {
            anchors[i - 1].0
        };
        if *pos <= start {
            continue;
        }
        let seg = &html[start..*pos];
        if seg.contains(">Cracked<") {
            cracked_ids.insert(id.clone());
        }
        let mut tags: Vec<String> = Vec::new();
        for c in tag_re.captures_iter(seg) {
            let t = c[1].trim().to_string();
            if !t.is_empty() && !tags.contains(&t) {
                tags.push(t);
            }
        }
        tags.truncate(6);
        tags_by_id.entry(id.clone()).or_insert(tags);
    }

    let Some(marker) = html.find("\"itemListElement\":[") else {
        return Vec::new();
    };
    let slice = &html[marker + "\"itemListElement\":".len()..];
    let mut de = serde_json::Deserializer::from_str(slice).into_iter::<Value>();
    let Some(Ok(Value::Array(items))) = de.next() else {
        return Vec::new();
    };
    let ip_re = regex::Regex::new(r"hosted on IP address ([A-Za-z0-9._:\[\-]+)").unwrap();
    let mut out: Vec<DirectoryEntry> = Vec::new();
    for it in &items {
        let g = &it["item"];
        let name = g["name"].as_str().unwrap_or_default().to_string();
        let desc = g["description"].as_str().unwrap_or_default();
        let Some(ip) = ip_re.captures(desc).map(|c| c[1].trim_end_matches('.').to_string()) else {
            continue;
        };
        if name.is_empty() || ip.is_empty() {
            continue;
        }
        if out.iter().any(|e| e.address.eq_ignore_ascii_case(&ip)) {
            continue;
        }
        let id = g["url"]
            .as_str()
            .unwrap_or_default()
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string();
        let auth = match force_auth {
            Some(a) => a.to_string(),
            None if cracked_ids.contains(&id) => "cracked".to_string(),
            None => "premium".to_string(),
        };
        let icon_url = g["image"]
            .as_str()
            .filter(|u| u.starts_with("http"))
            .map(str::to_string);
        let tags = tags_by_id.get(&id).cloned().unwrap_or_default();
        out.push(DirectoryEntry { name, address: ip, auth, icon_url, tags });
    }
    out
}

/// Fetch one minecraft-serverlist.com listing page (cached 10 min —
/// pages are ~250 KB and mode/page revisits should be instant).
static MSL_CACHE: std::sync::OnceLock<
    tokio::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<DirectoryEntry>)>>,
> = std::sync::OnceLock::new();

fn msl_cache() -> &'static tokio::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<DirectoryEntry>)>> {
    MSL_CACHE.get_or_init(|| tokio::sync::Mutex::new(std::collections::HashMap::new()))
}

async fn fetch_msl_list(url: &str, force_auth: Option<&str>) -> Result<Vec<DirectoryEntry>, String> {
    {
        let cache = msl_cache().lock().await;
        if let Some((at, entries)) = cache.get(url) {
            if at.elapsed() < std::time::Duration::from_secs(600) {
                return Ok(entries.clone());
            }
        }
    }
    let html = crate::http::get_text(url).await?;
    let entries = parse_msl_page(&html, force_auth);
    if entries.is_empty() {
        Err(format!("No servers parsed from {url}"))
    } else {
        msl_cache()
            .lock()
            .await
            .insert(url.to_string(), (std::time::Instant::now(), entries.clone()));
        Ok(entries)
    }
}

/// Browse-result cache (60 s): re-pinging 20+ servers on every
/// mode/page revisit made the page feel broken-slow. Cleared when a
/// recent server is added so the new entry shows up immediately.
static BROWSE_CACHE: std::sync::OnceLock<
    tokio::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<PingResult>)>>,
> = std::sync::OnceLock::new();

fn browse_cache(
) -> &'static tokio::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<PingResult>)>>
{
    BROWSE_CACHE.get_or_init(|| tokio::sync::Mutex::new(std::collections::HashMap::new()))
}

/// The browse page list: minecraft-serverlist.com's Java listings
/// (cracked page for cracked mode, main list filtered by badge for
/// premium/all), falling back to the curated DIRECTORY when the site
/// is unreachable. Plus recent servers in "all" mode page 1 (their
/// auth is unknown — the ping protocol doesn't reveal it). Each
/// entry is pinged live and results rank online/players first.
/// `mode` = "cracked" | "premium" mirrors the mockup menu.
#[tauri::command]
pub async fn browse_servers(
    _app: AppHandle,
    mode: String,
    query: String,
    page: Option<u64>,
) -> Result<Vec<PingResult>, String> {
    let want = match mode.trim().to_lowercase().as_str() {
        "cracked" => "cracked",
        "nocracked" | "no cracked" | "premium" => "premium",
        _ => "all",
    };
    let page = page.unwrap_or(1).max(1);
    let q = query.trim().to_lowercase();
    let cache_key = format!("{want}|{page}|{q}");
    {
        let cache = browse_cache().lock().await;
        if let Some((at, results)) = cache.get(&cache_key) {
            if at.elapsed() < std::time::Duration::from_secs(60) {
                return Ok(results.clone());
            }
        }
    }
    let matches_q = |name: &str, addr: &str| {
        q.is_empty() || name.to_lowercase().contains(&q) || addr.to_lowercase().contains(&q)
    };

    let (list_url, force_auth) = if want == "cracked" {
        (
            format!("https://minecraft-serverlist.com/list/edition/java/cracked/{page}"),
            Some("cracked"),
        )
    } else {
        (format!("https://minecraft-serverlist.com/list/java/{page}"), None)
    };
    let fetched = fetch_msl_list(&list_url, force_auth).await;
    let mut entries: Vec<DirectoryEntry> = match fetched {
        Ok(list) => list
            .into_iter()
            .filter(|e| want == "all" || e.auth == want)
            .collect(),
        Err(_) => DIRECTORY
            .iter()
            .filter(|(_, _, auth)| want == "all" || *auth == want)
            .map(|(n, a, auth)| DirectoryEntry {
                name: n.to_string(),
                address: a.to_string(),
                auth: auth.to_string(),
                icon_url: None,
                tags: Vec::new(),
            })
            .collect(),
    };
    entries.retain(|e| matches_q(&e.name, &e.address));

    // Recent servers join the directory on page 1 (auth unknown, so
    // they appear under either mode — they're the user's own list).
    if page == 1 {
        let state = state::State::global();
        let recents = state.recent_servers.read().await.clone();
        for r in &recents {
            let (host, port) = split_address(&r.address);
            let norm = format!("{host}:{port}").to_lowercase();
            let dup = entries.iter().any(|e| {
                let (h, p) = split_address(&e.address);
                format!("{h}:{p}").to_lowercase() == norm
            });
            if !dup && matches_q(&r.name, &r.address) {
                entries.push(DirectoryEntry {
                    name: r.name.clone(),
                    address: r.address.clone(),
                    auth: String::new(),
                    icon_url: None,
                    tags: Vec::new(),
                });
            }
        }
    }
    use futures::StreamExt;
    let mut tasks = futures::stream::iter(entries)
        .map(|e| async move {
            let (host, port) = split_address(&e.address);
            let mut r = slp_ping_timeout(&e.address, Duration::from_millis(2500))
                .await
                .unwrap_or_else(|_| offline_result(&host, port));
            r.name = Some(e.name);
            r.auth = e.auth;
            r.icon_url = e.icon_url;
            r.tags = e.tags;
            r
        })
        .buffer_unordered(16);
    let mut out: Vec<PingResult> = Vec::new();
    while let Some(r) = tasks.next().await {
        out.push(r);
    }
    // Rank: online first, then most players, then lowest latency.
    out.sort_by(|a, b| {
        b.online
            .cmp(&a.online)
            .then_with(|| players_online(b).cmp(&players_online(a)))
            .then_with(|| {
                a.latency_ms
                    .unwrap_or(u64::MAX)
                    .cmp(&b.latency_ms.unwrap_or(u64::MAX))
            })
    });
    browse_cache()
        .lock()
        .await
        .insert(cache_key, (std::time::Instant::now(), out.clone()));
    Ok(out)
}

fn players_online(r: &PingResult) -> i64 {
    r.players
        .as_deref()
        .and_then(|p| p.split('/').next())
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

/// Minecraft Server List Ping (1.7+ protocol).
/// Handshake: [packet id 0x00][protocol version][host][port][next state 1]
/// then Status request, then read the JSON response.
pub async fn slp_ping(address: &str) -> Result<PingResult, String> {
    slp_ping_timeout(address, Duration::from_secs(6)).await
}

async fn slp_ping_timeout(address: &str, timeout: Duration) -> Result<PingResult, String> {
    let (host, port) = split_address(address);
    let started = std::time::Instant::now();

    let fut = async {
        let mut stream = tokio::net::TcpStream::connect((host.as_str(), port))
            .await
            .map_err(|e| format!("connect: {e}"))?;
        let _ = stream.set_nodelay(true);

        // --- handshake packet ---
        let mut body: Vec<u8> = Vec::new();
        body.push(0x00); // packet id
        write_varint(&mut body, 771); // protocol version (1.21.5); ignored by most servers
        write_string(&mut body, &host);
        body.extend_from_slice(&(port as u16).to_be_bytes());
        body.push(0x01); // next state: status
        let mut frame: Vec<u8> = Vec::new();
        write_varint(&mut frame, body.len() as i32);
        frame.extend_from_slice(&body);
        use tokio::io::AsyncWriteExt;
        stream.write_all(&frame).await.map_err(|e| e.to_string())?;

        // --- status request (empty payload, id 0x00) ---
        let mut req: Vec<u8> = Vec::new();
        write_varint(&mut req, 1); // length
        req.push(0x00);
        stream.write_all(&req).await.map_err(|e| e.to_string())?;

        // --- read response ---
        use tokio::io::AsyncReadExt;
        let mut buf = Vec::with_capacity(1024);
        let mut tmp = [0u8; 4096];
        loop {
            let n = stream.read(&mut tmp).await.map_err(|e| e.to_string())?;
            if n == 0 {
                return Err::<Value, String>("connection closed".into());
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(resp) = try_parse_response(&buf) {
                return Ok(resp);
            }
            if buf.len() > 8 * 1024 * 1024 {
                return Err::<Value, String>("response too large".into());
            }
        }
    };

    match tokio::time::timeout(timeout, fut).await {
        Ok(Ok(resp_json)) => {
            let latency = started.elapsed().as_millis() as u64;
            let v: Value = resp_json;
            Ok(PingResult {
                address: format!("{host}:{port}"),
                online: true,
                latency_ms: Some(latency),
                version: v["version"]["name"].as_str().map(str::to_string),
                players: v["players"].as_object().map(|p| {
                    format!(
                        "{}/{}",
                        p.get("online").and_then(|o| o.as_i64()).unwrap_or(0),
                        p.get("max").and_then(|m| m.as_i64()).unwrap_or(0)
                    )
                }),
                motd: motd_text(&v["description"]),
                favicon: v["favicon"].as_str().map(str::to_string),
                name: None,
                auth: String::new(),
                icon_url: None,
                tags: Vec::new(),
            })
        }
        Ok(Err(_e)) => Ok(offline_result(&host, port)),
        Err(_) => Ok(offline_result(&host, port)),
    }
}

fn offline_result(host: &str, port: u16) -> PingResult {
    PingResult {
        address: format!("{host}:{port}"),
        online: false,
        latency_ms: None,
        version: None,
        players: None,
        motd: None,
        favicon: None,
        name: None,
        auth: String::new(),
        icon_url: None,
        tags: Vec::new(),
    }
}

/// Parse "host:port" -> (host, port). Handles IPv6 [::1]:25565.
pub fn split_address(a: &str) -> (String, u16) {
    let a = a.trim();
    if let Some(rest) = a.strip_prefix('[') {
        // IPv6
        if let Some(end) = rest.find(']') {
            let host = &rest[..end];
            let port = rest[end + 1..]
                .strip_prefix(':')
                .and_then(|p| p.parse().ok())
                .unwrap_or(25565);
            return (host.to_string(), port);
        }
    }
    match a.rfind(':') {
        Some(i) if !a[..i].contains(':') => {
            let port = a[i + 1..].parse().unwrap_or(25565);
            (a[..i].to_string(), port)
        }
        _ => (a.to_string(), 25565),
    }
}

/// Try to parse a full SLP response from buffered bytes.
/// Frame: [packet length][packet id][string length][JSON], where the
/// packet length counts everything after itself. (Skipping the
/// string-length varint matters: with it included, JSON parsing
/// always failed and every server looked offline with no favicon.)
fn try_parse_response(buf: &[u8]) -> Option<Value> {
    let (len, after_len) = read_varint(buf, 0)?;
    if len < 0 || buf.len() < after_len + len as usize {
        return None; // need more bytes
    }
    let (_pid, after_pid) = read_varint(buf, after_len)?;
    let (_slen, after_slen) = read_varint(buf, after_pid)?;
    let json_bytes = buf.get(after_slen..after_len + len as usize)?;
    serde_json::from_slice(json_bytes).ok()
}

/// Flatten a status `description` (string, or chat-component object
/// with text + extra[]) into plain MOTD text.
fn motd_text(v: &Value) -> Option<String> {
    fn collect(v: &Value, out: &mut String, depth: u32) {
        if depth > 4 {
            return;
        }
        match v {
            Value::String(s) => out.push_str(s),
            Value::Object(o) => {
                if let Some(t) = o.get("text").and_then(Value::as_str) {
                    out.push_str(t);
                }
                if let Some(extra) = o.get("extra").and_then(Value::as_array) {
                    for e in extra {
                        collect(e, out, depth + 1);
                    }
                }
            }
            Value::Array(a) => {
                for e in a {
                    collect(e, out, depth + 1);
                }
            }
            _ => {}
        }
    }
    let mut s = String::new();
    collect(v, &mut s, 0);
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn read_varint(buf: &[u8], mut pos: usize) -> Option<(i32, usize)> {
    let mut result = 0i32;
    let mut shift = 0;
    loop {
        let b = *buf.get(pos)? as i32;
        pos += 1;
        result |= (b & 0x7f) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
    Some((result, pos))
}

fn varint_len(v: i32) -> usize {
    let mut v = v as u32;
    let mut n = 0;
    loop {
        v >>= 7;
        n += 1;
        if v == 0 {
            break;
        }
    }
    n
}

fn write_varint(out: &mut Vec<u8>, value: i32) {
    let mut v = value as u32;
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn write_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    write_varint(out, bytes.len() as i32);
    out.extend_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split() {
        assert_eq!(split_address("mc.hypixel.net"), ("mc.hypixel.net".into(), 25565));
        assert_eq!(split_address("mc.hypixel.net:25565"), ("mc.hypixel.net".into(), 25565));
        assert_eq!(split_address("[::1]:25570"), ("::1".into(), 25570));
        assert_eq!(split_address("[::1]"), ("::1".into(), 25565));
        assert_eq!(split_address("example.com:bad"), ("example.com".into(), 25565));
    }

    #[test]
    fn parse_msl_page_extracts_entries_and_auth() {
        let html = r#"<script type="application/ld+json">{"@type":"ItemList","itemListElement":[{"@type":"ListItem","position":1,"item":{"@type":"GameServer","name":"FakeSMP","description":"FakeSMP is a great server hosted on IP address play.fakesmp.net.","url":"https://minecraft-serverlist.com/server/123","playersOnline":"10"}},{"@type":"ListItem","position":2,"item":{"@type":"GameServer","name":"CrackedOne","description":"CrackedOne is hosted on IP address mc.cracked.example:25566.","url":"https://minecraft-serverlist.com/server/124","playersOnline":"5"}}]}</script>
<div class="js-tag x">Survival</div><div class="js-tag x">Prison</div><span>FakeSMP</span> Java Edition <div data-server-id="123">play.fakesmp.net</div>
<div class="js-tag x">Towny</div><div class="js-tag x">Earth</div><span>CrackedOne</span> Java Edition <div class="badge">Cracked</div> <div data-server-id="124">mc.cracked.example:25566</div>"#;
        let out = parse_msl_page(html, None);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "FakeSMP");
        assert_eq!(out[0].address, "play.fakesmp.net");
        assert_eq!(out[0].auth, "premium");
        assert_eq!(out[0].tags, vec!["Survival".to_string(), "Prison".to_string()]);
        assert_eq!(out[1].address, "mc.cracked.example:25566");
        assert_eq!(out[1].auth, "cracked");
        assert_eq!(out[1].tags, vec!["Towny".to_string(), "Earth".to_string()]);
        // Forced auth (cracked listing page) overrides badges.
        let forced = parse_msl_page(html, Some("cracked"));
        assert!(forced.iter().all(|e| e.auth == "cracked"));
    }

    #[test]
    fn parse_response_skips_string_length_varint() {
        // Regression: the JSON string-length varint must be skipped
        // or parsing always fails (every server showed offline).
        let json = r#"{"version":{"name":"1.21","protocol":767},"players":{"online":3,"max":20},"description":{"text":"hi"},"favicon":"data:image/png;base64,AAAA"}"#;
        let mut body = vec![0u8]; // packet id
        write_string(&mut body, json);
        let mut packet = Vec::new();
        write_varint(&mut packet, body.len() as i32);
        packet.extend_from_slice(&body);
        let v = try_parse_response(&packet).unwrap();
        assert_eq!(v["players"]["online"], 3);
        assert_eq!(v["favicon"].as_str().unwrap().len(), "data:image/png;base64,AAAA".len());
        assert!(try_parse_response(&packet[..packet.len() - 5]).is_none());
    }

    #[test]
    fn varint_roundtrip() {
        for v in [0, 1, 127, 128, 255, 25565, 2097151] {
            let mut out = Vec::new();
            write_varint(&mut out, v);
            let (back, off) = read_varint(&out, 0).unwrap();
            assert_eq!(back, v);
            assert_eq!(off, varint_len(v));
        }
    }
}
