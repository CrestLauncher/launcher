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
    Ok(true)
}

/// Ping one server: "host:port" or "host" (default port 25565).
#[tauri::command]
pub async fn ping_server(_app: AppHandle, address: String) -> Result<PingResult, String> {
    slp_ping(&address).await
}

/// The browse page list: curated directory filtered by auth mode,
/// plus the player's recent servers (unknown auth, "all" mode only),
/// each pinged live in parallel and ranked online/players first.
/// `mode` = "cracked" | "nocracked" | "all" mirrors the mockup menu.
#[tauri::command]
pub async fn browse_servers(
    _app: AppHandle,
    mode: String,
    query: String,
) -> Result<Vec<PingResult>, String> {
    let want = match mode.trim().to_lowercase().as_str() {
        "cracked" => "cracked",
        "nocracked" | "no cracked" | "premium" => "premium",
        _ => "all",
    };
    let q = query.trim().to_lowercase();
    let matches_q = |name: &str, addr: &str| {
        q.is_empty() || name.to_lowercase().contains(&q) || addr.to_lowercase().contains(&q)
    };

    // (display name, address, auth)
    let mut entries: Vec<(String, String, String)> = Vec::new();
    for (name, addr, auth) in DIRECTORY {
        if (want == "all" || *auth == want) && matches_q(name, addr) {
            entries.push((name.to_string(), addr.to_string(), auth.to_string()));
        }
    }
    // Recent servers join the directory in "all" mode (their auth type
    // is unknown — the ping protocol doesn't reveal it).
    if want == "all" {
        let state = state::State::global();
        let recents = state.recent_servers.read().await.clone();
        for r in &recents {
            let (host, port) = split_address(&r.address);
            let norm = format!("{host}:{port}").to_lowercase();
            let dup = entries.iter().any(|(_, a, _)| {
                let (h, p) = split_address(a);
                format!("{h}:{p}").to_lowercase() == norm
            });
            if !dup && matches_q(&r.name, &r.address) {
                entries.push((r.name.clone(), r.address.clone(), String::new()));
            }
        }
    }

    use futures::StreamExt;
    let mut tasks = futures::stream::iter(entries)
        .map(|(name, addr, auth)| async move {
            let (host, port) = split_address(&addr);
            let mut r = slp_ping(&addr)
                .await
                .unwrap_or_else(|_| offline_result(&host, port));
            r.name = Some(name);
            r.auth = auth;
            r
        })
        .buffer_unordered(8);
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
    let (host, port) = split_address(address);
    let started = std::time::Instant::now();
    let timeout = Duration::from_secs(6);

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
                motd: v["description"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| v["description"]["text"].as_str().map(str::to_string)),
                favicon: v["favicon"].as_str().map(str::to_string),
                name: None,
                auth: String::new(),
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
fn try_parse_response(buf: &[u8]) -> Option<Value> {
    let mut pos = 0usize;
    let (len, id_off) = read_varint(buf, pos)?;
    pos = id_off;
    if buf.len() < pos + len as usize + 1 {
        return None; // need more bytes
    }
    // packet id
    let (_pid, p_off) = read_varint(buf, pos)?;
    let json_len = len as usize - varint_len(_pid);
    let json_bytes = buf.get(p_off..p_off + json_len)?;
    serde_json::from_slice(json_bytes).ok()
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
