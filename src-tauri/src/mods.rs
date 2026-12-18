//! Modrinth mod browsing (search, facets/tags, install/uninstall into a
//! version's mods folder). Modrinth is the only mod provider, and its
//! public endpoints need no API key — requests go anonymously to
//! api.modrinth.com with our identifying User-Agent (see http.rs).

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
    "babric", "bta-babric", "bukkit", "bungeecord", "canvas", "datapack", "fabric", "folia",
    "forge", "geyser", "iris", "java-agent", "legacy-fabric", "liteloader", "minecraft",
    "modloader", "neoforge", "nilloader", "optifine", "ornithe", "paper", "purpur", "quilt",
    "rift", "spigot", "sponge", "vanilla", "velocity", "waterfall",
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
        // Resolution slugs keep their suffixes verbatim ("8x-", "512x+"):
        // splitting on '-' would turn "8x-" into "8x " (trailing space).
        "8x-" => return "8x-".into(),
        "512x+" => return "512x+".into(),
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

/// Parse GET /tag/category → categories for one project type/header
/// (mods/modpacks: "categories"; resource packs/shaders: "features")
/// as {value,label} options.
fn parse_categories_for(v: &serde_json::Value, project_type: &str, header: &str) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = Vec::new();
    if let Some(arr) = v.as_array() {
        for c in arr {
            if c["project_type"].as_str() == Some(project_type)
                && c["header"].as_str() == Some(header)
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

/// Mod categories (the original parse_categories behavior).
fn parse_categories(v: &serde_json::Value) -> Vec<serde_json::Value> {
    parse_categories_for(v, "mod", "categories")
}

/// Parse GET /tag/loader → loaders supporting one project type
/// (mod/modpack/resourcepack/shader/datapack), as {value,label}.
fn parse_loaders_for(v: &serde_json::Value, project_type: &str) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = Vec::new();
    if let Some(arr) = v.as_array() {
        for l in arr {
            let supports = l["supported_project_types"]
                .as_array()
                .map(|a| a.iter().any(|t| t.as_str() == Some(project_type)))
                .unwrap_or(false);
            if supports {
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

/// Mod loaders (the original parse_loaders behavior).
fn parse_loaders(v: &serde_json::Value) -> Vec<serde_json::Value> {
    parse_loaders_for(v, "mod")
}

/// Display label for a /tag/category header group.
fn facet_group_label(header: &str) -> String {
    match header {
        "categories" => "Categories".into(),
        "features" => "Features".into(),
        "resolutions" => "Resolutions".into(),
        "performance impact" => "Performance Impact".into(),
        other => tag_label(other),
    }
}

/// One sidebar tag group {id,label,options} for a project type/header.
fn tag_group(v: &serde_json::Value, project_type: &str, header: &str) -> serde_json::Value {
    serde_json::json!({
        "id": if header == "performance impact" { "performance" } else { header },
        "label": facet_group_label(header),
        "options": parse_categories_for(v, project_type, header),
    })
}

/// Per-type tag groups over the same /tag/category response:
/// mod/modpack/datapack have just Categories (datapacks reuse the mod
/// vocabulary in Modrinth's search index — there are no datapack tags),
/// resource packs add Features + Resolutions, shaders add Features +
/// Performance Impact. Groups with no options are dropped.
fn build_tag_groups(v: &serde_json::Value, mod_categories: &[serde_json::Value]) -> serde_json::Value {
    let cat_group = |options: Vec<serde_json::Value>| {
        serde_json::json!({
            "id": "categories",
            "label": "Categories",
            "options": options,
        })
    };
    let keep = |groups: Vec<serde_json::Value>| -> Vec<serde_json::Value> {
        groups
            .into_iter()
            .filter(|g| g["options"].as_array().map(|a| !a.is_empty()).unwrap_or(false))
            .collect()
    };
    serde_json::json!({
        "mod": keep(vec![cat_group(mod_categories.to_vec())]),
        "modpack": keep(vec![tag_group(v, "modpack", "categories")]),
        "resourcepack": keep(vec![
            tag_group(v, "resourcepack", "categories"),
            tag_group(v, "resourcepack", "features"),
            tag_group(v, "resourcepack", "resolutions"),
        ]),
        "shader": keep(vec![
            tag_group(v, "shader", "categories"),
            tag_group(v, "shader", "features"),
            tag_group(v, "shader", "performance impact"),
        ]),
        "datapack": keep(vec![cat_group(mod_categories.to_vec())]),
    })
}

/// Loader options per project type. Datapacks reuse the mod loader
/// list (minus the catch-all "datapack" loader, which matches every
/// datapack): Modrinth's search index carries version loaders such
/// as fabric/forge/paper in datapack hits' categories.
fn build_loaders_by_type(v: &serde_json::Value, mod_loaders: &[serde_json::Value]) -> serde_json::Value {
    let datapack_loaders: Vec<serde_json::Value> = mod_loaders
        .iter()
        .filter(|o| o["value"].as_str() != Some("datapack"))
        .cloned()
        .collect();
    serde_json::json!({
        "mod": mod_loaders,
        "modpack": parse_loaders_for(v, "modpack"),
        "resourcepack": parse_loaders_for(v, "resourcepack"),
        "shader": parse_loaders_for(v, "shader"),
        "datapack": datapack_loaders,
    })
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
        assert_eq!(tag_label("8x-"), "8x-");
        assert_eq!(tag_label("512x+"), "512x+");
        assert_eq!(tag_label("16x"), "16x");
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
    fn parse_categories_for_other_types() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"name":"audio","project_type":"resourcepack","header":"features"},{"name":"Adventure","project_type":"modpack","header":"categories"},{"name":"magic","project_type":"shader","header":"features"}]"#,
        )
        .unwrap();
        let rp = parse_categories_for(&v, "resourcepack", "features");
        assert_eq!(rp.len(), 1);
        assert_eq!(rp[0]["value"], "audio");
        let mp = parse_categories_for(&v, "modpack", "categories");
        assert_eq!(mp.len(), 1);
        assert_eq!(mp[0]["value"], "adventure");
        let sh = parse_categories_for(&v, "shader", "features");
        assert_eq!(sh.len(), 1);
        assert_eq!(sh[0]["value"], "magic");
    }

    #[test]
    fn build_tag_groups_per_type() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"name":"realistic","project_type":"resourcepack","header":"categories"},{"name":"audio","project_type":"resourcepack","header":"features"},{"name":"512x+","project_type":"resourcepack","header":"resolutions"},{"name":"potato","project_type":"shader","header":"performance impact"},{"name":"shadows","project_type":"shader","header":"features"},{"name":"adventure","project_type":"modpack","header":"categories"}]"#,
        )
        .unwrap();
        let mod_cats = vec![tag_option("worldgen")];
        let groups = build_tag_groups(&v, &mod_cats);
        let rp = groups["resourcepack"].as_array().unwrap();
        assert_eq!(rp.len(), 3);
        assert_eq!(rp[0]["label"], "Categories");
        assert_eq!(rp[1]["label"], "Features");
        assert_eq!(rp[2]["label"], "Resolutions");
        assert_eq!(rp[2]["options"][0]["value"], "512x+");
        let sh = groups["shader"].as_array().unwrap();
        assert_eq!(sh.len(), 2);
        assert_eq!(sh[1]["id"], "performance");
        assert_eq!(sh[1]["label"], "Performance Impact");
        assert_eq!(sh[1]["options"][0]["value"], "potato");
        // Datapacks reuse the mod category vocabulary.
        assert_eq!(groups["datapack"][0]["options"][0]["value"], "worldgen");
        assert_eq!(groups["modpack"][0]["options"][0]["value"], "adventure");
    }

    #[test]
    fn build_loaders_by_type_filters() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"name":"fabric","supported_project_types":["mod","modpack"]},{"name":"iris","supported_project_types":["shader"]},{"name":"minecraft","supported_project_types":["resourcepack"]},{"name":"datapack","supported_project_types":["datapack","mod"]}]"#,
        )
        .unwrap();
        let mod_loaders = parse_loaders(&v);
        let by = build_loaders_by_type(&v, &mod_loaders);
        assert_eq!(by["modpack"].as_array().unwrap().len(), 1);
        assert_eq!(by["shader"][0]["value"], "iris");
        assert_eq!(by["resourcepack"][0]["value"], "minecraft");
        // Catch-all datapack loader dropped from the datapack list.
        let dp: Vec<&str> = by["datapack"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["value"].as_str().unwrap())
            .collect();
        assert_eq!(dp, vec!["fabric"]);
    }

    #[test]
    fn available_loaders_filters_by_game_version() {
        let arr: Vec<serde_json::Value> = serde_json::from_str(
            r#"[{"game_versions":["1.21.5"],"loaders":["NeoForge"]},{"game_versions":["1.20.1"],"loaders":["fabric"]},{"game_versions":["1.21.5"],"loaders":["neoforge","forge"]}]"#,
        )
        .unwrap();
        assert_eq!(
            available_loaders(&arr, Some("1.21.5")),
            vec!["neoforge".to_string(), "forge".to_string()]
        );
        assert_eq!(available_loaders(&arr, Some("1.19.2")), Vec::<String>::new());
        assert_eq!(
            available_loaders(&arr, None),
            vec!["neoforge".to_string(), "fabric".to_string(), "forge".to_string()]
        );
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
    query: String,
    project_type: Option<String>,
    game_version: Option<String>,
    loaders: Option<Vec<String>>,
    exclude_loaders: Option<Vec<String>>,
    categories: Option<Vec<String>>,
    exclude_categories: Option<Vec<String>>,
    facet_groups: Option<Vec<Vec<String>>>,
    environment: Option<String>,
    sort: Option<String>,
    offset: Option<u64>,
    limit: Option<u64>,
) -> Result<Vec<ModResult>, String> {
    // Build a Modrinth "facet" filter: [["versions:1.21.5"],["categories:fabric"],["project_type:mod"]]
    // Facet values must be the lowercase slugs Modrinth stores —
    // `categories:Fabric` matches nothing (verified live).
    let ptype = match project_type
        .as_deref()
        .map(facet_slug)
        .as_deref()
    {
        Some("modpack") => "modpack",
        Some("resourcepack") => "resourcepack",
        Some("shader") => "shader",
        Some("datapack") => "datapack",
        _ => "mod",
    };
    let mut facets: Vec<Vec<String>> = Vec::new();
    if let Some(v) = game_version.as_deref() {
        let v = v.trim();
        if !v.is_empty() {
            facets.push(vec![format!("versions:{v}")]);
        }
    }
    // Loaders apply to mods, modpacks, shaders and datapacks
    // (resource packs have only the trivial "minecraft" loader).
    // Environment facets only apply to mods. Category-style facets
    // apply to every type, each with its own slug vocabulary.
    if ptype != "resourcepack" {
        if let Some(vals) = &loaders {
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
    if ptype == "mod" {
        if let Some(e) = environment.as_deref() {
            let ef = environment_facets(e);
            if !ef.is_empty() {
                facets.push(ef);
            }
        }
    }
    // Legacy single category group (OR within the group).
    if let Some(vals) = &categories {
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
    // Per-group facets: OR within each group, AND across groups
    // (e.g. resourcepack Features=audio AND Resolutions=16x).
    if let Some(groups) = &facet_groups {
        for vals in groups {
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
    facets.push(vec![format!("project_type:{ptype}")]);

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
        let v = http::get_json(&search_url(requested, base_offset)).await?;
        hits = v["hits"].as_array().cloned().unwrap_or_default();
    } else {
        let mut raw_fetched: u64 = 0;
        loop {
            let v = http::get_json(&search_url(100, base_offset + raw_fetched)).await?;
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
        http::get_json(&gv_url),
        http::get_json(&cat_url),
        http::get_json(&ld_url),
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

    // Per-type tag groups + loader lists from the same responses.
    // tagGroups is the primary shape; the flat legacy fields stay
    // for older frontends (resourcePackCategories/shaderCategories
    // now mean the true "categories" header, not "features").
    // Build tagGroups and loadersByType independently: a failure of
    // one Modrinth endpoint must not discard the other's results.
    let tag_groups = match &cat_r {
        Ok(v) => build_tag_groups(v, &categories),
        // Still emit mod/datapack groups from the fallback categories
        // (already resolved above) instead of an empty object.
        Err(_) => build_tag_groups(&serde_json::json!([]), &categories),
    };
    let loaders_by_type = match &ld_r {
        Ok(lv) => build_loaders_by_type(lv, &loaders),
        Err(_) => {
            let datapack_fallback: Vec<serde_json::Value> = loaders
                .iter()
                .filter(|o| o["value"].as_str() != Some("datapack"))
                .cloned()
                .collect();
            serde_json::json!({
                "mod": loaders.clone(),
                "modpack": loaders.clone(),
                "datapack": datapack_fallback,
            })
        }
    };
    let (modpack_categories, resourcepack_categories, shader_categories, resourcepack_features, resourcepack_resolutions, shader_features, shader_performance) = match &cat_r {
        Ok(v) => (
            parse_categories_for(v, "modpack", "categories"),
            parse_categories_for(v, "resourcepack", "categories"),
            parse_categories_for(v, "shader", "categories"),
            parse_categories_for(v, "resourcepack", "features"),
            parse_categories_for(v, "resourcepack", "resolutions"),
            parse_categories_for(v, "shader", "features"),
            parse_categories_for(v, "shader", "performance impact"),
        ),
        Err(_) => (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()),
    };

    let out = serde_json::json!({
        "gameVersions": game_versions,
        "loaders": loaders,
        "loadersByType": loaders_by_type,
        "categories": categories,
        "tagGroups": tag_groups,
        "modpackCategories": modpack_categories,
        "resourcePackCategories": resourcepack_categories,
        "resourcePackFeatures": resourcepack_features,
        "resourcePackResolutions": resourcepack_resolutions,
        "shaderCategories": shader_categories,
        "shaderFeatures": shader_features,
        "shaderPerformance": shader_performance,
        "environments": ["Client", "Server"]
    });

    if fetched_all {
        *facets_cache().lock().await = Some((std::time::Instant::now(), out.clone()));
    }
    Ok(out)
}

/// Installed mods for a version, identified by SHA-1 against
/// Modrinth when possible (projectId/versionId may be null for
/// files Modrinth does not know).
#[tauri::command]
pub async fn list_installed_mods(app: AppHandle, version: String) -> Result<Vec<serde_json::Value>, String> {
    let installed = identify_installed(&app, &version).await?;
    Ok(installed
        .iter()
        .map(|m| {
            serde_json::json!({
                "file": m.file,
                "size": m.size,
                "projectId": m.project_id,
                "versionId": m.version_id,
                "versionNumber": m.version_number,
                "sha1": m.sha1,
            })
        })
        .collect())
}

// ---------- dependency resolution, compat checks, updates ----------

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DepInfo {
    pub project_id: String,
    pub dependency_type: String,
    pub version_id: Option<String>,
    pub file_name: Option<String>,
}

#[derive(Clone, Debug)]
struct ModVersionInfo {
    version_id: String,
    project_id: String,
    version_number: String,
    name: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    dependencies: Vec<DepInfo>,
    file_name: String,
    url: String,
    sha1: Option<String>,
}

#[derive(Clone, Debug)]
struct InstalledModInfo {
    file: String,
    size: u64,
    sha1: Option<String>,
    project_id: Option<String>,
    version_id: Option<String>,
    version_number: Option<String>,
    name: Option<String>,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    dependencies: Vec<DepInfo>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PreflightIssue {
    pub kind: String, // duplicate | wrong-loader | wrong-version | incompatible | missing-dep
    pub severity: String, // "hard" | "warning"
    pub mod_file: String,
    pub project_id: Option<String>,
    pub message: String,
    pub fix: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MissingDep {
    pub project_id: String,
    pub name: String,
    pub dependency_type: String,
    pub required_by: Vec<String>,
    pub version_id: Option<String>,
    pub version_number: Option<String>,
    pub file_name: Option<String>,
    pub url: Option<String>,
    pub sha1: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub file: String,
    pub project_id: String,
    pub name: String,
    pub old_version: String,
    pub new_version: String,
    pub new_version_id: String,
    pub new_file_name: String,
    pub new_url: String,
    pub sha1: Option<String>,
    pub dependencies: Vec<DepInfo>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModPreflight {
    pub issues: Vec<PreflightIssue>,
    pub missing: Vec<MissingDep>,
    pub updates: Vec<UpdateInfo>,
    pub block_conflict: bool,
}

#[derive(Clone, Debug)]
struct DepRequest {
    project_id: String,
    version_id: Option<String>,
}

#[derive(Clone, Debug)]
struct MissingRaw {
    project_id: String,
    version_id: Option<String>,
    dependency_type: String,
    required_by: Vec<String>,
}

fn str_array(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn parse_dependencies(v: &serde_json::Value) -> Vec<DepInfo> {
    v["dependencies"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|d| {
                    let pid = d["project_id"].as_str()?;
                    Some(DepInfo {
                        project_id: pid.to_string(),
                        dependency_type: d["dependency_type"]
                            .as_str()
                            .unwrap_or("required")
                            .to_string(),
                        version_id: d["version_id"].as_str().map(str::to_string),
                        file_name: d["file_name"].as_str().map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_mod_version(v: &serde_json::Value) -> Option<ModVersionInfo> {
    let files = v["files"].as_array()?;
    let file = files
        .iter()
        .find(|f| f["primary"].as_bool().unwrap_or(false))
        .or_else(|| files.first())?;
    Some(ModVersionInfo {
        version_id: v["id"].as_str()?.to_string(),
        project_id: v["project_id"].as_str()?.to_string(),
        version_number: v["version_number"].as_str().unwrap_or_default().to_string(),
        name: v["name"].as_str().unwrap_or_default().to_string(),
        game_versions: str_array(&v["game_versions"]),
        loaders: str_array(&v["loaders"]),
        dependencies: parse_dependencies(v),
        file_name: file["filename"].as_str().unwrap_or("mod.jar").to_string(),
        url: file["url"].as_str().unwrap_or_default().to_string(),
        sha1: file["hashes"]["sha1"].as_str().map(str::to_string),
    })
}

fn version_compatible(info: &ModVersionInfo, game_version: &str, loader: &str) -> bool {
    let game_ok = info.game_versions.is_empty()
        || info.game_versions.iter().any(|g| g == game_version);
    let loader_ok = loader.is_empty()
        || info.loaders.is_empty()
        || info
            .loaders
            .iter()
            .any(|l| facet_slug(l) == facet_slug(loader));
    game_ok && loader_ok
}

fn pick_compatible(
    candidates: &[ModVersionInfo],
    game_version: &str,
    loader: &str,
    pinned: Option<&str>,
) -> Option<ModVersionInfo> {
    if let Some(pid) = pinned {
        if let Some(hit) = candidates
            .iter()
            .find(|c| c.version_id == pid && version_compatible(c, game_version, loader))
        {
            return Some(hit.clone());
        }
    }
    candidates
        .iter()
        .find(|c| version_compatible(c, game_version, loader))
        .cloned()
}

/// Pure dependency planner: breadth-first over the candidate maps,
/// skipping already-installed projects, guarding cycles/duplicates
/// with a visited set. Returns (versions to install, unmet project ids).
fn plan_dependencies(
    roots: Vec<DepRequest>,
    installed_projects: &std::collections::HashSet<String>,
    versions_by_project: &std::collections::HashMap<String, Vec<ModVersionInfo>>,
    versions_by_id: &std::collections::HashMap<String, ModVersionInfo>,
    game_version: &str,
    loader: &str,
) -> (Vec<ModVersionInfo>, Vec<String>) {
    let mut queue: std::collections::VecDeque<DepRequest> = roots.into();
    let mut visited: std::collections::HashSet<String> = installed_projects.clone();
    let mut planned: Vec<ModVersionInfo> = Vec::new();
    let mut planned_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut unmet: Vec<String> = Vec::new();
    while let Some(req) = queue.pop_front() {
        if !visited.insert(req.project_id.clone()) {
            continue;
        }
        let mut candidates: Vec<ModVersionInfo> = Vec::new();
        if let Some(vid) = &req.version_id {
            if let Some(v) = versions_by_id.get(vid) {
                candidates.push(v.clone());
            }
        }
        if let Some(list) = versions_by_project.get(&req.project_id) {
            candidates.extend(list.iter().cloned());
        }
        match pick_compatible(&candidates, game_version, loader, req.version_id.as_deref()) {
            Some(info) => {
                for d in &info.dependencies {
                    if d.dependency_type == "required" {
                        queue.push_back(DepRequest {
                            project_id: d.project_id.clone(),
                            version_id: d.version_id.clone(),
                        });
                    }
                }
                if planned_ids.insert(info.project_id.clone()) {
                    planned.push(info);
                }
            }
            None => {
                if !unmet.contains(&req.project_id) {
                    unmet.push(req.project_id.clone());
                }
            }
        }
    }
    (planned, unmet)
}

async fn fetch_project_versions(project_id: &str) -> Result<Vec<ModVersionInfo>, String> {
    let url = format!(
        "{MODRINTH}/project/{}/version",
        urlencoding::encode(project_id)
    );
    let list = http::get_json(&url).await?;
    Ok(list
        .as_array()
        .map(|a| a.iter().filter_map(parse_mod_version).collect())
        .unwrap_or_default())
}

async fn project_title(project_id: &str) -> String {
    let url = format!("{MODRINTH}/project/{}", urlencoding::encode(project_id));
    match http::get_json(&url).await {
        Ok(v) => v["title"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(project_id)
            .to_string(),
        Err(_) => project_id.to_string(),
    }
}

/// Fetch candidate versions for every reachable project, then run
/// the pure planner. Returns (versions to install, unmet project ids).
async fn resolve_dependencies(
    roots: Vec<DepRequest>,
    installed_projects: &std::collections::HashSet<String>,
    game_version: &str,
    loader: &str,
) -> (Vec<ModVersionInfo>, Vec<String>) {
    let mut by_project: std::collections::HashMap<String, Vec<ModVersionInfo>> =
        std::collections::HashMap::new();
    let mut by_id: std::collections::HashMap<String, ModVersionInfo> =
        std::collections::HashMap::new();
    let mut pending: Vec<String> = roots.iter().map(|r| r.project_id.clone()).collect();
    let mut planned: Vec<ModVersionInfo> = Vec::new();
    let mut unmet: Vec<String> = Vec::new();
    for _ in 0..12 {
        let mut fetched_any = false;
        let mut next_pending: Vec<String> = Vec::new();
        for pid in pending.drain(..) {
            if by_project.contains_key(&pid) || installed_projects.contains(&pid) {
                continue;
            }
            match fetch_project_versions(&pid).await {
                Ok(list) => {
                    for v in &list {
                        by_id.insert(v.version_id.clone(), v.clone());
                    }
                    by_project.insert(pid, list);
                    fetched_any = true;
                }
                Err(_) => {
                    by_project.insert(pid, Vec::new());
                }
            }
        }
        let (p, u) = plan_dependencies(
            roots.clone(),
            installed_projects,
            &by_project,
            &by_id,
            game_version,
            loader,
        );
        planned = p;
        unmet = u;
        for info in &planned {
            for d in &info.dependencies {
                if d.dependency_type == "required"
                    && !installed_projects.contains(&d.project_id)
                    && !by_project.contains_key(&d.project_id)
                    && !next_pending.contains(&d.project_id)
                {
                    next_pending.push(d.project_id.clone());
                }
            }
        }
        if next_pending.is_empty() {
            break;
        }
        pending = next_pending;
        if !fetched_any && pending.iter().all(|p| by_project.contains_key(p)) {
            break;
        }
    }
    (planned, unmet)
}

fn sha1_hex(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    hex::encode(Sha1::digest(bytes))
}

/// Identify installed jars by SHA-1 via Modrinth's /version_files.
/// Unknown files (hand-added) come back with no project info.
async fn identify_installed(
    app: &AppHandle,
    version: &str,
) -> Result<Vec<InstalledModInfo>, String> {
    let dir = paths::mods_dir(app, version);
    let mut files: Vec<(String, std::path::PathBuf, u64)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.path().extension().map(|x| x == "jar").unwrap_or(false) {
                files.push((
                    e.file_name().to_string_lossy().to_string(),
                    e.path(),
                    e.metadata().map(|m| m.len()).unwrap_or(0),
                ));
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut infos: Vec<InstalledModInfo> = Vec::new();
    let mut hashes: Vec<String> = Vec::new();
    for (file, path, size) in &files {
        let sha = match tokio::fs::read(path).await {
            Ok(bytes) => Some(sha1_hex(&bytes)),
            Err(_) => None,
        };
        if let Some(s) = &sha {
            hashes.push(s.clone());
        }
        infos.push(InstalledModInfo {
            file: file.clone(),
            size: *size,
            sha1: sha,
            project_id: None,
            version_id: None,
            version_number: None,
            name: None,
            game_versions: Vec::new(),
            loaders: Vec::new(),
            dependencies: Vec::new(),
        });
    }
    if !hashes.is_empty() {
        if let Ok(resp) = http::post_json(
            &format!("{MODRINTH}/version_files"),
            &serde_json::json!({ "hashes": hashes, "algorithm": "sha1" }),
        )
        .await
        {
            if let Some(obj) = resp.as_object() {
                let by_hash: std::collections::HashMap<String, ModVersionInfo> = obj
                    .iter()
                    .filter_map(|(h, v)| parse_mod_version(v).map(|i| (h.clone(), i)))
                    .collect();
                for info in &mut infos {
                    if let Some(sha) = &info.sha1 {
                        if let Some(mv) = by_hash.get(sha) {
                            info.project_id = Some(mv.project_id.clone());
                            info.version_id = Some(mv.version_id.clone());
                            info.version_number = Some(mv.version_number.clone());
                            info.name = Some(mv.name.clone());
                            info.game_versions = mv.game_versions.clone();
                            info.loaders = mv.loaders.clone();
                            info.dependencies = mv.dependencies.clone();
                        }
                    }
                }
            }
        }
    }
    Ok(infos)
}

/// Fetch metadata for pinned required deps whose exact build is
/// not installed (but whose project is), so missing_dependencies
/// can tell "older build installed" apart from "newer compatible
/// build installed". Fetch failures just leave the pin unknown,
/// which the caller treats as unsatisfied (the old strict behavior).
async fn fetch_pinned_infos(
    installed: &[InstalledModInfo],
) -> std::collections::HashMap<String, ModVersionInfo> {
    let installed_projects: std::collections::HashSet<String> = installed
        .iter()
        .filter_map(|m| m.project_id.clone())
        .collect();
    let installed_versions: std::collections::HashSet<String> = installed
        .iter()
        .filter_map(|m| m.version_id.clone())
        .collect();
    let mut want: Vec<String> = Vec::new();
    for m in installed {
        if m.project_id.is_none() {
            continue;
        }
        for d in &m.dependencies {
            if d.dependency_type != "required" {
                continue;
            }
            if let Some(vid) = &d.version_id {
                if installed_projects.contains(&d.project_id)
                    && !installed_versions.contains(vid)
                    && !want.contains(vid)
                {
                    want.push(vid.clone());
                }
            }
        }
    }
    let mut out = std::collections::HashMap::new();
    for vid in want {
        let url = format!(
            "{MODRINTH}/version/{}",
            urlencoding::encode(&vid)
        );
        if let Ok(v) = http::get_json(&url).await {
            if let Some(info) = parse_mod_version(&v) {
                out.insert(vid, info);
            }
        }
    }
    out
}

async fn compute_missing(installed: &[InstalledModInfo]) -> Vec<MissingRaw> {
    let pinned = fetch_pinned_infos(installed).await;
    missing_dependencies(installed, &pinned)
}

/// Required dependencies of identified mods that are not satisfied
/// by an installed project. A dep that pins an exact version ID is
/// also satisfied by a compatible newer-or-equal build of that
/// project (`pinned` carries the pinned builds' metadata): mods pin
/// the build they were tested against, but a newer patch build of
/// the same mod (e.g. Iris pinned to Sodium 0.9.3 while 0.9.4 is
/// installed) must not be reported missing — treating it as missing
/// made "install missing deps" add the pinned build *alongside* the
/// newer one, producing a duplicate-project hard conflict and a
/// permanently unlaunchable instance.
fn missing_dependencies(
    installed: &[InstalledModInfo],
    pinned: &std::collections::HashMap<String, ModVersionInfo>,
) -> Vec<MissingRaw> {
    let installed_projects: std::collections::HashSet<String> = installed
        .iter()
        .filter_map(|m| m.project_id.clone())
        .collect();
    let installed_versions: std::collections::HashSet<String> = installed
        .iter()
        .filter_map(|m| m.version_id.clone())
        .collect();
    let mut out: Vec<MissingRaw> = Vec::new();
    for m in installed {
        if m.project_id.is_none() {
            continue;
        }
        for d in &m.dependencies {
            if d.dependency_type != "required" {
                continue;
            }
            let satisfied = installed_projects.contains(&d.project_id)
                && match &d.version_id {
                    None => true,
                    Some(vid) if installed_versions.contains(vid) => true,
                    Some(vid) => match pinned.get(vid) {
                        Some(pin) => installed
                            .iter()
                            .filter(|b| b.project_id.as_deref() == Some(d.project_id.as_str()))
                            .any(|b| {
                                let newer_or_equal = b.version_number.as_ref().map_or(false, |n| {
                                    crate::versions::version_sort_key(n)
                                        >= crate::versions::version_sort_key(&pin.version_number)
                                });
                                let loader_ok = b.loaders.is_empty()
                                    || pin.loaders.is_empty()
                                    || b.loaders.iter().any(|l| {
                                        pin.loaders
                                            .iter()
                                            .any(|p| facet_slug(p) == facet_slug(l))
                                    });
                                newer_or_equal && loader_ok
                            }),
                        None => false,
                    },
                };
            if satisfied {
                continue;
            }
            match out.iter_mut().find(|r| {
                r.project_id == d.project_id && r.version_id == d.version_id
            }) {
                Some(existing) => {
                    if !existing.required_by.contains(&m.file) {
                        existing.required_by.push(m.file.clone());
                    }
                }
                None => out.push(MissingRaw {
                    project_id: d.project_id.clone(),
                    version_id: d.version_id.clone(),
                    dependency_type: d.dependency_type.clone(),
                    required_by: vec![m.file.clone()],
                }),
            }
        }
    }
    out
}

fn installed_project_set(installed: &[InstalledModInfo]) -> std::collections::HashSet<String> {
    installed
        .iter()
        .filter_map(|m| m.project_id.clone())
        .collect()
}

/// Compatibility classification (pure; unit-tested). Unknown files
/// are never conflicts. Hard = will not load / declared
/// incompatible; warning = cannot be verified.
fn classify_issues(
    installed: &[InstalledModInfo],
    game_version: &str,
    loader_slug: &str,
    missing: &[MissingRaw],
) -> Vec<PreflightIssue> {
    let mut issues: Vec<PreflightIssue> = Vec::new();
    let push = |kind: &str,
                severity: &str,
                file: &str,
                project_id: Option<String>,
                message: String,
                fix: &str,
                issues: &mut Vec<PreflightIssue>| {
        issues.push(PreflightIssue {
            kind: kind.to_string(),
            severity: severity.to_string(),
            mod_file: file.to_string(),
            project_id,
            message,
            fix: fix.to_string(),
        });
    };

    // Same project installed twice.
    let mut by_project: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for m in installed {
        if let Some(pid) = &m.project_id {
            by_project.entry(pid.clone()).or_default().push(m.file.clone());
        }
    }
    for (pid, files) in &by_project {
        if files.len() > 1 {
            push(
                "duplicate",
                "hard",
                &files.join(", "),
                Some(pid.clone()),
                format!("{} is installed {} times", pid, files.len()),
                "Remove the extra copy in the Mods page.",
                &mut issues,
            );
        }
    }

    let installed_ids: std::collections::HashSet<String> = by_project.keys().cloned().collect();
    let mut incompatible_pairs: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    for m in installed {
        let Some(pid) = &m.project_id else { continue };
        if !loader_slug.is_empty()
            && !m.loaders.is_empty()
            && !m.loaders.iter().any(|l| facet_slug(l) == facet_slug(loader_slug))
        {
            push(
                "wrong-loader",
                "hard",
                &m.file,
                Some(pid.clone()),
                format!("{} is not for the {} loader", m.file, loader_slug),
                "Install the version built for this loader.",
                &mut issues,
            );
        }
        if !m.game_versions.is_empty() && !m.game_versions.iter().any(|g| g == game_version) {
            push(
                "wrong-version",
                "warning",
                &m.file,
                Some(pid.clone()),
                format!("{} is not listed for Minecraft {}", m.file, game_version),
                "Install the build for this game version if available.",
                &mut issues,
            );
        }
        for d in &m.dependencies {
            if d.dependency_type == "incompatible" && installed_ids.contains(&d.project_id) {
                let key = if pid < &d.project_id {
                    (pid.clone(), d.project_id.clone())
                } else {
                    (d.project_id.clone(), pid.clone())
                };
                if incompatible_pairs.insert(key) {
                    push(
                        "incompatible",
                        "hard",
                        &m.file,
                        Some(pid.clone()),
                        format!("{} declares itself incompatible with {}", m.file, d.project_id),
                        "Remove one of the two mods.",
                        &mut issues,
                    );
                }
            }
        }
    }

    for miss in missing {
        push(
            "missing-dep",
            "hard",
            &miss.required_by.join(", "),
            Some(miss.project_id.clone()),
            format!("Missing required dependency {}", miss.project_id),
            "Install it from the Mods page, or enable dependency auto-install.",
            &mut issues,
        );
    }
    issues
}

/// Pick newer compatible versions from a /version_files/update map
/// (keyed by the installed file's SHA-1). Pure; unit-tested.
fn select_updates(
    installed: &[InstalledModInfo],
    by_old_hash: &std::collections::HashMap<String, ModVersionInfo>,
    game_version: &str,
    loader: &str,
) -> Vec<UpdateInfo> {
    let mut out = Vec::new();
    for m in installed {
        let Some(sha) = &m.sha1 else { continue };
        let Some(up) = by_old_hash.get(sha) else { continue };
        if Some(&up.version_id) == m.version_id.as_ref() {
            continue;
        }
        if !version_compatible(up, game_version, loader) {
            continue;
        }
        out.push(UpdateInfo {
            file: m.file.clone(),
            project_id: up.project_id.clone(),
            name: m
                .name
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| up.name.clone()),
            old_version: m.version_number.clone().unwrap_or_default(),
            new_version: up.version_number.clone(),
            new_version_id: up.version_id.clone(),
            new_file_name: up.file_name.clone(),
            new_url: up.url.clone(),
            sha1: up.sha1.clone(),
            dependencies: up.dependencies.clone(),
        });
    }
    out
}

async fn compute_updates(
    installed: &[InstalledModInfo],
    game_version: &str,
    loader: &str,
) -> Result<Vec<UpdateInfo>, String> {
    let hashes: Vec<String> = installed
        .iter()
        .filter_map(|m| m.sha1.clone())
        .collect();
    if hashes.is_empty() {
        return Ok(Vec::new());
    }
    let resp = http::post_json(
        &format!("{MODRINTH}/version_files/update"),
        &serde_json::json!({ "hashes": hashes, "algorithm": "sha1" }),
    )
    .await?;
    let mut by_hash: std::collections::HashMap<String, ModVersionInfo> =
        std::collections::HashMap::new();
    if let Some(obj) = resp.as_object() {
        for (h, v) in obj {
            if let Some(info) = parse_mod_version(v) {
                by_hash.insert(h.clone(), info);
            }
        }
    }
    Ok(select_updates(installed, &by_hash, game_version, loader))
}

fn loader_slug(kind: crate::loaders::LoaderKind) -> &'static str {
    match kind {
        crate::loaders::LoaderKind::Fabric => "fabric",
        crate::loaders::LoaderKind::Forge => "forge",
        crate::loaders::LoaderKind::NeoForge => "neoforge",
        crate::loaders::LoaderKind::None => "",
    }
}

async fn resolve_selection(
    app: &AppHandle,
    loader: Option<String>,
    addon: Option<String>,
) -> Result<(crate::loaders::LoaderKind, bool), String> {
    let settings = crate::state::State::global()
        .settings
        .read()
        .await
        .clone();
    let _ = app;
    let profile = loader
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&settings.selected_loader);
    let addon_s = addon
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&settings.selected_addon);
    let kind = crate::loaders::resolve_selection(profile, addon_s)?;
    Ok((kind, settings.deps))
}

/// Filenames from Modrinth are untrusted: keep only the final path
/// component and require a .jar name.
fn safe_file_name(name: &str) -> Result<String, String> {
    let base = std::path::Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if base.is_empty() || base == "." || base == ".." || !base.to_ascii_lowercase().ends_with(".jar") {
        return Err(format!("Refusing unsafe mod filename: {name}"));
    }
    Ok(base.to_string())
}

/// Like safe_file_name but also allows .zip — datapack and
/// resource-pack files are zips, mods are jars.
fn safe_download_name(name: &str) -> Result<String, String> {
    let base = std::path::Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let lower = base.to_ascii_lowercase();
    if base.is_empty()
        || base == "."
        || base == ".."
        || !(lower.ends_with(".jar") || lower.ends_with(".zip"))
    {
        return Err(format!("Refusing unsafe download filename: {name}"));
    }
    Ok(base.to_string())
}

/// Extensions are validated per destination kind: mods must stay
/// .jar (the installed-mod scanner only tracks jars in mods/), while
/// pack files (resourcepacks/shaderpacks/datapacks) may be .zip.
async fn download_file_to(
    app: &AppHandle,
    dir: &std::path::Path,
    info: &ModVersionInfo,
    allow_zip: bool,
) -> Result<String, String> {
    let safe = if allow_zip {
        safe_download_name(&info.file_name)?
    } else {
        safe_file_name(&info.file_name)?
    };
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| e.to_string())?;
    let _ = app;
    let dest = dir.join(&safe);
    http::download_file(&info.url, &dest, info.sha1.as_deref(), None, &|_d, _t| {}).await?;
    Ok(safe)
}

async fn download_mod_file(
    app: &AppHandle,
    game_version: &str,
    info: &ModVersionInfo,
) -> Result<String, String> {
    let safe = download_file_to(app, &paths::mods_dir(app, game_version), info, false).await?;
    events::log(
        app,
        ConsoleLineKind::Ok,
        &format!("[Mods] Installed {safe} for {game_version}"),
    );
    Ok(safe)
}

/// Loader slugs (deduped, order-preserving) that have at least one
/// version for the given game version (any version when None).
fn available_loaders(arr: &[serde_json::Value], game_version: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in arr {
        let for_game = match game_version {
            None => true,
            Some(gv) => v["game_versions"]
                .as_array()
                .map(|g| g.iter().any(|g| g.as_str() == Some(gv)))
                .unwrap_or(false),
        };
        if !for_game {
            continue;
        }
        if let Some(ls) = v["loaders"].as_array() {
            for l in ls {
                if let Some(s) = l.as_str() {
                    let slug = facet_slug(s);
                    if !slug.is_empty() && !out.contains(&slug) {
                        out.push(slug);
                    }
                }
            }
        }
    }
    out
}

/// Pick the best version of a project: compatible with the game
/// version (when given), preferring a requested loader.
async fn pick_project_version(
    project: &str,
    game_version: Option<&str>,
    wanted: &[String],
) -> Result<ModVersionInfo, String> {
    let url = format!("{MODRINTH}/project/{}/version", urlencoding::encode(project));
    let list = http::get_json(&url).await?;
    let arr = list.as_array().cloned().unwrap_or_default();
    let for_game = |v: &serde_json::Value| {
        match game_version {
            None => true,
            Some(gv) => v["game_versions"]
                .as_array()
                .map(|g| g.iter().any(|g| g.as_str() == Some(gv)))
                .unwrap_or(false),
        }
    };
    let pick = arr.iter().find(|v| {
        for_game(v)
            && (wanted.is_empty()
                || v["loaders"].as_array().map(|ls| {
                    ls.iter()
                        .any(|l| l.as_str().is_some_and(|s| wanted.contains(&facet_slug(s))))
                }).unwrap_or(false))
    });
    let pick = match pick {
        Some(p) => p,
        // A loader was requested but has no build for this game
        // version: fail loudly instead of silently installing a
        // different loader's jar (the old fallback did exactly that).
        None if !wanted.is_empty() => {
            let avail = available_loaders(&arr, game_version);
            return Err(match game_version {
                Some(gv) if avail.is_empty() => {
                    format!("No version of {project} for Minecraft {gv}")
                }
                Some(gv) => format!(
                    "No {} version of {project} for Minecraft {gv} (available for: {})",
                    wanted.join(", "),
                    avail.join(", ")
                ),
                None => format!("No {} version of {project} found", wanted.join(", ")),
            });
        }
        None => arr.iter().find(|v| for_game(v)).ok_or_else(|| match game_version {
            Some(gv) => format!("No version of {project} for Minecraft {gv}"),
            None => format!("No versions of {project} found"),
        })?,
    };
    parse_mod_version(pick).ok_or_else(|| format!("No downloadable file for {project}"))
}

/// Group raw missing deps by project (merging required_by lists).
fn group_missing(raw: &[MissingRaw]) -> Vec<MissingRaw> {
    let mut out: Vec<MissingRaw> = Vec::new();
    for r in raw {
        match out
            .iter_mut()
            .find(|g| g.project_id == r.project_id && g.version_id == r.version_id)
        {
            Some(g) => {
                for f in &r.required_by {
                    if !g.required_by.contains(f) {
                        g.required_by.push(f.clone());
                    }
                }
            }
            None => out.push(r.clone()),
        }
    }
    out
}

/// Resolve + download every missing required dependency.
/// Returns (installed filenames, unmet display names).
async fn install_missing_for(
    app: &AppHandle,
    game_version: &str,
    loader: &str,
) -> Result<(Vec<String>, Vec<String>), String> {
    let installed = identify_installed(app, game_version).await?;
    let raw = compute_missing(&installed).await;
    if raw.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let roots: Vec<DepRequest> = raw
        .iter()
        .map(|r| DepRequest {
            project_id: r.project_id.clone(),
            version_id: r.version_id.clone(),
        })
        .collect();
    let (planned, unmet_ids) =
        resolve_dependencies(roots, &installed_project_set(&installed), game_version, loader)
            .await;
    let mut done: Vec<String> = Vec::new();
    let mut unmet: Vec<String> = Vec::new();
    let mods_dir = paths::mods_dir(app, game_version);
    for info in &planned {
        // A genuine pinned install replacing an older build of the
        // same project must REMOVE the old jar: two builds of one
        // mod in mods/ is a guaranteed duplicate-project failure.
        let replaced: Vec<String> = installed
            .iter()
            .filter(|m| m.project_id.as_deref() == Some(info.project_id.as_str()))
            .map(|m| m.file.clone())
            .collect();
        match download_mod_file(app, game_version, info).await {
            Ok(f) => {
                for old in &replaced {
                    if old != &f {
                        let _ = tokio::fs::remove_file(mods_dir.join(old)).await;
                    }
                }
                done.push(f)
            }
            Err(e) => unmet.push(format!("{}: {e}", info.file_name)),
        }
    }
    for pid in unmet_ids {
        unmet.push(project_title(&pid).await);
    }
    Ok((done, unmet))
}

/// Structured preflight for the Launch flow: compat issues, missing
/// dependencies (with install candidates when deps are enabled) and
/// available updates. Vanilla (modless) selections and all-settings-
/// off short-circuit to an empty result without network calls.
#[tauri::command]
pub async fn mod_preflight(
    app: AppHandle,
    version: String,
    loader: Option<String>,
    addon: Option<String>,
) -> Result<ModPreflight, String> {
    let settings = crate::state::State::global()
        .settings
        .read()
        .await
        .clone();
    let empty = ModPreflight {
        issues: Vec::new(),
        missing: Vec::new(),
        updates: Vec::new(),
        block_conflict: settings.block_conflict,
    };
    let (kind, _) = match resolve_selection(&app, loader, addon).await {
        Ok(v) => v,
        Err(e) => {
            events::log(&app, ConsoleLineKind::Warn, &format!("[Mods] Preflight skipped: {e}"));
            return Ok(empty);
        }
    };
    let slug = loader_slug(kind);
    if slug.is_empty() || !(settings.compat || settings.deps || settings.auto_update_mods) {
        return Ok(empty);
    }
    let installed = match identify_installed(&app, &version).await {
        Ok(v) => v,
        Err(e) => {
            events::log(
                &app,
                ConsoleLineKind::Warn,
                &format!("[Mods] Mod check skipped (could not read mods folder): {e}"),
            );
            return Ok(empty);
        }
    };
    let raw_missing = compute_missing(&installed).await;
    let issues = if settings.compat {
        classify_issues(&installed, &version, slug, &raw_missing)
    } else {
        Vec::new()
    };

    let mut missing: Vec<MissingDep> = Vec::new();
    if settings.deps && !raw_missing.is_empty() {
        let roots: Vec<DepRequest> = raw_missing
            .iter()
            .map(|r| DepRequest {
                project_id: r.project_id.clone(),
                version_id: r.version_id.clone(),
            })
            .collect();
        let (planned, _unmet) = resolve_dependencies(
            roots,
            &installed_project_set(&installed),
            &version,
            slug,
        )
        .await;
        let planned_by_project: std::collections::HashMap<String, ModVersionInfo> = planned
            .iter()
            .map(|p| (p.project_id.clone(), p.clone()))
            .collect();
        for g in group_missing(&raw_missing) {
            let cand = planned_by_project.get(&g.project_id);
            missing.push(MissingDep {
                name: project_title(&g.project_id).await,
                dependency_type: g.dependency_type.clone(),
                required_by: g.required_by.clone(),
                version_id: cand.map(|c| c.version_id.clone()),
                version_number: cand.map(|c| c.version_number.clone()),
                file_name: cand.map(|c| c.file_name.clone()),
                url: cand.map(|c| c.url.clone()),
                sha1: cand.and_then(|c| c.sha1.clone()),
                project_id: g.project_id.clone(),
            });
        }
    } else {
        for g in group_missing(&raw_missing) {
            missing.push(MissingDep {
                name: g.project_id.clone(),
                dependency_type: g.dependency_type.clone(),
                required_by: g.required_by.clone(),
                version_id: g.version_id.clone(),
                version_number: None,
                file_name: None,
                url: None,
                sha1: None,
                project_id: g.project_id.clone(),
            });
        }
    }

    let updates = if settings.auto_update_mods {
        match compute_updates(&installed, &version, slug).await {
            Ok(u) => u,
            Err(e) => {
                events::log(
                    &app,
                    ConsoleLineKind::Warn,
                    &format!("[Mods] Update check skipped: {e}"),
                );
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    Ok(ModPreflight {
        issues,
        missing,
        updates,
        block_conflict: settings.block_conflict,
    })
}

/// Install every missing required dependency (used by the launch
/// dialog's "Install and launch" choice).
#[tauri::command]
pub async fn install_missing_deps(
    app: AppHandle,
    version: String,
    loader: Option<String>,
    addon: Option<String>,
) -> Result<serde_json::Value, String> {
    let (kind, _) = resolve_selection(&app, loader, addon).await?;
    let slug = loader_slug(kind);
    if slug.is_empty() {
        return Ok(serde_json::json!({ "installed": [], "unmet": [] }));
    }
    let (installed, unmet) = install_missing_for(&app, &version, slug).await?;
    Ok(serde_json::json!({ "installed": installed, "unmet": unmet }))
}

/// Performance-preset bundle per loader (Modrinth slugs). Items
/// without a build for the exact game version are skipped by the
/// resolver/planner — the preset fills itself in as authors ship.
///
/// Slug note: the real Entity Culling is `entityculling` (fabric/
/// forge/neoforge); `entity-culling` is an unrelated Forge-only
/// project, which is why the old Fabric/NeoForge presets silently
/// installed nothing for it. `indium` is deliberately absent —
/// Sodium 0.6+ ships FRAPI support itself and Indium conflicts with it.
const PERFORMANCE_PRESETS: &[(&str, &[&str])] = &[
    (
        "fabric",
        &[
            "sodium",
            "iris",
            "sodium-extra",
            "entityculling",
            "ferrite-core",
            "lithium",
            "immediatelyfast",
            "modernfix",
            "moreculling",
            "badoptimizations",
            "noisium",
            "krypton",
            "threadtweak",
        ],
    ),
    (
        "neoforge",
        &[
            "sodium",
            "sodium-extra",
            "entityculling",
            "ferrite-core",
            "lithium",
            "immediatelyfast",
            "modernfix",
            "moreculling",
            "badoptimizations",
            "noisium",
        ],
    ),
    (
        "forge",
        &[
            "embeddium",
            "oculus",
            "entityculling",
            "ferrite-core",
            "modernfix",
            "badoptimizations",
            "noisium",
        ],
    ),
];

/// Essentials bundle per loader: popular QoL mods
/// (AppleSkin saturation HUD, Jade block info,
/// Xaero's Minimap + World Map, and Mod Menu on Fabric).
/// Availability per version is handled by skipping failures.
const ESSENTIALS_PRESETS: &[(&str, &[&str])] = &[
    (
        "fabric",
        &[
            "appleskin",
            "jade",
            "xaeros-minimap",
            "xaeros-world-map",
            "modmenu",
        ],
    ),
    (
        "neoforge",
        &["appleskin", "jade", "xaeros-minimap", "xaeros-world-map"],
    ),
    (
        "forge",
        &["appleskin", "jade", "xaeros-minimap", "xaeros-world-map"],
    ),
];

/// NULL Engine is first-party and hosted on GitHub (not Modrinth),
/// with versioned jars like `nullengine-1.21.7.jar` or
/// `nullengine-1.20.5.jar`. We check `/releases/latest` first, then
/// fall back to recent `/releases` if the selected version lives in
/// an older release.
const NULLENGINE_LATEST_URL: &str =
    "https://api.github.com/repos/CrestLauncher/nullengine/releases/latest";
const NULLENGINE_RELEASES_URL: &str =
    "https://api.github.com/repos/CrestLauncher/nullengine/releases?per_page=20";

fn is_nullengine_jar(lower_name: &str) -> bool {
    lower_name.starts_with("nullengine")
        && lower_name.ends_with(".jar")
        && !lower_name.contains("-sources")
}

/// True when `name` is a `nullengine*.jar` targeting the exact
/// Minecraft `version` (e.g. `nullengine-1.21.7.jar` matches `1.21.7`
/// but not `1.21` or `1.21.70`; `nullengine-1.21.10.jar` does not
/// match `1.21.1`).
fn nullengine_asset_matches_version(name: &str, version: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if !is_nullengine_jar(&lower) {
        return false;
    }
    let stem = &lower[..lower.len() - 4]; // strip ".jar"
    let ver = version.trim().to_ascii_lowercase();
    if ver.is_empty() {
        return false;
    }
    let bytes = stem.as_bytes();
    let vbytes = ver.as_bytes();
    let is_delim = |b: u8| matches!(b, b'-' | b'_' | b'+');

    let mut pos = 0;
    while let Some(rel) = stem[pos..].find(&ver) {
        let start = pos + rel;
        let end = start + vbytes.len();
        let left_ok = start > 0 && is_delim(bytes[start - 1]);
        let right_ok = end == bytes.len() || is_delim(bytes[end]);
        if left_ok && right_ok {
            return true;
        }
        pos = start + 1;
    }
    false
}

/// Pick the mod jar for `version` from a GitHub release payload:
/// first non-sources `nullengine*.jar` matching the exact version.
/// Returns (asset_name, browser_download_url).
fn pick_nullengine_asset(
    release_json: &serde_json::Value,
    version: &str,
) -> Option<(String, String)> {
    for asset in release_json["assets"].as_array()? {
        let Some(name) = asset["name"].as_str() else {
            continue;
        };
        if !nullengine_asset_matches_version(name, version) {
            continue;
        }
        let url = asset["browser_download_url"].as_str().unwrap_or_default();
        if url.is_empty() {
            continue;
        }
        return Some((name.to_string(), url.to_string()));
    }
    None
}

/// Pick the mod jar for `version` across a GitHub `/releases` array
/// (newest first).
fn pick_nullengine_asset_from_releases(
    releases_json: &serde_json::Value,
    version: &str,
) -> Option<(String, String)> {
    for release in releases_json.as_array()? {
        if let Some(found) = pick_nullengine_asset(release, version) {
            return Some(found);
        }
    }
    None
}

/// Install NULL Engine for the selected Minecraft `version` (+ Fabric)
/// when it is not already in the instance mods dir. Returns the
/// installed filename, or None when already installed or when no build
/// exists for this version. Errors are returned for the caller to fold
/// into `unmet` — presets never abort a launch.
async fn ensure_nullengine_for_version(
    app: &AppHandle,
    version: &str,
) -> Result<Option<String>, String> {
    let dir = paths::mods_dir(app, version);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let lower = e.file_name().to_string_lossy().to_ascii_lowercase();
            if is_nullengine_jar(&lower) {
                return Ok(None);
            }
        }
    }
    let found = match http::get_json(NULLENGINE_LATEST_URL).await {
        Ok(release) => pick_nullengine_asset(&release, version),
        Err(_) => None,
    };
    let (asset_name, url) = match found {
        Some(pair) => pair,
        None => {
            let releases = http::get_json(NULLENGINE_RELEASES_URL).await?;
            match pick_nullengine_asset_from_releases(&releases, version) {
                Some(pair) => pair,
                None => return Ok(None), // no build published for this MC version
            }
        }
    };
    let safe = safe_file_name(&asset_name)?;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    let dest = dir.join(&safe);
    http::download_file(&url, &dest, None, None, &|_d, _t| {}).await?;
    events::log(
        app,
        ConsoleLineKind::Ok,
        &format!("[Mods] Performance preset installed: {safe} (NULL Engine)"),
    );
    Ok(Some(safe))
}

/// Shared preset installer: make sure every item in `preset` is
/// present for this version+loader, installing whatever is missing
/// (plus required deps via the planner). Already-installed projects
/// are skipped by the planner's installed set, so repeat launches
/// are near-free. Failures per item are collected, never fatal —
/// a missing preset item must never block a launch.
async fn ensure_preset_list(
    app: &AppHandle,
    version: &str,
    slug: &str,
    preset: &[&str],
    label: &str,
) -> Result<serde_json::Value, String> {
    if preset.is_empty() {
        return Ok(serde_json::json!({ "installed": [], "unmet": [] }));
    }
    let installed = identify_installed(app, version).await?;
    let installed_projects = installed_project_set(&installed);
    // Slugs -> project ids (the planner's installed-set is keyed by
    // project id, and dep resolution is happiest with real ids).
    let mut roots: Vec<DepRequest> = Vec::new();
    let mut unmet: Vec<String> = Vec::new();
    for slug_name in preset {
        let url = format!("{MODRINTH}/project/{slug_name}");
        match http::get_json(&url).await {
            Ok(v) => {
                let pid = v["id"].as_str().unwrap_or_default().to_string();
                if pid.is_empty() || installed_projects.contains(&pid) {
                    continue;
                }
                roots.push(DepRequest {
                    project_id: pid,
                    version_id: None,
                });
            }
            Err(_) => unmet.push(slug_name.to_string()),
        }
    }
    if roots.is_empty() {
        return Ok(serde_json::json!({ "installed": [], "unmet": unmet }));
    }
    let (planned, unmet_ids) =
        resolve_dependencies(roots, &installed_projects, version, slug).await;
    let mut done: Vec<String> = Vec::new();
    for info in &planned {
        match download_mod_file(app, version, info).await {
            Ok(f) => done.push(f),
            Err(e) => unmet.push(format!("{}: {e}", info.file_name)),
        }
    }
    for pid in unmet_ids {
        unmet.push(project_title(&pid).await);
    }
    if !done.is_empty() {
        events::log(
            app,
            ConsoleLineKind::Ok,
            &format!("[Mods] {label} installed: {}", done.join(", ")),
        );
    }
    Ok(serde_json::json!({ "installed": done, "unmet": unmet }))
}

async fn ensure_preset_for(
    app: &AppHandle,
    version: &str,
    loader: Option<String>,
    addon: Option<String>,
    presets: &[(&str, &[&str])],
    label: &str,
) -> Result<serde_json::Value, String> {
    let (kind, _) = resolve_selection(app, loader, addon).await?;
    let slug = loader_slug(kind);
    if slug.is_empty() {
        return Ok(serde_json::json!({ "installed": [], "unmet": [] }));
    }
    let preset: &[&str] = presets
        .iter()
        .find(|(l, _)| *l == slug)
        .map(|(_, items)| *items)
        .unwrap_or(&[]);
    ensure_preset_list(app, version, slug, preset, label).await
}

/// Auto-install of the performance preset (see
/// ensure_preset_list), plus first-party NULL Engine matching the
/// selected version on Fabric where a release exists.
/// Called from the launch flow when enabled.
#[tauri::command]
pub async fn ensure_performance_preset(
    app: AppHandle,
    version: String,
    loader: Option<String>,
    addon: Option<String>,
) -> Result<serde_json::Value, String> {
    let mut result = ensure_preset_for(
        &app,
        &version,
        loader.clone(),
        addon.clone(),
        PERFORMANCE_PRESETS,
        "Performance preset",
    )
    .await?;
    // Install the matching NULL Engine jar on Fabric when published.
    // Any failure here is folded into `unmet` like every other preset
    // item: never fatal.
    let slug = match resolve_selection(&app, loader, addon).await {
        Ok((kind, _)) => loader_slug(kind),
        Err(_) => "",
    };
    if slug == "fabric" {
        match ensure_nullengine_for_version(&app, &version).await {
            Ok(Some(file)) => {
                if let Some(arr) = result["installed"].as_array_mut() {
                    arr.push(serde_json::Value::String(file));
                }
            }
            Ok(None) => {}
            Err(e) => {
                if let Some(arr) = result["unmet"].as_array_mut() {
                    arr.push(serde_json::Value::String(format!("NULL Engine: {e}")));
                }
            }
        }
    }
    Ok(result)
}

/// Auto-install of the essentials preset: because the user already
/// picked a Crest version + loader in the picker, there's no
/// separate consent step — missing essentials just land on launch
/// (and stay skipped silently on versions without builds).
#[tauri::command]
pub async fn ensure_essentials_preset(
    app: AppHandle,
    version: String,
    loader: Option<String>,
    addon: Option<String>,
) -> Result<serde_json::Value, String> {
    ensure_preset_for(
        &app,
        &version,
        loader,
        addon,
        ESSENTIALS_PRESETS,
        "Essentials preset",
    )
    .await
}

/// Apply all available compatible mod updates: download to a temp
/// file, verify SHA-1, then replace. Failures keep the old version.
/// Afterwards installs any new dependencies the updates require.
#[tauri::command]
pub async fn apply_mod_updates(
    app: AppHandle,
    version: String,
    loader: Option<String>,
    addon: Option<String>,
) -> Result<serde_json::Value, String> {
    let (kind, _) = resolve_selection(&app, loader, addon).await?;
    let slug = loader_slug(kind);
    let mut updated: Vec<String> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    if !slug.is_empty() {
        let installed = identify_installed(&app, &version).await?;
        let updates = compute_updates(&installed, &version, slug).await?;
        let dir = paths::mods_dir(&app, &version);
        for u in &updates {
            let new_name = match safe_file_name(&u.new_file_name) {
                Ok(n) => n,
                Err(e) => {
                    failed.push(format!("{}: {e}", u.name));
                    continue;
                }
            };
            let tmp = dir.join(format!(".crest-tmp-{new_name}"));
            match http::download_file(&u.new_url, &tmp, u.sha1.as_deref(), None, &|_d, _t| {})
                .await
            {
                Ok(()) => {
                    let dest = dir.join(&new_name);
                    let old = dir.join(&u.file);
                    let replaced = tokio::fs::rename(&tmp, &dest)
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|_| {
                            if new_name != u.file {
                                let _ = tokio::fs::remove_file(&old);
                            }
                            Ok(())
                        });
                    match replaced {
                        Ok(()) => {
                            updated.push(format!("{} {} -> {}", u.name, u.old_version, u.new_version));
                            events::log(
                                &app,
                                ConsoleLineKind::Ok,
                                &format!("[Mods] Updated {} to {} ({new_name})", u.name, u.new_version),
                            );
                        }
                        Err(e) => {
                            let _ = tokio::fs::remove_file(&tmp).await;
                            failed.push(format!("{}: {e}", u.name));
                        }
                    }
                }
                Err(e) => {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    failed.push(format!("{}: {e}", u.name));
                }
            }
        }
    }
    let (deps_installed, deps_unmet) = if slug.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        install_missing_for(&app, &version, slug).await?
    };
    Ok(serde_json::json!({
        "updated": updated,
        "installedDeps": deps_installed,
        "failed": failed,
        "unmet": deps_unmet,
    }))
}

/// Backend hard-conflict gate for launch (defense in depth behind
/// the UI dialog). Returns hard-conflict descriptions; network or
/// read failures yield an empty list (launch is never blocked on
/// unverified data).
pub(crate) async fn preflight_hard_conflicts(
    app: &AppHandle,
    version: &str,
    kind: crate::loaders::LoaderKind,
) -> Result<Vec<String>, String> {
    let slug = loader_slug(kind);
    if slug.is_empty() {
        return Ok(Vec::new());
    }
    let settings = crate::state::State::global()
        .settings
        .read()
        .await
        .clone();
    if !settings.compat || !settings.block_conflict {
        return Ok(Vec::new());
    }
    let installed = identify_installed(app, version).await?;
    let missing = compute_missing(&installed).await;
    let issues = classify_issues(&installed, version, slug, &missing);
    Ok(issues
        .into_iter()
        .filter(|i| i.severity == "hard")
        .map(|i| format!("{}: {} ({})", i.mod_file, i.message, i.fix))
        .collect())
}

/// Download the primary file of a mod version for a game version.
#[tauri::command]
pub async fn install_mod(
    app: AppHandle,
    project: String, // slug or id
    version: String, // game version, e.g. "1.21.5"
    loaders: Option<Vec<String>>, // preferred loader slugs (UI filter / card loaders)
) -> Result<serde_json::Value, String> {
    // 1. find the right file (compatible with the requested game
    //    version, preferring a requested loader — never silently
    //    installing an incompatible game's jar).
    let wanted: Vec<String> = loaders
        .unwrap_or_default()
        .iter()
        .map(|l| facet_slug(l))
        .filter(|l| !l.is_empty())
        .collect();
    let info = pick_project_version(&project, Some(&version), &wanted).await?;
    let primary_file = download_mod_file(&app, &version, &info).await?;

    // With dependencies enabled, recursively install missing
    // required deps (skipping projects already present, identified
    // by SHA-1 so hand-added jars count too).
    let mut extra: Vec<String> = Vec::new();
    let mut unmet: Vec<String> = Vec::new();
    let deps_on = crate::state::State::global()
        .settings
        .read()
        .await
        .deps;
    if deps_on {
        let loader_slug = wanted.first().cloned().unwrap_or_default();
        let installed = identify_installed(&app, &version).await.unwrap_or_default();
        let mut installed_projects = installed_project_set(&installed);
        installed_projects.insert(info.project_id.clone());
        let roots: Vec<DepRequest> = info
            .dependencies
            .iter()
            .filter(|d| d.dependency_type == "required")
            .map(|d| DepRequest {
                project_id: d.project_id.clone(),
                version_id: d.version_id.clone(),
            })
            .collect();
        let (planned, unmet_ids) =
            resolve_dependencies(roots, &installed_projects, &version, &loader_slug).await;
        for dep in &planned {
            match download_mod_file(&app, &version, dep).await {
                Ok(f) => extra.push(f),
                Err(e) => unmet.push(format!("{}: {e}", dep.file_name)),
            }
        }
        for pid in unmet_ids {
            unmet.push(project_title(&pid).await);
        }
    }
    Ok(serde_json::json!({
        "installed": primary_file,
        "for": version,
        "dependencies": extra,
        "unmet": unmet,
    }))
}

#[cfg(test)]
mod preflight_tests {
    use super::*;

    fn mv(
        id: &str,
        project: &str,
        gv: &[&str],
        loaders: &[&str],
        deps: Vec<DepInfo>,
    ) -> ModVersionInfo {
        ModVersionInfo {
            version_id: id.to_string(),
            project_id: project.to_string(),
            version_number: id.to_string(),
            name: format!("{project} {id}"),
            game_versions: gv.iter().map(|s| s.to_string()).collect(),
            loaders: loaders.iter().map(|s| s.to_string()).collect(),
            dependencies: deps,
            file_name: format!("{id}.jar"),
            url: format!("https://example.invalid/{id}.jar"),
            sha1: Some(format!("sha-{id}")),
        }
    }
    fn dep(project: &str, ty: &str) -> DepInfo {
        DepInfo {
            project_id: project.to_string(),
            dependency_type: ty.to_string(),
            version_id: None,
            file_name: None,
        }
    }
    fn im(
        file: &str,
        sha: Option<&str>,
        project: Option<&str>,
        version_id: Option<&str>,
        gv: &[&str],
        loaders: &[&str],
        deps: Vec<DepInfo>,
    ) -> InstalledModInfo {
        InstalledModInfo {
            file: file.to_string(),
            size: 0,
            sha1: sha.map(str::to_string),
            project_id: project.map(str::to_string),
            version_id: version_id.map(str::to_string),
            version_number: version_id.map(str::to_string),
            name: project.map(str::to_string),
            game_versions: gv.iter().map(|s| s.to_string()).collect(),
            loaders: loaders.iter().map(|s| s.to_string()).collect(),
            dependencies: deps,
        }
    }

    #[test]
    fn plan_resolves_transitive_and_skips_installed() {
        let libraries = mv("lib1", "lib", &["1.21.5"], &["fabric"], vec![]);
        let feature = mv(
            "feat1",
            "feat",
            &["1.21.5"],
            &["fabric"],
            vec![dep("lib", "required"), dep("opt", "optional")],
        );
        let by_project: std::collections::HashMap<String, Vec<ModVersionInfo>> = [
            ("feat".to_string(), vec![feature]),
            ("lib".to_string(), vec![libraries]),
        ]
        .into_iter()
        .collect();
        let by_id: std::collections::HashMap<String, ModVersionInfo> = by_project
            .values()
            .flatten()
            .map(|v| (v.version_id.clone(), v.clone()))
            .collect();
        let roots = vec![DepRequest {
            project_id: "feat".into(),
            version_id: None,
        }];
        // lib already installed -> only feat is planned; optional skipped.
        let installed: std::collections::HashSet<String> =
            ["lib".to_string()].into_iter().collect();
        let (planned, unmet) =
            plan_dependencies(roots.clone(), &installed, &by_project, &by_id, "1.21.5", "fabric");
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].project_id, "feat");
        assert!(unmet.is_empty());
        // Nothing installed -> feat + lib, cycle-safe.
        let (planned, unmet) = plan_dependencies(
            roots,
            &std::collections::HashSet::new(),
            &by_project,
            &by_id,
            "1.21.5",
            "fabric",
        );
        assert_eq!(planned.len(), 2);
        assert!(unmet.is_empty());
    }

    #[test]
    fn plan_reports_unmet_and_guards_cycles() {
        let a = mv("a1", "a", &["1.21.5"], &["fabric"], vec![dep("b", "required")]);
        let b = mv("b1", "b", &["1.21.5"], &["fabric"], vec![dep("a", "required")]);
        let by_project: std::collections::HashMap<String, Vec<ModVersionInfo>> =
            [("a".to_string(), vec![a]), ("b".to_string(), vec![b])]
                .into_iter()
                .collect();
        let by_id: std::collections::HashMap<String, ModVersionInfo> = by_project
            .values()
            .flatten()
            .map(|v| (v.version_id.clone(), v.clone()))
            .collect();
        let roots = vec![
            DepRequest { project_id: "a".into(), version_id: None },
            DepRequest { project_id: "ghost".into(), version_id: None },
        ];
        let (planned, unmet) = plan_dependencies(
            roots,
            &std::collections::HashSet::new(),
            &by_project,
            &by_id,
            "1.21.5",
            "fabric",
        );
        assert_eq!(planned.len(), 2); // cycle a<->b terminates, each once
        assert_eq!(unmet, vec!["ghost".to_string()]);
    }

    #[test]
    fn pinned_dep_satisfied_by_newer_compatible_build() {
        // Iris pins Sodium 0.9.3 exactly; a newer compatible Sodium
        // build (0.9.4) must satisfy it, an older one must not.
        let mut pin_dep = dep("sodium", "required");
        pin_dep.version_id = Some("vOld".into());
        let iris = im(
            "iris.jar",
            Some("sI"),
            Some("iris"),
            Some("iris1"),
            &["1.21.5"],
            &["fabric"],
            vec![pin_dep],
        );
        let mut pin = mv("vOld", "sodium", &["1.21.5"], &["fabric"], vec![]);
        pin.version_number = "mc1.21.5-0.9.3-fabric".into();
        let pinned: std::collections::HashMap<String, ModVersionInfo> =
            [("vOld".to_string(), pin)].into_iter().collect();

        let mut sodium_new = im(
            "sodium-new.jar",
            Some("sN"),
            Some("sodium"),
            Some("vNew"),
            &["1.21.5"],
            &["fabric"],
            vec![],
        );
        sodium_new.version_number = Some("mc1.21.5-0.9.4-fabric".into());
        assert!(missing_dependencies(&[sodium_new, iris.clone()], &pinned).is_empty());

        let mut sodium_old = im(
            "sodium-old.jar",
            Some("sO"),
            Some("sodium"),
            Some("vOlder"),
            &["1.21.5"],
            &["fabric"],
            vec![],
        );
        sodium_old.version_number = Some("mc1.21.5-0.9.2-fabric".into());
        let missing = missing_dependencies(&[sodium_old, iris], &pinned);
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].project_id, "sodium");
    }

    #[test]
    fn classify_duplicates_loaders_versions_and_incompatible() {
        let installed = vec![
            im("a.jar", Some("s1"), Some("a"), Some("a1"), &["1.21.5"], &["fabric"], vec![dep("b", "incompatible")]),
            im("a-copy.jar", Some("s1"), Some("a"), Some("a1"), &["1.21.5"], &["fabric"], vec![]),
            im("b.jar", Some("s2"), Some("b"), Some("b1"), &["1.21.5"], &["fabric"], vec![]),
            im("wrongloader.jar", Some("s3"), Some("c"), Some("c1"), &["1.21.5"], &["forge"], vec![]),
            im("oldver.jar", Some("s4"), Some("d"), Some("d1"), &["1.20.1"], &["fabric"], vec![]),
            im("mystery.jar", None, None, None, &[], &[], vec![]),
        ];
        let missing = vec![MissingRaw {
            project_id: "lib".into(),
            version_id: None,
            dependency_type: "required".into(),
            required_by: vec!["a.jar".into()],
        }];
        let issues = classify_issues(&installed, "1.21.5", "fabric", &missing);
        let has = |kind: &str, sev: &str| {
            issues.iter().any(|i| i.kind == kind && i.severity == sev)
        };
        assert!(has("duplicate", "hard"));
        assert!(has("incompatible", "hard"));
        assert!(has("wrong-loader", "hard"));
        assert!(has("wrong-version", "warning"));
        assert!(has("missing-dep", "hard"));
        assert!(!issues.iter().any(|i| i.mod_file == "mystery.jar"));
    }

    #[test]
    fn select_updates_picks_only_compatible_newer() {
        let installed = vec![
            im("a.jar", Some("sha-a1"), Some("a"), Some("a1"), &["1.21.5"], &["fabric"], vec![]),
            im("b.jar", Some("sha-b1"), Some("b"), Some("b1"), &["1.21.5"], &["fabric"], vec![]),
        ];
        let mut by_hash: std::collections::HashMap<String, ModVersionInfo> =
            std::collections::HashMap::new();
        by_hash.insert("sha-a1".into(), mv("a2", "a", &["1.21.5"], &["fabric"], vec![]));
        // b's update targets a different game version -> skipped.
        by_hash.insert("sha-b1".into(), mv("b2", "b", &["1.20.1"], &["fabric"], vec![]));
        let out = select_updates(&installed, &by_hash, "1.21.5", "fabric");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].new_version_id, "a2");
        assert_eq!(out[0].file, "a.jar");
    }

    #[test]
    fn safe_names_reject_traversal() {
        assert_eq!(safe_file_name("mod.jar").unwrap(), "mod.jar");
        assert_eq!(safe_file_name("../evil.jar").unwrap(), "evil.jar");
        assert!(safe_file_name("..").is_err());
        assert!(safe_file_name("notes.txt").is_err());
        assert!(safe_file_name("").is_err());
    }

    #[test]
    fn safe_download_names_allow_jar_and_zip() {
        assert_eq!(safe_download_name("pack.zip").unwrap(), "pack.zip");
        assert_eq!(safe_download_name("../pack.zip").unwrap(), "pack.zip");
        assert_eq!(safe_download_name("mod.jar").unwrap(), "mod.jar");
        assert!(safe_download_name("notes.txt").is_err());
    }

    #[test]
    fn pick_nullengine_asset_matches_selected_version() {
        let release = serde_json::json!({
            "tag_name": "v0.2.0",
            "assets": [
                { "name": "checksums.txt", "browser_download_url": "https://example.invalid/checksums.txt" },
                { "name": "nullengine-1.21.7-sources.jar", "browser_download_url": "https://example.invalid/sources.jar" },
                { "name": "nullengine-1.20.5.jar", "browser_download_url": "https://example.invalid/nullengine-1.20.5.jar" },
                { "name": "nullengine-1.21.7.jar", "browser_download_url": "https://example.invalid/nullengine-1.21.7.jar" },
                { "name": "nullengine-1.21.10.jar", "browser_download_url": "https://example.invalid/nullengine-1.21.10.jar" }
            ]
        });
        assert_eq!(
            pick_nullengine_asset(&release, "1.21.7"),
            Some((
                "nullengine-1.21.7.jar".to_string(),
                "https://example.invalid/nullengine-1.21.7.jar".to_string()
            ))
        );
        assert_eq!(
            pick_nullengine_asset(&release, "1.20.5"),
            Some((
                "nullengine-1.20.5.jar".to_string(),
                "https://example.invalid/nullengine-1.20.5.jar".to_string()
            ))
        );
        // Must not prefix-match 1.21.1 against 1.21.10, or 1.21 against 1.21.7.
        assert_eq!(pick_nullengine_asset(&release, "1.21.1"), None);
        assert_eq!(pick_nullengine_asset(&release, "1.21"), None);
    }

    #[test]
    fn pick_nullengine_asset_from_older_release() {
        let releases = serde_json::json!([
            {
                "assets": [
                    { "name": "nullengine-1.21.7.jar", "browser_download_url": "https://example.invalid/nullengine-1.21.7.jar" }
                ]
            },
            {
                "assets": [
                    { "name": "nullengine-1.20.5.jar", "browser_download_url": "https://example.invalid/nullengine-1.20.5.jar" }
                ]
            }
        ]);
        assert_eq!(
            pick_nullengine_asset_from_releases(&releases, "1.20.5"),
            Some((
                "nullengine-1.20.5.jar".to_string(),
                "https://example.invalid/nullengine-1.20.5.jar".to_string()
            ))
        );
        assert_eq!(pick_nullengine_asset_from_releases(&releases, "1.19.4"), None);
    }

    #[test]
    fn pick_nullengine_asset_none_when_no_match() {
        let release = serde_json::json!({
            "assets": [
                { "name": "nullengine-1.20.1-sources.jar", "browser_download_url": "https://example.invalid/sources.jar" },
                { "name": "somethingelse-1.20.1.jar", "browser_download_url": "https://example.invalid/other.jar" },
                { "name": "nullengine-1.20.1.jar" }
            ]
        });
        assert_eq!(pick_nullengine_asset(&release, "1.20.1"), None);
    }

    #[test]
    fn pick_nullengine_asset_malformed_json() {
        assert_eq!(pick_nullengine_asset(&serde_json::json!(null), "1.21.7"), None);
        assert_eq!(pick_nullengine_asset(&serde_json::json!({}), "1.21.7"), None);
        assert_eq!(
            pick_nullengine_asset(&serde_json::json!({ "assets": "nope" }), "1.21.7"),
            None
        );
        assert_eq!(
            pick_nullengine_asset(&serde_json::json!([{ "name": "nullengine-1.21.7.jar" }]), "1.21.7"),
            None
        );
    }
}

/// Install a resource pack, shader pack or datapack file into the
/// selected version instance's resourcepacks/, shaderpacks/ or
/// datapacks/ folder. (Datapacks belong in saves/<world>/datapacks
/// in-game; the instance folder is where the user collects them.)
#[tauri::command]
pub async fn install_project_file(
    app: AppHandle,
    project: String,
    version: String,
    dest_subdir: String,
) -> Result<serde_json::Value, String> {
    if dest_subdir != "resourcepacks"
        && dest_subdir != "shaderpacks"
        && dest_subdir != "datapacks"
    {
        return Err(format!("Unsupported destination: {dest_subdir}"));
    }
    let info = pick_project_version(&project, Some(&version), &[]).await?;
    let dir = paths::instance_dir(&app, &version).join(&dest_subdir);
    let file = download_file_to(&app, &dir, &info, true).await?;
    events::log(
        &app,
        ConsoleLineKind::Ok,
        &format!("[Mods] Installed {file} ({dest_subdir}) for {version}"),
    );
    Ok(serde_json::json!({ "installed": file, "for": version }))
}

struct ZipEntry {
    name: String,
    method: u16,
    comp_size: u32,
    local_offset: u32,
}

/// Parse a ZIP central directory (little-endian records at the end
/// of the archive). Enough for .mrpack files.
fn read_zip_entries(data: &[u8]) -> Result<Vec<ZipEntry>, String> {
    if data.len() < 22 {
        return Err("zip too small".into());
    }
    let start = data.len().saturating_sub(22 + 65536);
    let mut eocd = None;
    let mut i = data.len() - 22;
    loop {
        if data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            eocd = Some(i);
            break;
        }
        if i == start {
            break;
        }
        i -= 1;
    }
    let eocd = eocd.ok_or("zip end record not found")?;
    let total = u16::from_le_bytes(data[eocd + 10..eocd + 12].try_into().unwrap()) as usize;
    let mut p = u32::from_le_bytes(data[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let mut out = Vec::new();
    for _ in 0..total {
        if p + 46 > data.len() || data[p..p + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err("bad zip central directory".into());
        }
        let method = u16::from_le_bytes(data[p + 10..p + 12].try_into().unwrap());
        let comp_size = u32::from_le_bytes(data[p + 20..p + 24].try_into().unwrap());
        let nlen = u16::from_le_bytes(data[p + 28..p + 30].try_into().unwrap()) as usize;
        let elen = u16::from_le_bytes(data[p + 30..p + 32].try_into().unwrap()) as usize;
        let clen = u16::from_le_bytes(data[p + 32..p + 34].try_into().unwrap()) as usize;
        let local_offset = u32::from_le_bytes(data[p + 42..p + 46].try_into().unwrap());
        if p + 46 + nlen > data.len() {
            return Err("bad zip entry name".into());
        }
        out.push(ZipEntry {
            name: String::from_utf8_lossy(&data[p + 46..p + 46 + nlen]).to_string(),
            method,
            comp_size,
            local_offset,
        });
        p += 46 + nlen + elen + clen;
    }
    Ok(out)
}

fn extract_zip_entry(data: &[u8], e: &ZipEntry) -> Result<Vec<u8>, String> {
    let off = e.local_offset as usize;
    if off + 30 > data.len() || data[off..off + 4] != [0x50, 0x4b, 0x03, 0x04] {
        return Err("bad zip local header".into());
    }
    let nlen = u16::from_le_bytes(data[off + 26..off + 28].try_into().unwrap()) as usize;
    let elen = u16::from_le_bytes(data[off + 28..off + 30].try_into().unwrap()) as usize;
    let start = off + 30 + nlen + elen;
    let end = start + e.comp_size as usize;
    if end > data.len() {
        return Err("zip entry truncated".into());
    }
    match e.method {
        0 => Ok(data[start..end].to_vec()),
        8 => {
            use std::io::Read;
            let mut out = Vec::new();
            flate2::read::DeflateDecoder::new(&data[start..end])
                .read_to_end(&mut out)
                .map_err(|err| err.to_string())?;
            Ok(out)
        }
        m => Err(format!("unsupported zip compression method {m}")),
    }
}

/// Join a pack-relative path onto a base dir, rejecting absolute
/// paths and parent traversals (pack contents are untrusted).
fn safe_join_rel(rel: &str) -> Option<std::path::PathBuf> {
    use std::path::Component;
    let p = std::path::Path::new(rel);
    if p.is_absolute() {
        return None;
    }
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

async fn install_modpack_from_zip(
    app: &AppHandle,
    inst_dir: &std::path::Path,
    mc_version: &str,
    zip_path: &std::path::Path,
    info: &ModVersionInfo,
) -> Result<serde_json::Value, String> {
    let data = tokio::fs::read(zip_path)
        .await
        .map_err(|e| e.to_string())?;
    let entries = read_zip_entries(&data)?;
    let index_entry = entries
        .iter()
        .find(|e| e.name == "modrinth.index.json")
        .ok_or("modpack index (modrinth.index.json) missing")?;
    let index: serde_json::Value =
        serde_json::from_slice(&extract_zip_entry(&data, index_entry)?)
            .map_err(|e| format!("bad modpack index: {e}"))?;
    let pack_name = index["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(&info.name)
        .to_string();
    let pack_version = index["versionId"].as_str().unwrap_or_default().to_string();

    let mut installed_files = 0usize;
    let mut override_files = 0usize;
    let mut failed: Vec<String> = Vec::new();

    if let Some(files) = index["files"].as_array() {
        for f in files {
            if f["env"]["client"].as_str() == Some("unsupported") {
                continue;
            }
            let rel = f["path"].as_str().unwrap_or_default();
            let Some(dest_rel) = safe_join_rel(rel) else {
                failed.push(format!("{rel}: unsafe path"));
                continue;
            };
            let dest = inst_dir.join(&dest_rel);
            if let Some(parent) = dest.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            let sha = f["hashes"]["sha1"].as_str();
            let mut ok = false;
            if let Some(dls) = f["downloads"].as_array() {
                for dl in dls {
                    if let Some(u) = dl.as_str() {
                        if http::download_file(u, &dest, sha, None, &|_d, _t| {})
                            .await
                            .is_ok()
                        {
                            ok = true;
                            break;
                        }
                    }
                }
            }
            if ok {
                installed_files += 1;
            } else {
                failed.push(rel.to_string());
            }
        }
    }

    for e in &entries {
        let rest = e
            .name
            .strip_prefix("overrides/")
            .or_else(|| e.name.strip_prefix("client-overrides/"));
        let Some(rel) = rest else { continue };
        if rel.is_empty() {
            continue;
        }
        let Some(dest_rel) = safe_join_rel(rel) else {
            failed.push(format!("{}: unsafe path", e.name));
            continue;
        };
        match extract_zip_entry(&data, e) {
            Ok(bytes) => {
                let dest = inst_dir.join(&dest_rel);
                if let Some(parent) = dest.parent() {
                    let _ = tokio::fs::create_dir_all(parent).await;
                }
                match tokio::fs::write(&dest, &bytes).await {
                    Ok(()) => override_files += 1,
                    Err(err) => failed.push(format!("{}: {err}", e.name)),
                }
            }
            Err(err) => failed.push(format!("{}: {err}", e.name)),
        }
    }

    let marker = serde_json::json!({
        "project": info.project_id,
        "name": pack_name,
        "versionId": pack_version,
        "minecraft": mc_version,
    });
    let _ = tokio::fs::write(
        inst_dir.join(".crest-modpack.json"),
        serde_json::to_string_pretty(&marker).unwrap_or_default(),
    )
    .await;
    events::log(
        app,
        ConsoleLineKind::Ok,
        &format!("[Mods] Installed modpack {pack_name} for {mc_version} ({installed_files} files, {override_files} overrides)"),
    );
    Ok(serde_json::json!({
        "installed": pack_name,
        "for": mc_version,
        "files": installed_files,
        "overrides": override_files,
        "failed": failed,
    }))
}

/// Install a .mrpack modpack into the matching game-version
/// instance: manifest files are downloaded (SHA-1 verified) and
/// overrides/ + client-overrides/ contents extracted on top.
#[tauri::command]
pub async fn install_modpack(
    app: AppHandle,
    project: String,
    version: Option<String>,
) -> Result<serde_json::Value, String> {
    let info = pick_project_version(&project, version.as_deref(), &[]).await?;
    let mc_version = version
        .filter(|v| !v.trim().is_empty())
        .or_else(|| info.game_versions.first().cloned())
        .ok_or("Modpack does not declare a Minecraft version")?;
    let inst_dir = paths::instance_dir(&app, &mc_version);
    tokio::fs::create_dir_all(&inst_dir)
        .await
        .map_err(|e| e.to_string())?;
    let zip_path = inst_dir.join(".crest-modpack-download.zip");
    http::download_file(&info.url, &zip_path, info.sha1.as_deref(), None, &|_d, _t| {})
        .await?;
    let result = install_modpack_from_zip(&app, &inst_dir, &mc_version, &zip_path, &info).await;
    let _ = tokio::fs::remove_file(&zip_path).await;
    result
}

/// Remove a mod jar from a version's mods dir.
#[tauri::command]
pub async fn uninstall_mod(app: AppHandle, version: String, file: String) -> Result<bool, String> {
    // Basename + .jar only: never let a file argument escape mods/.
    let file = safe_file_name(&file)?;
    let p = paths::mods_dir(&app, &version).join(&file);
    if p.exists() {
        tokio::fs::remove_file(p).await.map_err(|e| e.to_string())?;
        events::log(&app, ConsoleLineKind::Warn, &format!("[Mods] Removed {file} from {version}"));
        Ok(true)
    } else {
        Ok(false)
    }
}
