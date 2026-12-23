//! Modrinth search, facet/tag parsing, and formatting helpers.

use super::types::*;
use crate::http;
use crate::paths;
use tauri::AppHandle;

/// Loader slugs Modrinth reports in a project's `categories` (from
/// GET /tag/loader, filtered to loaders supporting mods). Used to split
/// result categories into display tags vs. loaders.
pub(super) const LOADER_SLUGS: &[&str] = &[
    "babric", "bta-babric", "bukkit", "bungeecord", "canvas", "datapack", "fabric", "folia",
    "forge", "geyser", "iris", "java-agent", "legacy-fabric", "liteloader", "minecraft",
    "modloader", "neoforge", "nilloader", "optifine", "ornithe", "paper", "purpur", "quilt",
    "rift", "spigot", "sponge", "vanilla", "velocity", "waterfall",
];

/// Mod category slugs (GET /tag/category, project_type=mod,
/// header=categories) used only as the offline fallback when the live
/// fetch fails.
pub(super) const FALLBACK_CATEGORY_SLUGS: &[&str] = &[
    "adventure", "cursed", "decoration", "economy", "equipment", "food", "game-mechanics",
    "library", "magic", "management", "minigame", "mobs", "optimization", "social", "storage",
    "technology", "transportation", "utility", "worldgen",
];

/// Normalize a facet value to the lowercase slug Modrinth stores
/// (`categories:Fabric` matches nothing; `categories:fabric` does).
pub(super) fn facet_slug(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Display label for a slug: "game-mechanics" → "Game Mechanics",
/// with a few hand-tuned spellings.
pub(super) fn tag_label(slug: &str) -> String {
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

pub(super) fn tag_option(slug: &str) -> serde_json::Value {
    serde_json::json!({ "value": slug, "label": tag_label(slug) })
}

/// Environment filter → Modrinth side facets. "Client" means usable on
/// the client (required or optional), likewise "Server". Unknown values
/// fall back to the old either-side form (lowercased).
pub(super) fn environment_facets(e: &str) -> Vec<String> {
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
pub(super) fn hit_project_id(h: &serde_json::Value) -> String {
    h["project_id"]
        .as_str()
        .or_else(|| h["id"].as_str())
        .unwrap_or_default()
        .to_string()
}

pub(super) fn hit_is_excluded(categories: &[String], excludes: &[String]) -> bool {
    categories.iter().any(|c| {
        let cs = facet_slug(c);
        excludes.iter().any(|e| facet_slug(e) == cs)
    })
}

/// Parse GET /tag/game_version → release versions, newest first
/// (the API already returns them in date order).
pub(super) fn parse_game_versions(v: &serde_json::Value) -> Vec<String> {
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
pub(super) fn parse_categories_for(v: &serde_json::Value, project_type: &str, header: &str) -> Vec<serde_json::Value> {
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
pub(super) fn parse_categories(v: &serde_json::Value) -> Vec<serde_json::Value> {
    parse_categories_for(v, "mod", "categories")
}

/// Parse GET /tag/loader → loaders supporting one project type
/// (mod/modpack/resourcepack/shader/datapack), as {value,label}.
pub(super) fn parse_loaders_for(v: &serde_json::Value, project_type: &str) -> Vec<serde_json::Value> {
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
pub(super) fn parse_loaders(v: &serde_json::Value) -> Vec<serde_json::Value> {
    parse_loaders_for(v, "mod")
}

/// Display label for a /tag/category header group.
pub(super) fn facet_group_label(header: &str) -> String {
    match header {
        "categories" => "Categories".into(),
        "features" => "Features".into(),
        "resolutions" => "Resolutions".into(),
        "performance impact" => "Performance Impact".into(),
        other => tag_label(other),
    }
}

/// One sidebar tag group {id,label,options} for a project type/header.
pub(super) fn tag_group(v: &serde_json::Value, project_type: &str, header: &str) -> serde_json::Value {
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
pub(super) fn build_tag_groups(v: &serde_json::Value, mod_categories: &[serde_json::Value]) -> serde_json::Value {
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
pub(super) fn build_loaders_by_type(v: &serde_json::Value, mod_loaders: &[serde_json::Value]) -> serde_json::Value {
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

pub(super) fn human(n: u64) -> String {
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
pub(super) fn rel(iso: &str) -> String {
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

pub(super) fn facets_cache() -> &'static tokio::sync::Mutex<Option<(std::time::Instant, serde_json::Value)>> {
    FACETS_CACHE.get_or_init(|| tokio::sync::Mutex::new(None))
}

pub(super) async fn fallback_game_versions() -> Vec<String> {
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
