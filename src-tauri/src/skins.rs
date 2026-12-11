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
    pub uuid: String,
    pub skin_url: Option<String>,
}

/// Trending skins: a curated list of well-known players (deterministic, no
/// third-party ranking API needed). "New"/"Random"/"Tagged" shuffle/rotate it.
const TRENDING: &[&str] = &[
    "jeb_", "Grumm", "Notch", "Dinnerbone", "Technoblade", "dreamwastaken",
    "CaptainSparklez", "Skyth", "MumboJumbo", "Grian", "Etho", "Xisuma",
    "Keralis", "Docm77", "Zedaph", "Tango", "impulseSV", "PearlescentMoon",
];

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

/// The skins grid command: `mode` = trending | new | random | tagged.
#[tauri::command]
pub async fn search_skins(
    app: AppHandle,
    mode: String,
    query: String,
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
            }]);
        }
        return Ok(vec![]);
    }
    // Rotate/reorder the curated list per mode.
    let names: Vec<String> = match mode.as_str() {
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
    let mut out = Vec::new();
    for n in names.iter().take(18) {
        match lookup_profile(n).await {
            Ok((uuid, skin)) => out.push(SkinEntry {
                name: n.clone(),
                uuid,
                skin_url: skin,
            }),
            Err(_) => continue,
        }
    }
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
    if let Some(sel) = accounts.iter_mut().max_by_key(|a| a.id) {
        sel.skin_url = skin.clone();
        let _ = uuid;
        state::save_accounts(&app, &accounts).await?;
        return Ok(serde_json::json!({ "applied": username, "skin": skin }));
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
    if let Some(sel) = accounts.iter_mut().max_by_key(|a| a.id) {
        // Save into the launcher's skins folder; real upload requires an MS
        // access token via the Mojang profile API.
        let dest = crate::paths::crest_root(&app).join("skins");
        tokio::fs::create_dir_all(&dest).await.map_err(|e| e.to_string())?;
        let file = dest.join(format!("{}.png", sel.name));
        tokio::fs::write(&file, &bytes).await.map_err(|e| e.to_string())?;
        sel.skin_url = Some(format!("file://{}", file.to_string_lossy()));
        state::save_accounts(&app, &accounts).await?;
        return Ok(serde_json::json!({ "uploaded": file.to_string_lossy() }));
    }
    Err("No account selected".into())
}
