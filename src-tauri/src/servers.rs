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
    /// Listing-site wide banner URL, preferred for the card banner.
    pub banner_url: Option<String>,
    /// Animated banner video (webm) from the listing; banner_url is
    /// its poster/fallback frame.
    pub banner_video_url: Option<String>,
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
    icon: Option<String>,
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
            icon: icon.filter(|s| !s.trim().is_empty()),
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
    auth: String, // legacy curated fallback only; listing entries are ""
    icon_url: Option<String>,
    banner_url: Option<String>,
    banner_video_url: Option<String>,
    tags: Vec<String>,
}

/// Gamemode tags offered by the browse UI (slugs as used in
/// minecraft-server-list.com /sort/<Tag>/ URLs).
const SERVER_TAGS: &[&str] = &[
    "Survival", "SkyBlock", "LifeSteal", "Cobblemon", "Bedwars", "Anarchy", "Prison", "Factions",
    "RPG", "Pixelmon", "Vanilla", "Towny", "OneBlock", "PvP", "KitPvP", "PvE", "Creative",
    "Minigames", "Earth",
];

fn tag_label(slug: &str) -> String {
    match slug {
        "Bedwars" => "BedWars".to_string(),
        other => other.to_string(),
    }
}

/// Extract known gamemode tags mentioned in free text, in order of
/// appearance (case-insensitive), canonical-cased.
fn gamemode_tags(text: &str) -> Vec<String> {
    let padded = format!(" {} ", text.split_whitespace().collect::<Vec<_>>().join(" "));
    let lower = padded.to_lowercase();
    let mut hits: Vec<(usize, String)> = SERVER_TAGS
        .iter()
        .filter_map(|t| lower.find(&format!(" {} ", t.to_lowercase())).map(|p| (p, tag_label(t))))
        .collect();
    hits.sort_by_key(|h| h.0);
    hits.into_iter().map(|h| h.1).collect()
}

fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// Parse a minecraft-server-list.com listing page (`/`, `/page/N/`,
/// `/sort/<Tag>/`, `/sort/<Tag>/page/N/`). Cards are
/// `<article class="m-card …">` blocks with name/icon/banner/
/// description/IP inside; gamemode tags aren't printed on cards, so
/// they're matched from the name+description text (plus the selected
/// browse tag, which is always placed first).
fn parse_listing_page(html: &str, selected_tag: Option<&str>) -> Vec<DirectoryEntry> {
    let article_re = regex::Regex::new(r#"<article class="m-card"#).unwrap();
    let name_re = regex::Regex::new(r#"class="m-srv-name"[^>]*>([^<]+)<"#).unwrap();
    let addr_re = regex::Regex::new(r#"class="m-ip-addr">([^<]+)<"#).unwrap();
    let copy_re = regex::Regex::new(r#"data-copy="([^"]+)""#).unwrap();
    let icon_re = regex::Regex::new(r#"(https://cdn\.minecraft-server-list\.com/servericon/[^"]+)""#).unwrap();
    let banner_re = regex::Regex::new(r#"class="m-srv-banner" src="([^"]+)""#).unwrap();
    // The site swaps these posters for a looping <video> built from
    // the data-ab (banner id) / data-abv (version) attributes.
    let banner_ab_re = regex::Regex::new(r#"data-ab="([^"]+)"[^>]*data-abv="([^"]+)""#).unwrap();
    let desc_re = regex::Regex::new(r#"class="m-srv-desc"[^>]*>([^<]*)<"#).unwrap();

    let starts: Vec<usize> = article_re.find_iter(html).map(|m| m.start()).collect();
    let mut out: Vec<DirectoryEntry> = Vec::new();
    for (i, start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(html.len()).min(start + 8000);
        if end <= *start {
            continue;
        }
        let seg = &html[*start..end];
        let Some(name) = name_re.captures(seg).map(|c| html_unescape(c[1].trim())) else {
            continue;
        };
        let addr = addr_re
            .captures(seg)
            .or_else(|| copy_re.captures(seg))
            .map(|c| c[1].trim().to_string())
            .unwrap_or_default();
        if name.is_empty() || addr.is_empty() {
            continue;
        }
        if out.iter().any(|e| e.address.eq_ignore_ascii_case(&addr)) {
            continue;
        }
        let desc = desc_re.captures(seg).map(|c| html_unescape(c[1].trim())).unwrap_or_default();
        let mut tags = gamemode_tags(&format!("{name} {desc}"));
        if let Some(sel) = selected_tag {
            let label = tag_label(sel);
            tags.retain(|t| t != &label);
            tags.insert(0, label);
        }
        tags.truncate(6);
        out.push(DirectoryEntry {
            name,
            address: addr,
            auth: String::new(),
            icon_url: icon_re.captures(seg).map(|c| c[1].to_string()),
            banner_url: banner_re.captures(seg).map(|c| c[1].to_string()),
            banner_video_url: banner_ab_re.captures(seg).map(|c| {
                format!(
                    "https://cdn.minecraft-server-list.com/serveranim/{}.webm?v={}",
                    &c[1], &c[2]
                )
            }),
            tags,
        });
    }
    out
}

/// Fetch one minecraft-server-list.com listing page (cached 10 min —
/// pages are ~250 KB and mode/page revisits should be instant).
static MSL_CACHE: std::sync::OnceLock<
    tokio::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<DirectoryEntry>)>>,
> = std::sync::OnceLock::new();

fn msl_cache() -> &'static tokio::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<DirectoryEntry>)>> {
    MSL_CACHE.get_or_init(|| tokio::sync::Mutex::new(std::collections::HashMap::new()))
}

async fn fetch_msl_list(url: &str, selected_tag: Option<&str>) -> Result<Vec<DirectoryEntry>, String> {
    {
        let cache = msl_cache().lock().await;
        if let Some((at, entries)) = cache.get(url) {
            if at.elapsed() < std::time::Duration::from_secs(600) {
                return Ok(entries.clone());
            }
        }
    }
    let html = crate::http::get_text(url).await?;
    let entries = parse_listing_page(&html, selected_tag);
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

fn msl_csrf_token(html: &str) -> Option<String> {
    let re = regex::Regex::new(r#"name="csrf" value="([^"]+)""#).unwrap();
    re.captures(html).map(|c| c[1].to_string())
}

/// Whole-site search via minecraft-server-list.com's POST search form
/// (`/searcher/` with a homepage-issued CSRF token + cookies).
/// Returns the site's top-20 matches for the query (page 1 only —
/// the form has no paging). This replaces filtering just the
/// current listing page, which missed anything outside its top 20
/// (e.g. Hypixel when browsing the homepage list).
async fn fetch_msl_search(query: &str) -> Result<Vec<DirectoryEntry>, String> {
    let (home, cookies) =
        crate::http::get_text_with_cookies("https://minecraft-server-list.com/").await?;
    let csrf = msl_csrf_token(&home).ok_or("No CSRF token on minecraft-server-list.com homepage")?;
    let html = crate::http::post_form_text(
        "https://minecraft-server-list.com/searcher/",
        &[("search", query), ("csrf", csrf.as_str())],
        &cookies,
    )
    .await?;
    let entries = parse_listing_page(&html, None);
    if entries.is_empty() {
        Err(format!("No servers parsed from search for {query}"))
    } else {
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

fn tag_sort_url(tag: &str, page: u64) -> String {
    if page <= 1 {
        format!("https://minecraft-server-list.com/sort/{tag}/")
    } else {
        format!("https://minecraft-server-list.com/sort/{tag}/page/{page}/")
    }
}

/// True when the entry's detected tags include every wanted tag.
fn has_all_tags(e: &DirectoryEntry, wanted: &[String]) -> bool {
    wanted.iter().all(|t| {
        let label = tag_label(t).to_lowercase();
        e.tags.iter().any(|x| x.to_lowercase() == label)
    })
}

/// Servers present in EVERY list (same normalized address), in
/// first-list order, with tags unioned across lists.
fn intersect_tag_lists(lists: Vec<Vec<DirectoryEntry>>) -> Vec<DirectoryEntry> {
    fn norm(addr: &str) -> String {
        let (h, p) = split_address(addr);
        format!("{h}:{p}").to_lowercase()
    }
    let Some((first, rest)) = lists.split_first() else {
        return Vec::new();
    };
    let rest_maps: Vec<std::collections::HashMap<String, &DirectoryEntry>> = rest
        .iter()
        .map(|l| l.iter().map(|e| (norm(&e.address), e)).collect())
        .collect();
    let mut out = Vec::new();
    for e in first {
        let key = norm(&e.address);
        if rest_maps.iter().all(|m| m.contains_key(&key)) {
            let mut merged = e.clone();
            for m in &rest_maps {
                for t in &m[&key].tags {
                    if !merged.tags.contains(t) {
                        merged.tags.push(t.clone());
                    }
                }
            }
            out.push(merged);
        }
    }
    out
}

/// Fetch one listing page per wanted tag (concurrently) and return
/// the servers carrying ALL of them. If some fetches fail, falls
/// back to filtering the first successful list by detected tags.
async fn fetch_tag_intersection(
    wanted: &[String],
    page: u64,
) -> Result<Vec<DirectoryEntry>, String> {
    use futures::StreamExt;
    // Own the job tuples first: async blocks created inside a
    // closure over &String trip FnOnce lifetime generality on
    // edition 2021 (the closure's opaque future captures the input
    // lifetime even though everything is cloned/moved).
    let jobs: Vec<(usize, String, String)> = wanted
        .iter()
        .enumerate()
        .map(|(i, t)| (i, tag_sort_url(t, page), t.clone()))
        .collect();
    let mut tasks = futures::stream::iter(
        jobs.into_iter()
            .map(|(i, url, tag)| async move { (i, fetch_msl_list(&url, Some(&tag)).await) }),
    )
    .buffer_unordered(4);
    let mut oks: Vec<Option<Vec<DirectoryEntry>>> = (0..wanted.len()).map(|_| None).collect();
    while let Some((i, r)) = tasks.next().await {
        if let Ok(list) = r {
            oks[i] = Some(list);
        }
    }
    let present: Vec<Vec<DirectoryEntry>> = oks.into_iter().flatten().collect();
    if present.len() == wanted.len() {
        Ok(intersect_tag_lists(present))
    } else if let Some(mut first) = present.into_iter().next() {
        first.retain(|e| has_all_tags(e, wanted));
        Ok(first)
    } else {
        Err("all tag listing fetches failed".into())
    }
}

/// The browse page list: minecraft-server-list.com listings for the
/// selected gamemode tags (`tags` empty = All, one slug, or several
/// slugs meaning servers carrying ALL of them; URLs: `/`,
/// `/page/N/`, `/sort/<Tag>/`, `/sort/<Tag>/page/N/`),
/// falling back to the curated DIRECTORY when the site is
/// unreachable. Plus recent servers in the All view, page 1. Each
/// entry is pinged live and results rank online/players first.
#[tauri::command]
pub async fn browse_servers(
    _app: AppHandle,
    tags: Vec<String>,
    query: String,
    page: Option<u64>,
) -> Result<Vec<PingResult>, String> {
    let mut wanted: Vec<String> = Vec::new();
    for t in &tags {
        let t = t.trim();
        if SERVER_TAGS.contains(&t) && !wanted.iter().any(|w| w == t) {
            wanted.push(t.to_string());
        }
    }
    let page = page.unwrap_or(1).max(1);
    let q = query.trim().to_lowercase();
    let cache_key = format!(
        "{}|{page}|{q}",
        if wanted.is_empty() {
            "All".to_string()
        } else {
            wanted.join("+")
        }
    );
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

    // A non-empty query searches the whole site first (its own
    // ranked top 20); filtering just the current listing page missed
    // anything outside that page (e.g. "hypixel" on the homepage).
    let searched = if q.is_empty() {
        None
    } else {
        fetch_msl_search(query.trim()).await.ok()
    };
    let mut entries: Vec<DirectoryEntry> = if let Some(mut list) = searched {
        if wanted.len() > 1 {
            list.retain(|e| has_all_tags(e, &wanted));
        }
        list
    } else {
        let fetched = if wanted.len() > 1 {
            fetch_tag_intersection(&wanted, page).await
        } else if wanted.is_empty() {
            let url = if page == 1 {
                "https://minecraft-server-list.com/".to_string()
            } else {
                format!("https://minecraft-server-list.com/page/{page}/")
            };
            fetch_msl_list(&url, None).await
        } else {
            fetch_msl_list(&tag_sort_url(&wanted[0], page), Some(&wanted[0])).await
        };
        let mut list: Vec<DirectoryEntry> = match fetched {
            Ok(list) => list,
            Err(_) => DIRECTORY
                .iter()
                .map(|(n, a, _auth)| DirectoryEntry {
                    name: n.to_string(),
                    address: a.to_string(),
                    auth: String::new(),
                    icon_url: None,
                    banner_url: None,
                    banner_video_url: None,
                    tags: Vec::new(),
                })
                .collect(),
        };
        list.retain(|e| {
            matches_q(&e.name, &e.address)
                || e.tags.iter().any(|t| t.to_lowercase().contains(&q))
        });
        list
    };

    // Recent servers join the directory in the All view, page 1.
    if wanted.is_empty() && page == 1 {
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
                    banner_url: None,
                    banner_video_url: None,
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
            r.banner_url = e.banner_url;
            r.banner_video_url = e.banner_video_url;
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
        // Hosts such as Aternos publish their real port in an SRV record.
        let (target, target_port) = srv_target(&host, port).await;
        let mut stream = tokio::net::TcpStream::connect((target.as_str(), target_port))
            .await
            .map_err(|e| format!("connect: {e}"))?;
        let _ = stream.set_nodelay(true);

        // --- handshake packet ---
        let mut body: Vec<u8> = Vec::new();
        body.push(0x00); // packet id
        write_varint(&mut body, 771); // protocol version (1.21.5); ignored by most servers
        write_string(&mut body, &host);
        body.extend_from_slice(&target_port.to_be_bytes());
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
                banner_url: None,
                banner_video_url: None,
                tags: Vec::new(),
            })
        }
        Ok(Err(_e)) => Ok(offline_result(&host, port)),
        Err(_) => Ok(offline_result(&host, port)),
    }
}

/// Follow `_minecraft._tcp.<host>` the way the game does (only when no
/// custom port was given). Falls back to the address as typed.
async fn srv_target(host: &str, port: u16) -> (String, u16) {
    let fallback = (host.to_string(), port);
    if port != 25565 || host.parse::<std::net::IpAddr>().is_ok() {
        return fallback;
    }
    let Ok(resolver) = hickory_resolver::TokioAsyncResolver::tokio_from_system_conf() else {
        return fallback;
    };
    match resolver.srv_lookup(format!("_minecraft._tcp.{host}.")).await {
        Ok(records) => records.iter().next().map_or(fallback, |r| {
            (r.target().to_utf8().trim_end_matches('.').to_string(), r.port())
        }),
        Err(_) => fallback,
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
        banner_url: None,
        banner_video_url: None,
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

#[cfg(test)]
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
    fn parse_listing_page_extracts_cards_and_tags() {
        let html = r#"<article class="m-card m-srv"><a class="m-srv-icon" href="https://minecraft-server-list.com/server/411920/"><img src="https://cdn.minecraft-server-list.com/servericon/411920.png?v=1" width="64" height="64" alt=""></a><h3 class="m-srv-title"><a class="m-srv-name" href="https://minecraft-server-list.com/server/411920/">Complex Gaming</a></h3><img class="m-srv-banner" src="https://cdn.minecraft-server-list.com/serveranim/411920.jpg?v=1" data-ab="411920" data-abv="1"><p class="m-srv-desc" style="margin-top:8px">Complex Cobblemon and Pixelmon server</p><span class="m-ip-addr">mslc.mc-complex.com</span></article>
<article class="m-card m-srv"><h3><a class="m-srv-name" href="https://minecraft-server-list.com/server/999/">PrisonTown</a></h3><p class="m-srv-desc">A Towny Earth prison realm</p><span class="m-ip-addr">play.prisontown.net</span></article>"#;
        let out = parse_listing_page(html, Some("Prison"));
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "Complex Gaming");
        assert_eq!(out[0].address, "mslc.mc-complex.com");
        assert_eq!(out[0].icon_url.as_deref(), Some("https://cdn.minecraft-server-list.com/servericon/411920.png?v=1"));
        assert_eq!(out[0].banner_url.as_deref(), Some("https://cdn.minecraft-server-list.com/serveranim/411920.jpg?v=1"));
        assert_eq!(out[0].banner_video_url.as_deref(), Some("https://cdn.minecraft-server-list.com/serveranim/411920.webm?v=1"));
        // Selected tag is prepended when not already mentioned.
        assert_eq!(out[0].tags[0], "Prison");
        assert!(out[0].tags.contains(&"Cobblemon".to_string()));
        assert_eq!(out[1].tags, vec!["Prison".to_string(), "Towny".to_string(), "Earth".to_string()]);
        assert!(parse_listing_page("<html>nothing</html>", None).is_empty());
    }

    #[test]
    fn intersect_tag_lists_keeps_only_servers_in_every_list() {
        let mk = |name: &str, addr: &str, tags: &[&str]| DirectoryEntry {
            name: name.to_string(),
            address: addr.to_string(),
            auth: String::new(),
            icon_url: None,
            banner_url: None,
            banner_video_url: None,
            tags: tags.iter().map(|t| t.to_string()).collect(),
        };
        let prison = vec![
            mk("Both", "play.both.net", &["Prison"]),
            mk("OnlyPrison", "play.prison.net", &["Prison"]),
        ];
        let towny = vec![
            mk("OnlyTowny", "play.towny.net", &["Towny"]),
            mk("BothAgain", "PLAY.BOTH.NET:25565", &["Towny", "Earth"]),
        ];
        let out = intersect_tag_lists(vec![prison, towny]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "Both");
        assert_eq!(out[0].tags, vec!["Prison".to_string(), "Towny".to_string(), "Earth".to_string()]);
        assert!(intersect_tag_lists(vec![]).is_empty());
    }

    #[test]
    fn csrf_token_extraction() {
        let html = r#"<form action="/searcher/" method="post"><input type="search" name="search"><input type="hidden" name="csrf" value="abc123"></form>"#;
        assert_eq!(msl_csrf_token(html).as_deref(), Some("abc123"));
        assert_eq!(msl_csrf_token("<html>no form</html>"), None);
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
