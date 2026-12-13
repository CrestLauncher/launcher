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

/// Loader slugs Modrinth reports in a project's `categories` (from
/// GET /tag/loader, filtered to loaders supporting mods). Used to split
/// result categories into display tags vs. loaders.
const LOADER_SLUGS: &[&str] = &[
    "babric", "bta-babric", "bukkit", "bungeecord", "datapack", "fabric", "folia", "forge",
    "geyser", "java-agent", "legacy-fabric", "liteloader", "modloader", "neoforge",
    "nilloader", "ornithe", "paper", "purpur", "quilt", "rift", "spigot", "sponge",
    "velocity", "waterfall",
];

/// Mod category slugs (GET /tag/category, project_type=mod,
/// header=categories) used only as the offline fallback when the live
/// fetch fails.
const FALLBACK_CATEGORY_SLUGS: &[&str] = &[
    "adventure", "cursed", "decoration", "economy", "equipment", "food", "game-mechanics",
    "library", "magic", "management", "minigame", "mobs", "optimization", "social", "storage",
    "technology", "transportation", "utility", "worldgen",
];

/// Normalize a facet value to the lowercase slug Modrinth stores
/// (`categories:Fabric` matches nothing; `categories:fabric` does).
fn facet_slug(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Display label for a slug: "game-mechanics" → "Game Mechanics",
/// with a few hand-tuned spellings.
fn tag_label(slug: &str) -> String {
    match slug {
        "neoforge" => return "NeoForge".into(),
        "bta-babric" => return "BTA Babric".into(),
        _ => {}
    }
    slug.split('-')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn tag_option(slug: &str) -> serde_json::Value {
    serde_json::json!({ "value": slug, "label": tag_label(slug) })
}

/// Environment filter → Modrinth side facets. "Client" means usable on
/// the client (required or optional), likewise "Server". Unknown values
/// fall back to the old either-side form (lowercased).
fn environment_facets(e: &str) -> Vec<String> {
    match facet_slug(e).as_str() {
        "" => Vec::new(),
        "client" => vec!["client_side:required".into(), "client_side:optional".into()],
        "server" => vec!["server_side:required".into(), "server_side:optional".into()],
        other if other.contains(':') => vec![other.to_string()],
        other => vec![format!("client_side:{other}"), format!("server_side:{other}")],
    }
}

/// Project id of a search hit. Modrinth search hits carry
/// `project_id` (there is no `id` field — reading it made every
/// result's id "" and crashed Svelte's keyed each blocks).
fn hit_project_id(h: &serde_json::Value) -> String {
    h["project_id"]
        .as_str()
        .or_else(|| h["id"].as_str())
        .unwrap_or_default()
        .to_string()
}

fn hit_is_excluded(categories: &[String], excludes: &[String]) -> bool {
    categories.iter().any(|c| {
        let cs = facet_slug(c);
        excludes.iter().any(|e| facet_slug(e) == cs)
    })
}

/// Parse GET /tag/game_version → release versions, newest first
/// (the API already returns them in date order).
fn parse_game_versions(v: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(arr) = v.as_array() {
        for g in arr {
            if g["version_type"].as_str() == Some("release") {
                if let Some(ver) = g["version"].as_str() {
                    if !ver.is_empty() && !out.contains(&ver.to_string()) {
                        out.push(ver.to_string());
                    }
                }
            }
        }
    }
    out
}

/// Parse GET /tag/category → mod categories as {value,label} options.
fn parse_categories(v: &serde_json::Value) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = Vec::new();
    if let Some(arr) = v.as_array() {
        for c in arr {
            if c["project_type"].as_str() == Some("mod")
                && c["header"].as_str() == Some("categories")
            {
                if let Some(name) = c["name"].as_str() {
                    let slug = facet_slug(name);
                    if !slug.is_empty()
                        && !out.iter().any(|o: &serde_json::Value| o["value"] == slug)
                    {
                        out.push(tag_option(&slug));
                    }
                }
            }
        }
    }
    out
}

/// Parse GET /tag/loader → loaders supporting mods, as {value,label}.
fn parse_loaders(v: &serde_json::Value) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = Vec::new();
    if let Some(arr) = v.as_array() {
        for l in arr {
            let supports_mod = l["supported_project_types"]
                .as_array()
                .map(|a| a.iter().any(|t| t.as_str() == Some("mod")))
                .unwrap_or(false);
            if supports_mod {
                if let Some(name) = l["name"].as_str() {
                    let slug = facet_slug(name);
                    if !slug.is_empty()
                        && !out.iter().any(|o: &serde_json::Value| o["value"] == slug)
                    {
                        out.push(tag_option(&slug));
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod facet_tests {
    use super::*;

    #[test]
    fn slug_and_label() {
        assert_eq!(facet_slug("  Fabric "), "fabric");
        assert_eq!(tag_label("game-mechanics"), "Game Mechanics");
        assert_eq!(tag_label("neoforge"), "NeoForge");
        assert_eq!(tag_label("adventure"), "Adventure");
    }

    #[test]
    fn environment_mapping() {
        assert_eq!(
            environment_facets("Client"),
            vec!["client_side:required", "client_side:optional"]
        );
        assert_eq!(
            environment_facets("server"),
            vec!["server_side:required", "server_side:optional"]
        );
        assert!(environment_facets("").is_empty());
        assert_eq!(environment_facets("client_side:required"), vec!["client_side:required"]);
    }

    #[test]
    fn parse_game_versions_releases_only() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"version":"26.4","version_type":"release"},{"version":"26.4-rc-1","version_type":"snapshot"},{"version":"1.21.5","version_type":"release"},{"version":"1.21.5","version_type":"release"}]"#,
        )
        .unwrap();
        assert_eq!(parse_game_versions(&v), vec!["26.4", "1.21.5"]);
    }

    #[test]
    fn parse_categories_mod_only() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"name":"Adventure","project_type":"mod","header":"categories"},{"name":"audio","project_type":"resourcepack","header":"features"},{"name":"magic","project_type":"mod","header":"categories"}]"#,
        )
        .unwrap();
        let out = parse_categories(&v);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["value"], "adventure");
        assert_eq!(out[0]["label"], "Adventure");
        assert_eq!(out[1]["value"], "magic");
    }

    #[test]
    fn parse_loaders_mod_only() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"name":"fabric","supported_project_types":["mod","project"]},{"name":"canvas","supported_project_types":["shader","project"]},{"name":"NeoForge","supported_project_types":["mod"]}]"#,
        )
        .unwrap();
        let out = parse_loaders(&v);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["value"], "fabric");
        assert_eq!(out[1]["value"], "neoforge");
        assert_eq!(out[1]["label"], "NeoForge");
    }

    #[test]
    fn project_id_from_search_hit() {
        let h: serde_json::Value =
            serde_json::from_str(r#"{"project_id":"AANobbMI","slug":"sodium"}"#).unwrap();
        assert_eq!(hit_project_id(&h), "AANobbMI");
        let h2: serde_json::Value = serde_json::from_str(r#"{"id":"legacy1"}"#).unwrap();
        assert_eq!(hit_project_id(&h2), "legacy1");
        let h3: serde_json::Value = serde_json::from_str(r#"{}"#).unwrap();
        assert_eq!(hit_project_id(&h3), "");
    }

    #[test]
    fn excluded_hits_detected() {
        let cats = vec!["fabric".to_string(), "optimization".to_string()];
        assert!(hit_is_excluded(&cats, &["fabric".to_string()]));
        assert!(!hit_is_excluded(&cats, &["forge".to_string()]));
        assert!(hit_is_excluded(&cats, &["Fabric".to_string()]));
    }
}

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
    exclude_loaders: Option<Vec<String>>,
    categories: Option<Vec<String>>,
    exclude_categories: Option<Vec<String>>,
    environment: Option<String>,
    sort: Option<String>,
    offset: Option<u64>,
    limit: Option<u64>,
) -> Result<Vec<ModResult>, String> {
    // Build a Modrinth "facet" filter: [["versions:1.21.5"],["categories:fabric"],["project_type:mod"]]
    // Facet values must be the lowercase slugs Modrinth stores —
    // `categories:Fabric` matches nothing (verified live).
    let mut facets: Vec<Vec<String>> = Vec::new();
    if let Some(v) = game_version.as_deref() {
        let v = v.trim();
        if !v.is_empty() {
            facets.push(vec![format!("versions:{v}")]);
        }
    }
    for group_src in [&loaders, &categories] {
        if let Some(vals) = group_src {
            let group: Vec<String> = vals
                .iter()
                .map(|l| facet_slug(l))
                .filter(|l| !l.is_empty())
                .map(|l| format!("categories:{l}"))
                .collect();
            if !group.is_empty() {
                facets.push(group);
            }
        }
    }
    if let Some(e) = environment.as_deref() {
        let ef = environment_facets(e);
        if !ef.is_empty() {
            facets.push(ef);
        }
    }
    facets.push(vec!["project_type:mod".into()]);

    // Modrinth facets have no NOT form, so exclusions post-filter hits.
    // With exclusions we page through search results (100 at a time,
    // capped at 1000 raw hits) collecting matches until the requested
    // count is filled — a single over-fetch can miss almost everything
    // when the excluded loader dominates the top hits.
    let requested = limit.unwrap_or(20).clamp(1, 100);
    let mut excludes: Vec<String> = Vec::new();
    for src in [&exclude_loaders, &exclude_categories] {
        if let Some(vals) = src {
            for v in vals {
                let s = facet_slug(v);
                if !s.is_empty() && !excludes.contains(&s) {
                    excludes.push(s);
                }
            }
        }
    }

    let sort_param = match sort.as_deref() {
        Some("Downloads") => "downloads",
        Some("Follows") => "follows",
        Some("Recently updated") => "updated",
        Some("Newest") => "newest",
        _ => "relevance",
    };

    let facets_q = if facets.is_empty() {
        String::new()
    } else {
        format!(
            "&facets={}",
            urlencoding::encode(&serde_json::to_string(&facets).map_err(|e| e.to_string())?)
        )
    };
    let base_offset = offset.unwrap_or(0);
    let search_url = |lim: u64, off: u64| {
        format!(
            "{MODRINTH}/search?query={}&limit={}&offset={}&index={}{}",
            urlencoding::encode(&query),
            lim,
            off,
            sort_param,
            facets_q
        )
    };

    let mut hits: Vec<serde_json::Value> = Vec::new();
    if excludes.is_empty() {
        let v = modrinth_get_json(&app, &search_url(requested, base_offset)).await?;
        hits = v["hits"].as_array().cloned().unwrap_or_default();
    } else {
        let mut raw_fetched: u64 = 0;
        loop {
            let v = modrinth_get_json(&app, &search_url(100, base_offset + raw_fetched)).await?;
            let total = v["total_hits"].as_u64().unwrap_or(0);
            let page = v["hits"].as_array().cloned().unwrap_or_default();
            if page.is_empty() {
                break;
            }
            raw_fetched += page.len() as u64;
            for h in page {
                let cats: Vec<String> = h["categories"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                if !hit_is_excluded(&cats, &excludes) {
                    hits.push(h);
                }
            }
            if hits.len() as u64 >= requested
                || raw_fetched >= 1000
                || (total > 0 && base_offset + raw_fetched >= total)
            {
                break;
            }
        }
    }
    // Dedupe by project id (index shifts between pages can repeat a
    // hit) so the UI's keyed lists never see duplicate keys.
    {
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        hits.retain(|h| {
            let k = hit_project_id(h);
            k.is_empty() || seen.insert(k)
        });
    }
    hits.truncate(requested as usize);
    let mut out = Vec::new();
    for h in hits {
        let cat: Vec<String> = h["categories"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        // Split categories into display tags vs. loaders (Modrinth
        // reports loaders inside the same `categories` array).
        let is_loader = |c: &String| LOADER_SLUGS.contains(&facet_slug(c).as_str());
        let mut tags: Vec<String> = Vec::new();
        for c in &cat {
            if !is_loader(c) && !tags.contains(c) {
                tags.push(c.clone());
            }
        }
        let versions: Vec<String> = h["versions"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        out.push(ModResult {
            id: hit_project_id(&h),
            slug: h["slug"].as_str().unwrap_or_default().to_string(),
            name: h["title"].as_str().unwrap_or_default().to_string(),
            author: h["author"].as_str().unwrap_or_default().to_string(),
            description: h["description"].as_str().unwrap_or_default().to_string(),
            downloads: human(h["downloads"].as_u64().unwrap_or(0)),
            likes: human(h["follows"].as_u64().unwrap_or(0)),
            updated: rel(h["date_modified"].as_str().unwrap_or_default()),
            icon_url: h["icon_url"].as_str().map(str::to_string),
            tags,
            loaders: cat.iter().filter(|c| is_loader(c)).cloned().collect(),
            versions,
        });
    }
    Ok(out)
}

/// Facets cache: Modrinth's tag lists change rarely, so a successful
/// fetch is reused for an hour (failed fetches aren't cached — the
/// next Mods-page visit retries instead of sticking to fallbacks).
static FACETS_CACHE: std::sync::OnceLock<
    tokio::sync::Mutex<Option<(std::time::Instant, serde_json::Value)>>,
> = std::sync::OnceLock::new();

fn facets_cache() -> &'static tokio::sync::Mutex<Option<(std::time::Instant, serde_json::Value)>> {
    FACETS_CACHE.get_or_init(|| tokio::sync::Mutex::new(None))
}

async fn fallback_game_versions() -> Vec<String> {
    let state = crate::state::State::global();
    let manifest = state.manifest.read().await;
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
    if versions.is_empty() {
        versions = ["26.4", "1.21.5", "1.21.4", "1.21.1", "1.20.4", "1.16.5"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    }
    versions
}

/// The filter groups the UI sidebar shows, mirroring modpage.html:
/// Game Version (single), Loader (multi), Categories, Environment (single).
/// Versions/tags/loaders are fetched live from Modrinth's tag endpoints
/// (releases only for versions); each section falls back independently
/// (Mojang manifest / baked-in lists) when Modrinth is unreachable.
#[tauri::command]
pub async fn get_facets(app: AppHandle) -> Result<serde_json::Value, String> {
    {
        let cache = facets_cache().lock().await;
        if let Some((at, v)) = cache.as_ref() {
            if at.elapsed() < std::time::Duration::from_secs(3600) {
                return Ok(v.clone());
            }
        }
    }

    let gv_url = format!("{MODRINTH}/tag/game_version");
    let cat_url = format!("{MODRINTH}/tag/category");
    let ld_url = format!("{MODRINTH}/tag/loader");
    let (gv_r, cat_r, ld_r) = tokio::join!(
        modrinth_get_json(&app, &gv_url),
        modrinth_get_json(&app, &cat_url),
        modrinth_get_json(&app, &ld_url),
    );

    let mut fetched_all = true;

    let game_versions: Vec<String> = match &gv_r {
        Ok(v) => {
            let parsed = parse_game_versions(v);
            if parsed.is_empty() {
                fetched_all = false;
                fallback_game_versions().await
            } else {
                parsed
            }
        }
        Err(e) => {
            fetched_all = false;
            events::log(&app, ConsoleLineKind::Warn, &format!("[Mods] Modrinth game versions fetch failed ({e}); using manifest fallback"));
            fallback_game_versions().await
        }
    };

    let categories: Vec<serde_json::Value> = match &cat_r {
        Ok(v) => {
            let parsed = parse_categories(v);
            if parsed.is_empty() {
                fetched_all = false;
                FALLBACK_CATEGORY_SLUGS.iter().map(|s| tag_option(s)).collect()
            } else {
                parsed
            }
        }
        Err(e) => {
            fetched_all = false;
            events::log(&app, ConsoleLineKind::Warn, &format!("[Mods] Modrinth categories fetch failed ({e}); using baked-in list"));
            FALLBACK_CATEGORY_SLUGS.iter().map(|s| tag_option(s)).collect()
        }
    };

    let loaders: Vec<serde_json::Value> = match &ld_r {
        Ok(v) => {
            let parsed = parse_loaders(v);
            if parsed.is_empty() {
                fetched_all = false;
                ["fabric", "forge", "neoforge", "quilt"].iter().map(|s| tag_option(s)).collect()
            } else {
                parsed
            }
        }
        Err(e) => {
            fetched_all = false;
            events::log(&app, ConsoleLineKind::Warn, &format!("[Mods] Modrinth loaders fetch failed ({e}); using baked-in list"));
            ["fabric", "forge", "neoforge", "quilt"].iter().map(|s| tag_option(s)).collect()
        }
    };

    let out = serde_json::json!({
        "gameVersions": game_versions,
        "loaders": loaders,
        "categories": categories,
        "environments": ["Client", "Server"]
    });

    if fetched_all {
        *facets_cache().lock().await = Some((std::time::Instant::now(), out.clone()));
    }
    Ok(out)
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
    loaders: Option<Vec<String>>, // preferred loader slugs (UI filter / card loaders)
) -> Result<serde_json::Value, String> {
    // 1. find the right file (all versions of this project, then pick one
    //    compatible with the requested game version — preferring a build
    //    for one of the requested loaders, never silently installing an
    //    incompatible game's jar).
    let url = format!("{MODRINTH}/project/{}/version", urlencoding::encode(&project));
    let list = modrinth_get_json(&app, &url).await?;
    let arr = list.as_array().cloned().unwrap_or_default();
    let wanted: Vec<String> = loaders
        .unwrap_or_default()
        .iter()
        .map(|l| facet_slug(l))
        .filter(|l| !l.is_empty())
        .collect();
    let for_game = |v: &serde_json::Value| {
        v["game_versions"]
            .as_array()
            .map(|g| g.iter().any(|gv| gv.as_str() == Some(version.as_str())))
            .unwrap_or(false)
    };
    let pick = arr
        .iter()
        .find(|v| {
            for_game(v)
                && (wanted.is_empty()
                    || v["loaders"]
                        .as_array()
                        .map(|ls| {
                            ls.iter()
                                .any(|l| l.as_str().is_some_and(|s| wanted.contains(&facet_slug(s))))
                        })
                        .unwrap_or(false))
        })
        .or_else(|| arr.iter().find(|v| for_game(v)))
        .ok_or_else(|| format!("No version of {project} for Minecraft {version}"))?;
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
