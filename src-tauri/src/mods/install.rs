//! Installing, uninstalling, and resolving dependencies for Modrinth mods and files.

use super::types::*;
use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::paths;
use tauri::AppHandle;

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

pub(super) fn parse_dependencies(v: &serde_json::Value) -> Vec<DepInfo> {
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

pub(super) fn parse_mod_version(v: &serde_json::Value) -> Option<ModVersionInfo> {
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

pub(super) fn version_compatible(info: &ModVersionInfo, game_version: &str, loader: &str) -> bool {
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

pub(super) fn pick_compatible(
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
pub(super) fn plan_dependencies(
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

pub(super) async fn fetch_project_versions(project_id: &str) -> Result<Vec<ModVersionInfo>, String> {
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

pub(super) async fn project_title(project_id: &str) -> String {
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
pub(super) async fn resolve_dependencies(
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


pub(super) async fn identify_installed(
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
pub(super) async fn fetch_pinned_infos(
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

pub(super) async fn compute_missing(installed: &[InstalledModInfo]) -> Vec<MissingRaw> {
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

pub(super) fn missing_dependencies(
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

pub(super) fn installed_project_set(installed: &[InstalledModInfo]) -> std::collections::HashSet<String> {
    installed
        .iter()
        .filter_map(|m| m.project_id.clone())
        .collect()
}

/// Compatibility classification (pure; unit-tested). Unknown files
/// are never conflicts. Hard = will not load / declared
/// incompatible; warning = cannot be verified.

pub(super) async fn download_file_to(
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

pub(super) async fn download_mod_file(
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
pub(super) fn available_loaders(arr: &[serde_json::Value], game_version: Option<&str>) -> Vec<String> {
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
pub(super) async fn pick_project_version(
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
pub(super) fn group_missing(raw: &[MissingRaw]) -> Vec<MissingRaw> {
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
pub(super) async fn install_missing_for(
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
