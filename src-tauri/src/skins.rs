//! Skins: search by username (Mojang API), render the face+hat from the
//! texture PNG (server-side, no canvas), apply a skin to the selected account.

use crate::http;
use crate::state;
use serde::Serialize;
use serde_json::Value;
use tauri::AppHandle;

pub const MOJANG_API: &str = "https://api.mojang.com";
pub const SESSION_SERVER: &str = "https://sessionserver.mojang.com";

/// A skin entry for the browse grid.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SkinEntry {
    pub name: String,
    /// Player UUID (Mojang entries) or SkinMC skin UUID (catalog entries).
    pub uuid: String,
    pub skin_url: Option<String>,
    /// Ready-to-use 3D preview image URL for catalog entries.
    pub preview_url: Option<String>,
    /// Short catalog caption (e.g. "30 seconds ago") when known.
    pub meta: Option<String>,
}

/// Trending skins: a curated list of well-known players (deterministic, no
/// third-party ranking API needed). "New"/"Random"/"Tagged" shuffle/rotate it.
const TRENDING: &[&str] = &[
    "jeb_", "Grumm", "Notch", "Dinnerbone", "Technoblade", "dreamwastaken",
    "CaptainSparklez", "Skyth", "MumboJumbo", "Grian", "Etho", "Xisuma",
    "Keralis", "Docm77", "Zedaph", "Tango", "impulseSV", "PearlescentMoon",
];

/// SkinMC skin tags (from https://skinmc.net/skins filter bar). Used to
/// validate `tagged:<slug>` modes coming from the UI.
pub const SKINMC_TAGS: &[&str] = &[
    "animal", "black", "black-hair", "blue", "boy", "cat", "cat-ears", "christmas", "cool",
    "creeper", "cute", "dog", "dream-smp", "duck", "food", "fox", "furry", "girl", "green",
    "hoodie", "king", "long-hair", "maid", "mask", "onesie", "penguin", "pink", "pokemon",
    "purple", "red", "scarf", "snowman", "steve", "suit", "sunglasses", "youtuber",
];

/// Parse SkinMC catalog HTML (`/skins`, `/skins?sort=popular`,
/// `/skins/tagged/<tag>`, `?page=N`) into entries: skin UUID, wearer
/// name, and the public 3D render URL for that skin. Fragile by
/// nature (their markup, not a documented API) — callers fall back to
/// the curated Mojang list when this yields nothing.
fn parse_skinmc_cards(html: &str) -> Vec<SkinEntry> {
    let card_re =
        regex::Regex::new(r#"href="https://skinmc\.net/skins/([0-9a-f-]{36})""#).unwrap();
    let name_re = regex::Regex::new(r"(?s)account-info.*?>\s*([A-Za-z0-9_]{3,16})\s*<").unwrap();
    let time_re = regex::Regex::new(
        r"(\d+\s+(?:seconds?|minutes?|hours?|days?|weeks?|months?|years?)\s+ago)",
    )
    .unwrap();
    let hits: Vec<(usize, String)> = card_re
        .captures_iter(html)
        .map(|c| (c.get(0).unwrap().start(), c[1].to_string()))
        .collect();
    let mut out: Vec<SkinEntry> = Vec::new();
    for (i, (start, uuid)) in hits.iter().enumerate() {
        if out.iter().any(|e| &e.uuid == uuid) {
            continue;
        }
        let next = hits.get(i + 1).map(|h| h.0).unwrap_or(usize::MAX);
        let end = (start + 3500).min(next).min(html.len());
        let seg = &html[*start..end];
        let name = name_re
            .captures(seg)
            .map(|c| c[1].to_string())
            .unwrap_or_else(|| format!("skin {}", &uuid[..8]));
        let meta = time_re.captures(seg).map(|c| c[1].to_string());
        out.push(SkinEntry {
            name,
            uuid: uuid.clone(),
            // Raw skin file (SkinMC's documented download endpoint) —
            // used as the texture source for the 3D preview viewer.
            skin_url: Some(format!(
                "https://skinmc.net/api/v1/renders/skins/{uuid}/skin"
            )),
            preview_url: Some(format!(
                "https://skinmc.net/api/v1/renders/skins/{uuid}/full"
            )),
            meta,
        });
    }
    out
}

/// Catalog cache (URL -> entries, 10 min): SkinMC pages are ~750 KB
/// and slow to fetch; tab/page revisits should be instant.
static CATALOG_CACHE: std::sync::OnceLock<
    tokio::sync::Mutex<
        std::collections::HashMap<String, (std::time::Instant, Vec<SkinEntry>)>,
    >,
> = std::sync::OnceLock::new();

fn catalog_cache()
-> &'static tokio::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<SkinEntry>)>>
{
    CATALOG_CACHE.get_or_init(|| tokio::sync::Mutex::new(std::collections::HashMap::new()))
}

async fn fetch_skinmc_catalog(url: &str) -> Result<Vec<SkinEntry>, String> {
    {
        let cache = catalog_cache().lock().await;
        if let Some((at, entries)) = cache.get(url) {
            if at.elapsed() < std::time::Duration::from_secs(600) {
                return Ok(entries.clone());
            }
        }
    }
    let html = http::get_text(url).await?;
    let mut entries = parse_skinmc_cards(&html);
    entries.truncate(18);
    if entries.is_empty() {
        Err(format!("No skins parsed from {url}"))
    } else {
        catalog_cache()
            .lock()
            .await
            .insert(url.to_string(), (std::time::Instant::now(), entries.clone()));
        Ok(entries)
    }
}

fn shuffle_entries(v: &mut Vec<SkinEntry>) {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(1);
    let mut i = v.len();
    while i > 1 {
        i -= 1;
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let j = (seed >> 33) as usize % (i + 1);
        v.swap(i, j);
    }
}

#[cfg(test)]
mod skinmc_tests {
    use super::*;

    #[test]
    fn parse_cards_extracts_uuid_name_meta_preview() {
        let html = r#"<a href="https://skinmc.net/skins/4a622009-12b1-44b5-8356-fd718e02fcd2" class="card"><img src="https://skinmc.net/api/v1/renders/skins/4a622009-12b1-44b5-8356-fd718e02fcd2/full"></a><div class="account-info w-100"><span class="text-truncate">liemac</span><span>30 seconds ago</span><span>1 profile</span></div>"#;
        let out = parse_skinmc_cards(html);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].uuid, "4a622009-12b1-44b5-8356-fd718e02fcd2");
        assert_eq!(out[0].name, "liemac");
        assert_eq!(out[0].meta.as_deref(), Some("30 seconds ago"));
        assert_eq!(
            out[0].preview_url.as_deref(),
            Some("https://skinmc.net/api/v1/renders/skins/4a622009-12b1-44b5-8356-fd718e02fcd2/full")
        );
    }

    #[test]
    fn parse_cards_empty_on_garbage() {
        assert!(parse_skinmc_cards("<html>no skins here</html>").is_empty());
    }
}

/// Fetch profile (name -> uuid + skin url) via Mojang's session server.
/// GET sessionserver.mojang.com/session/minecraft/profile/<uuid> needs a
/// uuid, so first hit api.mojang.com/users/profiles/minecraft/<name>.
pub async fn lookup_profile(name: &str) -> Result<(String, Option<String>), String> {
    let u = format!("{MOJANG_API}/users/profiles/minecraft/{}", urlencoding::encode(name));
    let v = http::get_json(&u).await?;
    let uuid = v["id"].as_str().ok_or("Player not found")?.to_string();
    let uuid_dashed = undash(&uuid);
    let p = http::get_json(&format!("{SESSION_SERVER}/session/minecraft/profile/{uuid_dashed}")).await?;
    let skin = profile_skin_url(&p);
    Ok((uuid, skin))
}

/// Undash a 32-char uuid into 8-4-4-4-12 form.
fn undash(u: &str) -> String {
    if u.len() == 32 {
        format!(
            "{}-{}-{}-{}-{}",
            &u[0..8], &u[8..12], &u[12..16], &u[16..20], &u[20..32]
        )
    } else {
        u.to_string()
    }
}

/// Extract the SKIN texture url from a profile document.
fn profile_skin_url(profile: &Value) -> Option<String> {
    let props = profile["properties"].as_array()?;
    for p in props {
        if p["name"] == "textures" {
            let b64 = p["value"].as_str()?;
            // value is base64 JSON; decode
            if let Ok(raw) = base64_decode(b64) {
                if let Ok(tex) = serde_json::from_slice::<Value>(&raw) {
                    let url = tex["textures"]["SKIN"]["url"].as_str().map(str::to_string);
                    if let Some(u) = url {
                        return Some(u);
                    }
                }
            }
        }
    }
    None
}

/// Minimal standard base64 decoder (no padding requirement).
pub fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits = 0u32;
    for c in s.bytes() {
        if c == b'=' || c == b'\n' || c == b'\r' {
            continue;
        }
        let idx = TABLE.iter().position(|&t| t == c).ok_or_else(|| format!("bad base64 byte {c}"))? as u32;
        buf = (buf << 6) | idx;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod b64_tests {
    use super::base64_decode;
    #[test]
    fn roundtrip_known() {
        // base64 of {"a":1}
        let d = base64_decode("eyJhIjoxfQ==").unwrap();
        assert_eq!(d, br#"{"a":1}"#);
        // base64 of "" is "" — decode of "====" gives empty
        assert!(base64_decode("").unwrap().is_empty());
    }
}

/// The skins grid command: `mode` = trending | new | random |
/// `tagged:<slug>`. Mojang has no catalog/tags API, so browse modes
/// are fetched from SkinMC's catalog and parsed; any failure falls
/// back to the curated famous-players list resolved via Mojang.
/// A non-empty `query` always does a direct Mojang username lookup.
#[tauri::command]
pub async fn search_skins(
    app: AppHandle,
    mode: String,
    query: String,
    page: Option<u64>,
) -> Result<Vec<SkinEntry>, String> {
    let _ = app;
    let q = query.trim();
    if !q.is_empty() {
        // Direct username lookup
        if let Ok((uuid, skin)) = lookup_profile(q).await {
            return Ok(vec![SkinEntry {
                name: q.to_string(),
                uuid,
                skin_url: skin,
                preview_url: None,
                meta: None,
            }]);
        }
        return Ok(vec![]);
    }

    let random_page = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() % 10 + 1)
        .unwrap_or(1);
    let page = page.unwrap_or(1).max(1);
    let catalog_url = match mode.as_str() {
        "new" => format!("https://skinmc.net/skins?page={page}"),
        "random" => format!("https://skinmc.net/skins?page={random_page}"),
        _ if mode.starts_with("tagged:") => {
            let slug = mode["tagged:".len()..].trim().to_lowercase();
            let slug = if SKINMC_TAGS.contains(&slug.as_str()) {
                slug
            } else {
                "cool".to_string()
            };
            format!("https://skinmc.net/skins/tagged/{slug}?page={page}")
        }
        _ => format!("https://skinmc.net/skins?sort=popular&page={page}"), // trending
    };
    if let Ok(mut entries) = fetch_skinmc_catalog(&catalog_url).await {
        if mode == "random" {
            shuffle_entries(&mut entries);
        }
        if !entries.is_empty() {
            return Ok(entries);
        }
    }

    // Fallback: rotate/reorder the curated list per mode.
    let mut names: Vec<String> = match mode.as_str() {
        "new" => TRENDING.iter().rev().map(|s| s.to_string()).collect(),
        "random" => {
            let mut v: Vec<String> = TRENDING.iter().map(|s| s.to_string()).collect();
            // simple LCG shuffle with time seed
            let mut seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as u64)
                .unwrap_or(1);
            let mut i = v.len();
            while i > 1 {
                i -= 1;
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let j = (seed >> 33) as usize % (i + 1);
                v.swap(i, j);
            }
            v
        }
        _ => TRENDING.iter().map(|s| s.to_string()).collect(), // trending (also "tagged")
    };
    // Later pages rotate the fallback list so page 2+ differs.
    if page > 1 && !names.is_empty() {
        let shift = ((page - 1) * 6) as usize % names.len();
        names.rotate_left(shift);
    }
    // Resolve profiles in parallel (was 18 sequential Mojang lookups —
    // the main source of fallback-mode slowness).
    let results = futures::future::join_all(names.iter().take(18).map(|n| lookup_profile(n))).await;
    let out = results
        .into_iter()
        .zip(names.iter())
        .filter_map(|(r, n)| {
            r.ok().map(|(uuid, skin)| SkinEntry {
                name: n.clone(),
                uuid,
                skin_url: skin,
                preview_url: None,
                meta: None,
            })
        })
        .collect();
    Ok(out)
}

/// Get the current skin of an arbitrary username (used by the preview pane).
#[tauri::command]
pub async fn profile_skin(app: AppHandle, username: String) -> Result<SkinEntry, String> {
    let _ = app;
    let (uuid, skin) = lookup_profile(&username).await?;
    Ok(SkinEntry {
        name: username,
        uuid,
        skin_url: skin,
        preview_url: None,
        meta: None,
    })
}

/// Apply a skin (by username) to the currently selected account. For
/// Microsoft accounts this calls the Mojang profile API with the bearer
/// token; offline accounts can only mimic (store the url for preview).
#[tauri::command]
pub async fn apply_skin(app: AppHandle, username: String) -> Result<serde_json::Value, String> {
    let (uuid, skin) = lookup_profile(&username).await?;
    let state = state::State::global();
    let mut accounts = state.accounts.write().await;
    if let Some(sel) = accounts.first_mut() { // selected account is kept at the front (see select_account)
        sel.skin_url = skin.clone();
        sel.skin_source_uuid = Some(uuid.clone());
        sel.skin_preview_url = None; // stale snapshot of the previous skin
        state::save_accounts(&app, &accounts).await?;
        return Ok(serde_json::json!({ "applied": username, "skin": skin, "skinSourceUuid": uuid }));
    }
    Err("No account selected".into())
}

/// Upload a custom skin PNG for the selected account (needs MS auth to
/// actually change it server-side; otherwise stored locally for preview).
#[tauri::command]
pub async fn upload_skin(app: AppHandle, path: String) -> Result<serde_json::Value, String> {
    let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
    // is it a PNG?
    if bytes.len() < 8 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Err("Not a PNG file".into());
    }
    let state = state::State::global();
    let mut accounts = state.accounts.write().await;
    if let Some(sel) = accounts.first_mut() { // selected account is kept at the front (see select_account)
        // Save into the launcher's skins folder; real upload requires an MS
        // access token via the Mojang profile API.
        let dest = crate::paths::crest_root(&app).join("skins");
        tokio::fs::create_dir_all(&dest).await.map_err(|e| e.to_string())?;
        let file = dest.join(format!("{}.png", sel.name));
        tokio::fs::write(&file, &bytes).await.map_err(|e| e.to_string())?;
        sel.skin_url = Some(format!("file://{}", file.to_string_lossy()));
        sel.skin_source_uuid = None;
        sel.skin_preview_url = None;
        state::save_accounts(&app, &accounts).await?;
        return Ok(serde_json::json!({ "uploaded": file.to_string_lossy() }));
    }
    Err("No account selected".into())
}

/// Save a posed preview snapshot (PNG data URL captured from the 3D
/// preview canvas) for the selected account. The account drawer shows
/// this snapshot instead of the flat frontal render.
#[tauri::command]
pub async fn save_skin_preview(app: AppHandle, data_url: String) -> Result<String, String> {
    let b64 = data_url
        .strip_prefix("data:image/png;base64,")
        .ok_or("bad preview data")?;
    let bytes = base64_decode(b64)?;
    if bytes.len() < 8 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Err("preview is not a PNG".into());
    }
    let state = state::State::global();
    let mut accounts = state.accounts.write().await;
    let sel = accounts
        .first_mut() // selected account is kept at the front (see select_account)
        .ok_or("No account selected")?;
    let dir = crate::paths::crest_root(&app).join("skins");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    let file = dir.join(format!("{}-preview.png", sel.name));
    tokio::fs::write(&file, &bytes)
        .await
        .map_err(|e| e.to_string())?;
    let url = format!("file://{}", file.to_string_lossy());
    sel.skin_preview_url = Some(url.clone());
    state::save_accounts(&app, &accounts).await?;
    Ok(url)
}
