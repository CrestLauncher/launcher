//! Mod compatibility preflight, updates, performance/essentials presets, and NullEngine.

use super::install::*;
use super::search::facet_slug;
use super::types::*;
use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::paths;
use tauri::AppHandle;

/// Compatibility classification (pure; unit-tested). Unknown files
/// are never conflicts. Hard = will not load / declared
/// incompatible; warning = cannot be verified.
pub(super) fn classify_issues(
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
pub(super) fn select_updates(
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

pub(super) async fn compute_updates(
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

/// Performance-preset bundle per loader (Modrinth slugs). Items
/// without a build for the exact game version are skipped by the
/// resolver/planner — the preset fills itself in as authors ship.
///
/// Slug note: the real Entity Culling is `entityculling` (fabric/
/// forge/neoforge); `entity-culling` is an unrelated Forge-only
/// project, which is why the old Fabric/NeoForge presets silently
/// installed nothing for it. `indium` is deliberately absent —
/// Sodium 0.6+ ships FRAPI support itself and Indium conflicts with it.
pub(super) const PERFORMANCE_PRESETS: &[(&str, &[&str])] = &[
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
pub(super) const ESSENTIALS_PRESETS: &[(&str, &[&str])] = &[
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
pub(super) const NULLENGINE_LATEST_URL: &str =
    "https://api.github.com/repos/CrestLauncher/nullengine/releases/latest";
pub(super) const NULLENGINE_RELEASES_URL: &str =
    "https://api.github.com/repos/CrestLauncher/nullengine/releases?per_page=20";

pub(super) fn is_nullengine_jar(lower_name: &str) -> bool {
    lower_name.starts_with("nullengine")
        && lower_name.ends_with(".jar")
        && !lower_name.contains("-sources")
}

/// True when `name` is a `nullengine*.jar` targeting the exact
/// Minecraft `version` (e.g. `nullengine-1.21.7.jar` matches `1.21.7`
/// but not `1.21` or `1.21.70`; `nullengine-1.21.10.jar` does not
/// match `1.21.1`).
pub(super) fn nullengine_asset_matches_version(name: &str, version: &str) -> bool {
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
pub(super) fn pick_nullengine_asset(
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
pub(super) fn pick_nullengine_asset_from_releases(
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
pub(super) async fn ensure_nullengine_for_version(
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
pub(super) async fn ensure_preset_list(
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

pub(super) async fn ensure_preset_for(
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
                                let _ = std::fs::remove_file(&old);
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

#[cfg(test)]
mod preflight_tests {
    use super::*;
    use crate::mods::search::*;
    use crate::mods::modpacks::*;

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
