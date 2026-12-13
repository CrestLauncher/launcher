//! Modrinth mod browsing (search, facets, install/uninstall into a version's
//! mods folder). CurseForge is a settings option but Modrinth is the default
//! and implemented here; CurseForge needs an API key and is left as a stub.
//!
//! Modrinth needs no key for public search/downloads, but if the user
//! saved a PAT (Settings → Mods & Loaders, or MODRINTH_API_KEY /
//! MODRINTH_TOKEN env vars) it is sent as the Authorization header on
//! api.modrinth.com requests only — never to CDN file URLs.

use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::paths;
use serde::Serialize;
use tauri::AppHandle;

pub const MODRINTH: &str = "https://api.modrinth.com/v2";

/// Normalize a user-supplied Modrinth token: trim whitespace and drop a
/// `Bearer ` prefix if pasted with one (Modrinth PATs travel raw in the
/// Authorization header, e.g. `Authorization: mrp_…`).
fn normalize_modrinth_token(raw: &str) -> String {
    let t = raw.trim();
    let t = if t.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("bearer ")) {
        t[7..].trim()
    } else {
        t
    };
    t.to_string()
}

/// Pick the effective token: the Settings value wins, then the
/// MODRINTH_API_KEY / MODRINTH_TOKEN environment variables (handy for
/// dev/CI launches). Empty means anonymous.
fn pick_modrinth_key(setting: &str, env_key: Option<String>, env_token: Option<String>) -> String {
    for cand in [Some(setting.to_string()), env_key, env_token] {
        if let Some(k) = cand.map(|v| normalize_modrinth_token(&v)).filter(|v| !v.is_empty()) {
            return k;
        }
    }
    String::new()
}

async fn current_modrinth_key() -> String {
    let setting = crate::state::State::global()
        .settings
        .read()
        .await
        .modrinth_api_key
        .clone();
    pick_modrinth_key(
        &setting,
        std::env::var("MODRINTH_API_KEY").ok(),
        std::env::var("MODRINTH_TOKEN").ok(),
    )
}

/// GET a Modrinth API URL, sending the configured PAT when present.
/// The token goes ONLY to api.modrinth.com (never to CDN file URLs).
/// If Modrinth rejects the token (401/403 — expired/revoked/typo), we
/// log it and retry anonymously so a bad key can't break browsing.
async fn modrinth_get_json(app: &AppHandle, url: &str) -> Result<serde_json::Value, String> {
    let key = current_modrinth_key().await;
    let auth = if key.is_empty() { None } else { Some(key.as_str()) };
    match http::get_json_with_authorization(url, auth).await {
        Ok(v) => Ok(v),
        Err(e) if !key.is_empty() && (e.contains("HTTP 401") || e.contains("HTTP 403")) => {
            events::log(
                app,
                ConsoleLineKind::Warn,
                &format!("[Mods] Modrinth API key rejected ({e}) — retrying anonymously. Check Settings → Mods & Loaders."),
            );
            http::get_json(url).await
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod token_tests {
    use super::{normalize_modrinth_token, pick_modrinth_key};

    #[test]
    fn normalize_strips_bearer_and_space() {
        assert_eq!(normalize_modrinth_token("  mrp_abc  "), "mrp_abc");
        assert_eq!(normalize_modrinth_token("Bearer mrp_abc"), "mrp_abc");
        assert_eq!(normalize_modrinth_token("bearer  mrp_abc "), "mrp_abc");
        assert_eq!(normalize_modrinth_token(""), "");
        assert_eq!(normalize_modrinth_token("   "), "");
    }

    #[test]
    fn pick_prefers_setting_then_env() {
        assert_eq!(pick_modrinth_key("mrp_set", Some("mrp_env".into()), None), "mrp_set");
        assert_eq!(pick_modrinth_key("", Some("mrp_env".into()), Some("mrp_tok".into())), "mrp_env");
        assert_eq!(pick_modrinth_key(" ", None, Some("Bearer mrp_tok".into())), "mrp_tok");
        assert_eq!(pick_modrinth_key("", None, None), "");
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModResult {
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    pub tags: Vec<String>,
    pub downloads: String,
    pub likes: String,
    pub updated: String,
    pub icon_url: Option<String>,
    pub slug: String,
    pub loaders: Vec<String>,
    pub versions: Vec<String>,
}

/// Human "1.2M" style counts.
fn human(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        format!("{n}")
    }
}

#[cfg(test)]
mod human_tests {
    use super::human;
    #[test]
    fn works() {
        assert_eq!(human(0), "0");
        assert_eq!(human(999), "999");
        assert_eq!(human(1_250), "1.2K"); // 1.25 rounds to 1.2 (round-half-even)
        assert_eq!(human(2_400_000), "2.4M");
    }
}

/// "6 hours ago" style relative time.
fn rel(iso: &str) -> String {
    let t = chrono::DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&chrono::Utc))
        .ok();
    match t {
        Some(t) => {
            let now = chrono::Utc::now();
            let diff = now - t;
            let hours = diff.num_hours();
            if hours < 1 {
                format!("{}m ago", diff.num_minutes().max(1))
            } else if hours < 24 {
                format!("{hours}h ago")
            } else {
                format!("{}d ago", diff.num_days())
            }
        }
        None => "recently".into(),
    }
}

#[cfg(test)]
mod rel_tests {
    use super::rel;
    #[test]
    fn parses() {
        let now = chrono::Utc::now().to_rfc3339();
        assert!(rel(&now).contains("ago"));
        assert_eq!(rel("not-a-date"), "recently");
    }
}

/// Search Modrinth. `query` is the text, filters mirror the mockup sidebar.
#[tauri::command]
pub async fn search_mods(
    app: AppHandle,
    query: String,
    game_version: Option<String>,
    loaders: Option<Vec<String>>,
    categories: Option<Vec<String>>,
    environment: Option<String>,
    sort: Option<String>,
    offset: Option<u64>,
    limit: Option<u64>,
) -> Result<Vec<ModResult>, String> {
    // Build a Modrinth "facet" filter: [["versions:1.21.5"],["categories:fabric"],["project_type:mod"]]
    let mut facets: Vec<Vec<String>> = Vec::new();
    if let Some(v) = game_version.as_deref() {
        if !v.is_empty() {
            facets.push(vec![format!("versions:{v}")]);
        }
    }
    if let Some(ls) = &loaders {
        let group: Vec<String> = ls.iter().filter(|l| !l.is_empty()).map(|l| format!("categories:{l}")).collect();
        if !group.is_empty() {
            facets.push(group);
        }
    }
    if let Some(cs) = &categories {
        let group: Vec<String> = cs.iter().filter(|c| !c.is_empty()).map(|c| format!("categories:{c}")).collect();
        if !group.is_empty() {
            facets.push(group);
        }
    }
    if let Some(e) = environment.as_deref() {
        if !e.is_empty() {
            facets.push(vec![format!("client_side:{e}"), format!("server_side:{e}")]);
        }
    }
    facets.push(vec!["project_type:mod".into()]);

    let sort_param = match sort.as_deref() {
        Some("Downloads") => "downloads",
        Some("Follows") => "follows",
        Some("Recently updated") => "updated",
        Some("Newest") => "newest",
        _ => "relevance",
    };

    let mut url = format!(
        "{MODRINTH}/search?query={}&limit={}&offset={}&index={}",
        urlencoding::encode(&query),
        limit.unwrap_or(20).clamp(1, 100),
        offset.unwrap_or(0),
        sort_param
    );
    if !facets.is_empty() {
        let f = serde_json::to_string(&facets).map_err(|e| e.to_string())?;
        url.push_str(&format!("&facets={}", urlencoding::encode(&f)));
    }

    let v = modrinth_get_json(&app, &url).await?;
    let hits = v["hits"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for h in hits {
        let cat: Vec<String> = h["categories"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        // filter out loader names from categories for display tags
        let loader_names = ["fabric", "forge", "neoforge", "quilt", "liteloader"];
        let tags: Vec<String> = cat
            .iter()
            .filter(|c| !loader_names.contains(&c.as_str()))
            .take(4)
            .cloned()
            .collect();
        let versions: Vec<String> = h["versions"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        out.push(ModResult {
            id: h["id"].as_str().unwrap_or_default().to_string(),
            slug: h["slug"].as_str().unwrap_or_default().to_string(),
            name: h["title"].as_str().unwrap_or_default().to_string(),
            author: h["author"].as_str().unwrap_or_default().to_string(),
            description: h["description"].as_str().unwrap_or_default().to_string(),
            downloads: human(h["downloads"].as_u64().unwrap_or(0)),
            likes: human(h["follows"].as_u64().unwrap_or(0)),
            updated: rel(h["date_modified"].as_str().unwrap_or_default()),
            icon_url: h["icon_url"].as_str().map(str::to_string),
            tags,
            loaders: cat.iter().filter(|c| loader_names.contains(&c.as_str())).cloned().collect(),
            versions,
        });
    }
    Ok(out)
}

/// The filter groups the UI sidebar shows, mirroring modpage.html:
/// Game Version (single), Loader (multi), Categories, Environment (single).
#[tauri::command]
pub async fn get_facets(app: AppHandle) -> Result<serde_json::Value, String> {
    let state = crate::state::State::global();
    let manifest = state.manifest.read().await;
    // The mockup list (26.1.2 … 1.21.9); when the manifest has these they
    // are used as-is, newest first.
    let mut versions: Vec<String> = manifest
        .as_ref()
        .map(|m| {
            m.versions
                .iter()
                .filter(|v| v.kind == "release")
                .take(30)
                .map(|v| v.id.clone())
                .collect()
        })
        .unwrap_or_default();
    let reference = [
        "26.1.2", "26.1.1", "26.1", "1.21.11", "1.21.10", "1.21.9",
    ];
    for r in reference {
        if !versions.iter().any(|v| v == r) {
            versions.insert(0, r.to_string());
        }
    }
    versions.truncate(6);
    let _ = app;
    Ok(serde_json::json!({
        "gameVersions": versions,
        "loaders": ["Fabric", "Forge", "NeoForge"],
        "categories": ["Adventure", "Cursed", "Decoration", "Economy", "Equipment", "Food"],
        "environments": ["Client", "Server"]
    }))
}

/// Installed mods for a version (reads the mods dir).
#[tauri::command]
pub async fn list_installed_mods(app: AppHandle, version: String) -> Result<Vec<serde_json::Value>, String> {
    let dir = paths::mods_dir(&app, &version);
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.path().extension().map(|x| x == "jar").unwrap_or(false) {
                out.push(serde_json::json!({
                    "file": e.file_name().to_string_lossy(),
                    "size": e.metadata().map(|m| m.len()).unwrap_or(0),
                }));
            }
        }
    }
    out.sort_by(|a, b| a["file"].as_str().cmp(&b["file"].as_str()));
    Ok(out)
}

/// Download the primary file of a mod version for a game version.
#[tauri::command]
pub async fn install_mod(
    app: AppHandle,
    project: String, // slug or id
    version: String, // game version, e.g. "1.21.5"
) -> Result<serde_json::Value, String> {
    // 1. find the right file (all versions of this project, then pick one
    //    compatible with the requested game version)
    let url = format!("{MODRINTH}/project/{}/version", urlencoding::encode(&project));
    let list = modrinth_get_json(&app, &url).await?;
    let arr = list.as_array().cloned().unwrap_or_default();
    let pick = arr
        .iter()
        .find(|v| v["game_versions"].as_array().map(|g| g.iter().any(|gv| gv.as_str() == Some(version.as_str()))).unwrap_or(false))
        .or_else(|| arr.first())
        .ok_or("No compatible version found")?;
    let file = pick["files"]
        .as_array()
        .and_then(|f| f.iter().find(|f| f["primary"].as_bool().unwrap_or(false)).or_else(|| f.first()))
        .ok_or("No file to download")?;
    let dl = file["url"].as_str().unwrap_or_default();
    let filename = file["filename"].as_str().unwrap_or("mod.jar");
    let dest = paths::mods_dir(&app, &version).join(filename);
    http::download_file(dl, &dest, None, None, &|_d, _t| {}).await?;
    events::log(&app, ConsoleLineKind::Ok, &format!("[Mods] Installed {filename} for {version}"));
    Ok(serde_json::json!({ "installed": filename, "for": version }))
}

/// Remove a mod jar from a version's mods dir.
#[tauri::command]
pub async fn uninstall_mod(app: AppHandle, version: String, file: String) -> Result<bool, String> {
    let p = paths::mods_dir(&app, &version).join(&file);
    if p.exists() {
        tokio::fs::remove_file(p).await.map_err(|e| e.to_string())?;
        events::log(&app, ConsoleLineKind::Warn, &format!("[Mods] Removed {file} from {version}"));
        Ok(true)
    } else {
        Ok(false)
    }
}
