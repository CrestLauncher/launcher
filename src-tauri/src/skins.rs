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

/// Minimal PNG decoder (8-bit, non-interlaced, gray/gray+alpha/RGB/
/// RGBA) to RGBA pixels — just enough to sample skin pixels.
fn decode_png_rgba(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if data.len() < 8 || &data[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let (mut w, mut h) = (0u32, 0u32);
    let (mut bit_depth, mut color_type, mut interlace) = (0u8, 0u8, 0u8);
    let mut idat: Vec<u8> = Vec::new();
    let mut pos = 8usize;
    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
        let typ = &data[pos + 4..pos + 8];
        let start = pos + 8;
        let end = start.checked_add(len)?;
        if end + 4 > data.len() {
            return None;
        }
        let chunk = &data[start..end];
        match typ {
            b"IHDR" if chunk.len() >= 13 => {
                w = u32::from_be_bytes(chunk[0..4].try_into().ok()?);
                h = u32::from_be_bytes(chunk[4..8].try_into().ok()?);
                bit_depth = chunk[8];
                color_type = chunk[9];
                interlace = chunk[12];
            }
            b"IDAT" => idat.extend_from_slice(chunk),
            b"IEND" => break,
            _ => {}
        }
        pos = end + 4;
    }
    if w == 0 || h == 0 || bit_depth != 8 || interlace != 0 {
        return None;
    }
    let channels = match color_type {
        0 => 1usize,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    use std::io::Read;
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(&idat[..])
        .read_to_end(&mut raw)
        .ok()?;
    let stride = w as usize * channels;
    if raw.len() < (stride + 1) * h as usize {
        return None;
    }
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    let mut prev = vec![0u8; stride];
    for y in 0..h as usize {
        let row = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        let (filter, src) = (row[0], &row[1..1 + stride]);
        let mut cur = vec![0u8; stride];
        for x in 0..stride {
            let left = if x >= channels { cur[x - channels] } else { 0 };
            let up = prev[x];
            let ul = if x >= channels { prev[x - channels] } else { 0 };
            cur[x] = match filter {
                0 => src[x],
                1 => src[x].wrapping_add(left),
                2 => src[x].wrapping_add(up),
                3 => src[x].wrapping_add(((left as u16 + up as u16) / 2) as u8),
                4 => {
                    let p = left as i32 + up as i32 - ul as i32;
                    let pa = p.abs();
                    let pb = (left as i32 - up as i32).abs();
                    let pc = (ul as i32 - up as i32).abs();
                    let pr = if pa <= pb && pa <= pc {
                        left
                    } else if pb <= pc {
                        up
                    } else {
                        ul
                    };
                    src[x].wrapping_add(pr)
                }
                _ => return None,
            };
        }
        for px in cur.chunks_exact(channels) {
            match channels {
                1 => out.extend_from_slice(&[px[0], px[0], px[0], 255]),
                2 => out.extend_from_slice(&[px[0], px[0], px[0], px[1]]),
                3 => out.extend_from_slice(&[px[0], px[1], px[2], 255]),
                _ => out.extend_from_slice(px),
            }
        }
        prev = cur;
    }
    Some((w, h, out))
}

/// Slim vs classic model, mirroring skinview-utils' inferModelType:
/// slim skins leave classic-only arm columns transparent (or fill
/// them solid black/white). 64x32 legacy skins are always classic.
pub(crate) fn infer_slim(data: &[u8]) -> bool {
    let Some((w, h, px)) = decode_png_rgba(data) else {
        return false;
    };
    if w == 0 || w % 64 != 0 || h < 64 {
        return false;
    }
    let scale = (w / 64) as usize;
    let width = w as usize;
    let at = |x: usize, y: usize| {
        let i = (y * width + x) * 4;
        (px[i], px[i + 1], px[i + 2], px[i + 3])
    };
    // (x, y, w, h) in 64x64 units: right arm bottom/back, left arm bottom/back
    let regions = [(50usize, 16usize, 2usize, 4usize), (54, 20, 2, 12), (42, 48, 2, 4), (46, 52, 2, 12)];
    let area = |x: usize, y: usize, ww: usize, hh: usize, f: &dyn Fn((u8, u8, u8, u8)) -> bool| {
        (y * scale..(y + hh) * scale).all(|yy| (x * scale..(x + ww) * scale).all(|xx| f(at(xx, yy))))
    };
    regions.iter().any(|&(x, y, ww, hh)| area(x, y, ww, hh, &|p| p.3 != 0xff))
        || regions
            .iter()
            .all(|&(x, y, ww, hh)| area(x, y, ww, hh, &|p| p == (0, 0, 0, 0xff)))
        || regions
            .iter()
            .all(|&(x, y, ww, hh)| area(x, y, ww, hh, &|p| p == (0xff, 0xff, 0xff, 0xff)))
}

/// Persist refreshed Microsoft/Minecraft tokens for one account.
async fn store_ms_tokens(app: &AppHandle, id: u32, token: String, refresh: String, expires_at: i64) {
    let state = state::State::global();
    let mut accounts = state.accounts.write().await;
    if let Some(sel) = accounts.iter_mut().find(|x| x.id == id) {
        if crate::tokens::store_tokens(app, &sel.uuid, Some(&token), Some(&refresh)).is_ok() {
            sel.ms_access_token = None;
            sel.ms_refresh_token = None;
        } else {
            sel.ms_access_token = Some(token);
            sel.ms_refresh_token = Some(refresh);
        }
        sel.ms_expires_at = Some(expires_at);
        let _ = state::save_accounts(app, &accounts).await;
    }
}

/// Fresh Minecraft token from the account's stored refresh token
/// (also persists the rotated tokens).
pub(crate) async fn try_refresh(app: &AppHandle, acct: &state::Account) -> Result<String, String> {
    let refresh = crate::tokens::get_tokens(app, &acct.uuid)
        .1
        .or_else(|| acct.ms_refresh_token.clone().filter(|t| !t.is_empty()))
        .ok_or("no refresh token")?;
    let now = chrono::Utc::now().timestamp();
    let (fresh, new_refresh, exp) = crate::accounts::refresh_minecraft_token(&refresh).await?;
    store_ms_tokens(app, acct.id, fresh.clone(), new_refresh, now + exp).await;
    Ok(fresh)
}

async fn set_profile_skin(token: &str, bytes: &[u8], variant: &str) -> Result<(), String> {
    http::post_multipart_file(
        "https://api.minecraftservices.com/minecraft/profile/skins",
        token,
        "skin.png",
        variant,
        bytes,
    )
    .await
    .map(|_| ())
}

/// Set the skin on the account's Mojang profile. Refreshes the token
/// first when it is (near) expiry, and once more on a 401 (the stored
/// token can be revoked ahead of its timestamp). Returns "applied",
/// "expired: ..." or "failed: ...".
async fn apply_premium_skin(
    app: &AppHandle,
    acct: &state::Account,
    bytes: &[u8],
    variant: &str,
) -> String {
    let now = chrono::Utc::now().timestamp();
    let mut token = crate::tokens::get_tokens(app, &acct.uuid)
        .0
        .or_else(|| acct.ms_access_token.clone().filter(|t| !t.is_empty()));
    let mut refreshed = false;
    let mut refresh_err: Option<String> = None;
    if acct.ms_expires_at.map_or(true, |e| e <= now + 60) {
        match try_refresh(app, acct).await {
            Ok(fresh) => {
                token = Some(fresh);
                refreshed = true;
            }
            Err(e) => refresh_err = Some(e),
        }
    }
    let Some(tok) = token else {
        return match refresh_err {
            Some(e) => format!("expired: {e}"),
            None => "expired: sign in again".to_string(),
        };
    };
    match set_profile_skin(&tok, bytes, variant).await {
        Ok(()) => "applied".to_string(),
        Err(e) if e.contains("401") && !refreshed => match try_refresh(app, acct).await {
            Ok(fresh) => match set_profile_skin(&fresh, bytes, variant).await {
                Ok(()) => "applied".to_string(),
                Err(e2) => format!("failed: {e2}"),
            },
            Err(e2) => format!("expired: {e2}"),
        },
        Err(e) => format!("failed: {e}"),
    }
}

/// Apply the exact skin shown on a card to the selected account. The
/// texture is stored as a data URL so the UI never has to look the
/// player up again. For Microsoft accounts the skin is also set on
/// the Mojang profile (Minecraft Services API) so it shows in game,
/// in singleplayer and multiplayer alike. Returns
/// `{ "name", "remote" }` where remote is "applied" (premium profile
/// updated), "offline" (local only), "expired: ..." (sign in again)
/// or "failed: ..." — a remote failure never undoes the local store.
#[tauri::command]
pub async fn apply_skin(
    app: AppHandle,
    name: String,
    skin_url: String,
    account_id: Option<u32>,
) -> Result<serde_json::Value, String> {
    // Download before taking the lock so a slow host blocks nothing.
    let texture = crate::accounts::skin_texture(skin_url).await?;
    let bytes = {
        let b64 = texture
            .strip_prefix("data:image/png;base64,")
            .ok_or("texture is not a PNG data URL")?;
        base64_decode(b64)?
    };
    let variant = if infer_slim(&bytes) { "SLIM" } else { "CLASSIC" };
    let state = state::State::global();

    // Target account: explicit id from the UI, else the front
    // (selected) account. Captured before any further network work
    // so switching accounts mid-apply cannot redirect the skin.
    let acct = {
        let accounts = state.accounts.read().await;
        match account_id {
            Some(id) => accounts.iter().find(|a| a.id == id).cloned(),
            None => accounts.first().cloned(),
        }
    };
    let Some(acct) = acct else {
        return Err(format!("No account selected for {name}"));
    };

    // 1) Local store first, targeted by id — if this fails, nothing
    // remote was touched.
    {
        let mut accounts = state.accounts.write().await;
        let sel = accounts
            .iter_mut()
            .find(|x| x.id == acct.id)
            .ok_or_else(|| format!("Account changed while applying {name}"))?;
        sel.skin_url = Some(texture);
        sel.skin_source_uuid = None;
        sel.skin_preview_url = None; // stale snapshot of the previous skin
        state::save_accounts(&app, &accounts).await?;
    }

    // 2) Premium: also set it on the Mojang profile.
    let remote = if crate::accounts::is_microsoft(&acct) {
        apply_premium_skin(&app, &acct, &bytes, variant).await
    } else {
        "offline".to_string()
    };
    Ok(serde_json::json!({ "name": name, "remote": remote }))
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
pub async fn save_skin_preview(
    app: AppHandle,
    account_id: Option<u32>,
    data_url: String,
) -> Result<String, String> {
    let b64 = data_url
        .strip_prefix("data:image/png;base64,")
        .ok_or("bad preview data")?;
    let bytes = base64_decode(b64)?;
    if bytes.len() < 8 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Err("preview is not a PNG".into());
    }
    if bytes.len() > 2_000_000 {
        return Err("preview too large".into());
    }
    let state = state::State::global();
    let mut accounts = state.accounts.write().await;
    let sel = match account_id {
        Some(id) => accounts.iter_mut().find(|a| a.id == id),
        None => accounts.first_mut(), // selected account is kept at the front
    }
    .ok_or("No account selected")?;
    // Stored inline: the webview cannot load file:// images.
    let url = data_url.clone();
    sel.skin_preview_url = Some(url.clone());
    state::save_accounts(&app, &accounts).await?;
    Ok(url)
}
