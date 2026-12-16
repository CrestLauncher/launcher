//! Minecraft versions: fetching the Mojang Piston manifest, parsing it into
//! the loader/major/sub structure the UI picker expects, and installing a
//! version (client jar + libraries + asset index + assets) with progress.

use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::paths;
use crate::state::{self, Manifest};
use serde::Serialize;
use serde_json::Value;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tauri::AppHandle;

pub const PISTON_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

/// Error string returned when an install is cancelled from the UI
/// (compared by exact value in launch.rs to reset state quietly).
pub const INSTALL_CANCELLED: &str = "cancelled";
static INSTALL_CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);
/// Reference-counted: whole-launch operations (launch_game) nest
/// install_version inside them, and cancellation must stay armed
/// through the loader stage that follows the version install.
static INSTALL_ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// Begin a cancellable operation (outermost begin clears any stale
/// cancel request from a previous operation).
pub(crate) fn begin_cancellable_op() {
    if INSTALL_ACTIVE.fetch_add(1, Ordering::SeqCst) == 0 {
        INSTALL_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    }
}

pub(crate) fn end_cancellable_op() {
    let mut v = INSTALL_ACTIVE.load(Ordering::SeqCst);
    while v > 0 {
        match INSTALL_ACTIVE.compare_exchange_weak(v, v - 1, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => break,
            Err(cur) => v = cur,
        }
    }
}

pub(crate) fn check_install_cancel() -> Result<(), String> {
    if INSTALL_CANCEL_REQUESTED.load(Ordering::SeqCst) {
        Err(INSTALL_CANCELLED.to_string())
    } else {
        Ok(())
    }
}

/// Race a download against the cancel flag so cancelling interrupts
/// even a single large in-flight file instead of waiting for it.
pub(crate) async fn await_install_cancellable<F: Future>(fut: F) -> Result<F::Output, String> {
    tokio::select! {
        out = fut => Ok(out),
        _ = async {
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                if INSTALL_CANCEL_REQUESTED.load(Ordering::SeqCst) {
                    break;
                }
            }
        } => Err(INSTALL_CANCELLED.to_string()),
    }
}

/// Cancel the in-progress version download (UI button). Returns
/// false when no install is running. The install loop observes the
/// flag (via check/race helpers) and aborts with INSTALL_CANCELLED;
/// partially downloaded files are kept in the shared cache, and the
/// client jar is re-verified by SHA-1 on the next attempt.
#[tauri::command]
pub fn cancel_install(app: AppHandle) -> bool {
    if INSTALL_ACTIVE.load(Ordering::SeqCst) == 0 {
        return false;
    }
    INSTALL_CANCEL_REQUESTED.store(true, Ordering::SeqCst);
    events::log(&app, ConsoleLineKind::Warn, "[Crest Launcher] Cancelling download...");
    true
}

/// A "loader" as the picker understands it.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Loader {
    pub id: String,   // "crest" | "vanilla"
    pub name: String, // "Crest" | "Vanilla"
    pub majors: Vec<Major>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Major {
    pub id: String,   // "1.21", "26.1", "1.8"
    pub subs: Vec<Sub>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Sub {
    pub v: String,    // "1.21.5"
    pub kind: String, // release | snapshot | old_beta | old_alpha
    pub release_time: String,
}

/// Leading ASCII digits of `s` ("21-pre1" -> Some("21"), "RV-Pre1" -> None).
fn leading_digits(s: &str) -> Option<&str> {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    if end == 0 { None } else { Some(&s[..end]) }
}

/// Mojang OS name for rule matching ("osx", not "macos").
pub(crate) fn current_os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "osx",
        "windows" => "windows",
        _ => "linux",
    }
}

fn os_rule_matches(rule: &Value) -> bool {
    let Some(os) = rule.get("os") else {
        return true;
    };
    if let Some(name) = os["name"].as_str() {
        if name != current_os_name() {
            return false;
        }
    }
    if let Some(arch) = os["arch"].as_str() {
        let current = match std::env::consts::ARCH {
            "aarch64" => "arm64",
            other => other,
        };
        if arch != current && arch != std::env::consts::ARCH {
            return false;
        }
    }
    true
}

/// Evaluate a Mojang `rules` array: start disallowed, apply matching rules
/// in order (last match wins). No rules array means allowed. Feature rules
/// (e.g. demo-only args) never match a normal launch.
pub(crate) fn rules_allow(rules: Option<&Value>) -> bool {
    let Some(arr) = rules.and_then(|r| r.as_array()) else {
        return true;
    };
    let mut allow = false;
    for rule in arr {
        if rule.get("features").is_some() {
            continue;
        }
        if os_rule_matches(rule) {
            allow = rule["action"].as_str() == Some("allow");
        }
    }
    allow
}

/// Score a natives classifier key ("natives-linux", "natives-macos-arm64",
/// "natives-windows-x86", ...) against this OS/arch. `None` = not for us;
/// higher = better match (arch-specific beats generic for the same library).
fn natives_match_score(key: &str) -> Option<i32> {
    let k = key.to_lowercase();
    if !k.contains("natives") {
        return None;
    }
    let os_tokens: &[&str] = match std::env::consts::OS {
        "windows" => &["windows"],
        "macos" => &["macos", "osx"],
        _ => &["linux"],
    };
    if !os_tokens.iter().any(|t| k.contains(t)) {
        return None;
    }
    let arch = std::env::consts::ARCH;
    let is_arm = k.contains("arm64") || k.contains("aarch64") || k.contains("aarch_64");
    if is_arm && arch != "aarch64" && arch != "arm" {
        return None;
    }
    if k.contains("x86_64") && arch != "x86_64" {
        return None;
    }
    // "-x86" but not "x86_64" is the 32-bit Windows variant.
    let is_x86_32 = k.contains("-x86") && !k.contains("x86_64");
    if is_x86_32 && arch != "x86" {
        return None;
    }
    let mut score = 1;
    if is_arm && (arch == "aarch64" || arch == "arm") {
        score += 2;
    }
    if k.contains("x86_64") && arch == "x86_64" {
        score += 2;
    }
    if is_x86_32 && arch == "x86" {
        score += 2;
    }
    Some(score)
}

struct NativesCandidate {
    score: i32,
    url: String,
    sha1: Option<String>,
    size: Option<u64>,
    path: String,
}

fn consider_natives_candidate(
    map: &mut std::collections::BTreeMap<String, NativesCandidate>,
    group: String,
    score: i32,
    download: &Value,
) {
    let Some(path) = download["path"].as_str() else {
        return;
    };
    if let Some(existing) = map.get(&group) {
        if existing.score >= score {
            return;
        }
    }
    map.insert(
        group,
        NativesCandidate {
            score,
            url: download["url"].as_str().unwrap_or_default().to_string(),
            sha1: download["sha1"].as_str().map(str::to_string),
            size: download["size"].as_u64(),
            path: path.to_string(),
        },
    );
}

/// Group manifest versions into families (the major cards in the picker).
/// 1.x.y -> "1.x" (1.21.5 -> "1.21", 1.8.9 -> "1.8"); 26.x -> "26"
/// (26.1, 26.1.2, 26.4 all live under the single "26" card).
/// Pre-releases/RCs/snapshots collapse into the family they belong to
/// ("1.21.5-pre3" -> "1.21", "1.21-rc1" -> "1.21", "26.4-snapshot-1" ->
/// "26") instead of each becoming a one-version card of their own, which
/// used to produce hundreds of cards. Old betas/alphas get one card each.
fn family_of(version_id: &str, kind: &str) -> String {
    match kind {
        "old_beta" => return "Beta".to_string(),
        "old_alpha" => return "Alpha".to_string(),
        _ => {}
    }
    let parts: Vec<&str> = version_id.split('.').collect();
    match parts.as_slice() {
        [a, b, ..] if *a == "1" => match leading_digits(b) {
            Some(d) => format!("1.{d}"),
            None => version_id.to_string(),
        },
        // Modern year-based ids ("26.1", "26.1.2"): family is the year "26",
        // so 26.1/26.2/… become sub-versions instead of separate major cards.
        [a, ..] if a.parse::<u32>().is_ok() => (*a).to_string(),
        // "25w14a" snapshots: family "25w" (year+week prefix)
        [one] if one.len() >= 4
            && one.is_ascii()
            && one[..2].parse::<u32>().is_ok()
            && &one[2..3] == "w" => format!("{}w", &one[..2]),
        _ => version_id.to_string(),
    }
}

/// Sort key so "26.1" > "1.21.4" > "1.8.9" > "1.8".
pub fn version_sort_key(v: &str) -> Vec<i64> {
    v.split(['.', '-', ' ', '+'])
        .map(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<i64>().unwrap_or(0)
        })
        .collect()
}

/// Build the loaders list from the manifest. Drives the version picker UI.
/// Releases only — the picker no longer lists snapshots/pre-releases.
pub fn loaders_from_manifest(manifest: &Manifest) -> Vec<Loader> {
    let mut by_family: std::collections::BTreeMap<String, Vec<Sub>> =
        std::collections::BTreeMap::new();
    for v in &manifest.versions {
        if v.kind != "release" {
            continue;
        }
        let entry = by_family.entry(family_of(&v.id, &v.kind)).or_default();
        // Keep at most 40 subs per family, newest first (manifest is newest-first).
        if entry.len() < 40 {
            entry.push(Sub {
                v: v.id.clone(),
                kind: v.kind.clone(),
                release_time: v.release_time.clone(),
            });
        }
    }

    let mut majors: Vec<Major> = by_family
        .into_iter()
        .filter(|(_, subs)| !subs.is_empty())
        .map(|(id, subs)| Major { id, subs })
        .collect();

    // Newest first: "26.1" > "1.21" > ... > "1.8".
    majors.sort_by(|a, b| version_sort_key(&b.id).cmp(&version_sort_key(&a.id)));

    let crest_majors = {
        let filtered = crest_supported_majors(&majors);
        if filtered.is_empty() { majors.clone() } else { filtered }
    };
    vec![
        Loader { id: "crest".into(), name: "Crest".into(), majors: crest_majors },
        Loader { id: "vanilla".into(), name: "Vanilla".into(), majors },
    ]
}

/// The curated Crest-profile picker list: only the version lines
/// Crest supports — 26.x, 1.21.x, 1.20.x, 1.19.x, 1.18.x, 1.17.x,
/// 1.16.x, 1.12.x, 1.8.x and 1.7.x (all patches in each line).
/// Everything else stays under the Vanilla profile.
fn crest_supported_majors(majors: &[Major]) -> Vec<Major> {
    majors
        .iter()
        .filter_map(|m| {
            let subs: Vec<Sub> = match m.id.as_str() {
                // 26.4 excluded for now: the performance-mod
                // ecosystem (AppleSkin, Entity Culling, …) has no
                // 26.4 builds yet, so Crest doesn't claim it.
                // 26.1–26.3 stay, and Vanilla keeps 26.4 regardless.
                "26" => m
                    .subs
                    .iter()
                    .filter(|s| s.v != "26.4")
                    .cloned()
                    .collect(),
                "1.21" | "1.20" | "1.19" | "1.18" | "1.17" | "1.16" | "1.12" | "1.8"
                | "1.7" => m.subs.clone(),
                _ => return None,
            };
            if subs.is_empty() {
                None
            } else {
                Some(Major {
                    id: m.id.clone(),
                    subs,
                })
            }
        })
        .collect()
}

/// Fetch the manifest if the cache is older than 6 hours. Offline: serve the
/// stale cache instead of failing (an unreachable network used to make
/// list_versions error out, which left the picker's loader dropdown empty).
pub async fn refresh_manifest(app: &AppHandle) -> Result<Manifest, String> {
    let state = state::State::global();
    // Serialize refreshes: startup spawns one in the background while the UI
    // or an install may request another. Without this both fetch and race
    // to save the same cache file, and one fails with ENOENT.
    let _refresh_guard = state.manifest_refresh.lock().await;
    if let Some(m) = state.manifest.read().await.clone() {
        let cache_file = paths::cache_dir(app).join("version-manifest.json");
        let age_ok = cache_file
            .metadata()
            .and_then(|md| md.modified())
            .map(|t| t.elapsed().map(|e| e.as_secs() < 6 * 3600).unwrap_or(true))
            .unwrap_or(false);
        if !m.versions.is_empty() && age_ok {
            return Ok(m);
        }
    }

    let fetch = async { http::get_json(PISTON_MANIFEST).await };   
    match fetch.await {
        Ok(v) => {
            let m: Manifest = serde_json::from_value(v).map_err(|e| e.to_string())?;
            state::save_manifest(app, &m).await?;
            *state.manifest.write().await = Some(m.clone());
            Ok(m)
        }
        Err(e) => {
            // Network failed: fall back to whatever we already have (state or
            // the on-disk cache), no matter its age.
            if let Some(m) = state.manifest.read().await.clone() {
                if !m.versions.is_empty() {
                    events::log(
                        app,
                        ConsoleLineKind::Warn,
                        &format!("[Crest Launcher] Version manifest offline, using cached copy ({e})"),
                    );
                    return Ok(m);
                }
            }
            Err(format!(
                "Could not fetch the version manifest and no cache exists ({e}). Check your connection and retry."
            ))
        }
    }
}

/// The command the picker calls: list loaders with majors/subs (releases only).
#[tauri::command]
pub async fn list_versions(app: AppHandle) -> Result<Vec<Loader>, String> {
    let m = refresh_manifest(&app).await?;
    Ok(loaders_from_manifest(&m))
}

/// A version with local install state.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct InstalledVersion {
    pub id: String,
    pub kind: String,
    pub installed: bool,
    pub installed_at: Option<String>,
    pub size_mb: Option<f64>,
}

/// Which versions already have a full instance directory.
#[tauri::command]
pub async fn installed_versions(app: AppHandle) -> Result<Vec<InstalledVersion>, String> {
    let manifest = refresh_manifest(&app).await?;
    let versions_dir = paths::crest_root(&app).join("versions");
    let mut out = Vec::new();
    for v in &manifest.versions {
        let dir = versions_dir.join(paths::safe_version(&v.id));
        let jar = dir.join(format!("{}.jar", paths::safe_version(&v.id)));
        let installed = jar.exists() && dir.join(".installed").exists();
        let mut installed_at = None;
        let mut size_mb = None;
        if installed {
            installed_at = std::fs::metadata(dir.join(".installed"))
                .and_then(|md| md.modified())
                .map(|t| {
                    chrono::DateTime::<chrono::Local>::from(t)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .ok();
            size_mb = dir_size_mb(&dir);
        }
        out.push(InstalledVersion {
            id: v.id.clone(),
            kind: v.kind.clone(),
            installed,
            installed_at,
            size_mb,
        });
        if out.len() >= 200 {
            break;
        }
    }
    Ok(out)
}

fn dir_size_mb(dir: &std::path::Path) -> Option<f64> {
    let mut bytes = 0u64;
    fn walk(p: &std::path::Path, acc: &mut u64) {
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, acc);
                } else if let Ok(md) = e.metadata() {
                    *acc += md.len();
                }
            }
        }
    }
    walk(dir, &mut bytes);
    Some(((bytes as f64 / 1048576.0) * 10.0).round() / 10.0)
}

/// Download each library's natives jar for this OS/arch and extract it
/// into the instance `natives/` folder (what `-Djava.library.path` points
/// at). Handles both Mojang formats: pre-1.21.5 `downloads.classifiers`
/// entries, and 1.21.5+ separate library entries whose artifact *is* the
/// natives jar (name classifier like `natives-linux`). Per library
/// (group:artifact:version) only the best OS/arch match is extracted.
/// Skips extraction when native libs are already present. Returns the
/// number of files extracted.
pub(crate) async fn ensure_natives(
    app: &AppHandle,
    version_id: &str,
    detail: &Value,
) -> Result<usize, String> {
    let natives_dir = paths::instance_dir(app, version_id).join("natives");
    tokio::fs::create_dir_all(&natives_dir).await.map_err(|e| e.to_string())?;
    if natives_dir_has_libs(&natives_dir) {
        return Ok(0);
    }
    let mut by_group: std::collections::BTreeMap<String, NativesCandidate> =
        std::collections::BTreeMap::new();
    if let Some(libs) = detail["libraries"].as_array() {
        for lib in libs {
            if !rules_allow(lib.get("rules")) {
                continue;
            }
            let base = lib["name"]
                .as_str()
                .map(|n| n.split(':').take(3).collect::<Vec<&str>>().join(":"))
                .filter(|s| !s.is_empty());
            // Old format: downloads.classifiers map.
            if let Some(classifiers) = lib["downloads"]["classifiers"].as_object() {
                for (key, value) in classifiers {
                    if let Some(score) = natives_match_score(key) {
                        consider_natives_candidate(
                            &mut by_group,
                            base.clone()
                                .unwrap_or_else(|| value["path"].as_str().unwrap_or("").to_string()),
                            score,
                            value,
                        );
                    }
                }
            }
            // New format (1.21.5+): the artifact itself is the natives jar.
            let artifact = &lib["downloads"]["artifact"];
            if let Some(path) = artifact["path"].as_str() {
                let classifier = lib["name"]
                    .as_str()
                    .and_then(|n| n.split(':').nth(3))
                    .filter(|c| c.starts_with("natives"))
                    .map(str::to_string)
                    .or_else(|| {
                        path.split("-natives-")
                            .nth(1)
                            .map(|s| format!("natives-{}", s.trim_end_matches(".jar")))
                    });
                if let Some(key) = classifier {
                    if let Some(score) = natives_match_score(&key) {
                        consider_natives_candidate(
                            &mut by_group,
                            base.clone().unwrap_or_else(|| path.to_string()),
                            score,
                            artifact,
                        );
                    }
                }
            }
        }
    }
    let mut extracted = 0usize;
    for cand in by_group.into_values() {
        let dest = paths::library_path(app, &cand.path);
        http::download_file(&cand.url, &dest, cand.sha1.as_deref(), cand.size, &|_d, _t| {})
            .await?;
        extracted += extract_jar(&dest, &natives_dir).unwrap_or(0);
    }
    Ok(extracted)
}

fn natives_dir_has_libs(dir: &std::path::Path) -> bool {
    // One level of subdirectories is enough (LWJGL extracts flat).
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                if matches!(ext, "so" | "dll" | "dylib") {
                    return true;
                }
            }
        }
    }
    false
}

fn u16le(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32le(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Minimal ZIP reader for natives jars: walks the central directory and
/// writes stored/deflated entries under `dest` (path-traversal safe).
/// Bad entries are skipped; returns the number of files written.
pub(crate) fn extract_jar(jar: &std::path::Path, dest: &std::path::Path) -> Result<usize, String> {
    use std::io::Read;
    let data = std::fs::read(jar).map_err(|e| e.to_string())?;
    // Find End Of Central Directory record (scan the last 64 KiB).
    let scan_from = data.len().saturating_sub(65_557);
    let mut eocd = None;
    for i in (scan_from..data.len().saturating_sub(21)).rev() {
        if u32le(&data, i) == Some(0x0605_4b50) {
            eocd = Some(i);
            break;
        }
    }
    let Some(eocd) = eocd else {
        return Err("no ZIP end record".into());
    };
    let total = u16le(&data, eocd + 10).unwrap_or(0) as usize;
    let mut pos = u32le(&data, eocd + 16).unwrap_or(0) as usize;
    let mut written = 0usize;
    for _ in 0..total {
        if u32le(&data, pos) != Some(0x0201_4b50) {
            break;
        }
        let method = u16le(&data, pos + 10).unwrap_or(0);
        let comp_size = u32le(&data, pos + 20).unwrap_or(0) as usize;
        let uncomp_size = u32le(&data, pos + 24).unwrap_or(0) as usize;
        let name_len = u16le(&data, pos + 28).unwrap_or(0) as usize;
        let extra_len = u16le(&data, pos + 30).unwrap_or(0) as usize;
        let comment_len = u16le(&data, pos + 32).unwrap_or(0) as usize;
        let local_off = u32le(&data, pos + 42).unwrap_or(0) as usize;
        let name = data
            .get(pos + 46..pos + 46 + name_len)
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .unwrap_or_default();

        if !name.ends_with('/') && u32le(&data, local_off) == Some(0x0403_4b50) {
            let lname = u16le(&data, local_off + 26).unwrap_or(0) as usize;
            let lextra = u16le(&data, local_off + 28).unwrap_or(0) as usize;
            let start = local_off + 30 + lname + lextra;
            if let Some(raw) = data.get(start..start + comp_size) {
                let content = match method {
                    0 => Some(raw.to_vec()),
                    8 => {
                        let mut v = Vec::new();
                        flate2::read::DeflateDecoder::new(raw)
                            .read_to_end(&mut v)
                            .ok()
                            .map(|_| v)
                    }
                    _ => None,
                };
                if let Some(content) = content {
                    if uncomp_size == 0 || content.len() == uncomp_size {
                        // Sanitize: keep Normal components only (drops ../, /, drives).
                        let rel: std::path::PathBuf = std::path::Path::new(&name)
                            .components()
                            .filter_map(|c| match c {
                                std::path::Component::Normal(s) => Some(s.to_os_string()),
                                _ => None,
                            })
                            .collect();
                        if !rel.as_os_str().is_empty() {
                            let out = dest.join(&rel);
                            if let Some(parent) = out.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            if std::fs::write(&out, &content).is_ok() {
                                written += 1;
                            }
                        }
                    }
                }
            }
        }
        pos += 46 + name_len + extra_len + comment_len;
    }
    Ok(written)
}

/// Download a full version (client jar, libraries, assets) into .crest/versions/<id>.
#[tauri::command]
pub async fn install_version(
    app: AppHandle,
    version_id: String,
) -> Result<serde_json::Value, String> {
    begin_cancellable_op();
    let result = install_version_inner(app.clone(), version_id).await;
    end_cancellable_op();
    match result {
        Ok(v) => Ok(v),
        Err(e) if e == INSTALL_CANCELLED => {
            events::log(&app, ConsoleLineKind::Warn, "[Crest Launcher] Download cancelled");
            events::state(&app, "ready");
            Err(e)
        }
        Err(e) => {
            events::state(&app, "error");
            Err(e)
        }
    }
}

async fn install_version_inner(
    app: AppHandle,
    version_id: String,
) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    events::state(&handle, "working");
    events::log(
        &handle,
        ConsoleLineKind::Info,
        &format!("[Crest Launcher] Checking game files for {version_id}..."),
    );

    // 1. manifest
    events::log(&handle, ConsoleLineKind::Info, "[Crest Launcher] Fetching version manifest...");
    events::progress(&handle, 2, "");
    let manifest = refresh_manifest(&handle).await?;
    check_install_cancel()?;
    let mv = manifest
        .versions
        .iter()
        .find(|v| v.id == version_id)
        .ok_or_else(|| format!("Version {version_id} not found in the Mojang manifest"))?;
    events::progress(&handle, 5, "");
    events::log(&handle, ConsoleLineKind::Ok, &format!("[Crest Launcher] Found: {}", mv.id));

    // 2. version detail
    events::log(&handle, ConsoleLineKind::Info, "[Crest Launcher] Fetching version details...");
    events::progress(&handle, 8, "");
    let detail: Value = await_install_cancellable(http::get_json(&mv.url)).await??;
    check_install_cancel()?;

    let inst_dir = paths::instance_dir(&handle, &version_id);
    tokio::fs::create_dir_all(&inst_dir).await.map_err(|e| e.to_string())?;

    // 3. client jar
    let client_url = detail["downloads"]["client"]["url"].as_str().unwrap_or_default().to_string();
    let client_sha = detail["downloads"]["client"]["sha1"].as_str().map(str::to_string);
    let client_size = detail["downloads"]["client"]["size"].as_u64();
    let client_path = inst_dir.join(format!("{}.jar", paths::safe_version(&version_id)));
    events::log(
        &handle,
        ConsoleLineKind::Info,
        &format!(
            "[Crest Launcher] Downloading client JAR ({:.1} MB)...",
            client_size.unwrap_or(0) as f64 / 1048576.0
        ),
    );
    let h = handle.clone();
    await_install_cancellable(http::download_file(&client_url, &client_path, client_sha.as_deref(), client_size, &move |done, total| {
        // 8..22% for the client jar
        let p = 8u64 + done.saturating_mul(14) / total.max(1);
        events::progress(&h, p as u8, "");
    })).await??;
    events::log(&handle, ConsoleLineKind::Ok, "[Crest Launcher] Client verified successfully");

    // 4. libraries (jars + natives)
    events::log(&handle, ConsoleLineKind::Info, "[Crest Launcher] Checking libraries...");
    events::progress(&handle, 25, "");
    let libs = detail["libraries"].as_array().cloned().unwrap_or_default();
    let n_libs = libs.len().max(1) as u64;
    let mut done_libs = 0u64;
    for lib in &libs {
        check_install_cancel()?;
        // Skip libraries Mojang's rules disallow on this OS.
        if !rules_allow(lib.get("rules")) {
            continue;
        }
        // main artifact
        if let Some(path) = lib["downloads"]["artifact"]["path"].as_str() {
            let url = lib["downloads"]["artifact"]["url"].as_str().unwrap_or_default();
            let sha = lib["downloads"]["artifact"]["sha1"].as_str();
            let size = lib["downloads"]["artifact"]["size"].as_u64();
            let dest = paths::library_path(&handle, path);
            await_install_cancellable(http::download_file(url, &dest, sha, size, &|_d, _t| {})).await??;
        }
        done_libs += 1;
        events::progress(&handle, (25 + done_libs * 20 / n_libs) as u8, "");
    }
    events::log(&handle, ConsoleLineKind::Ok, "[Crest Launcher] Libraries ready");

    // 4b. natives (classifier jars extracted into the instance natives/)
    match ensure_natives(&handle, &version_id, &detail).await {
        Ok(n) if n > 0 => events::log(
            &handle,
            ConsoleLineKind::Ok,
            &format!("[Crest Launcher] Natives ready ({n} files extracted)"),
        ),
        Ok(_) => {}
        Err(e) => events::log(
            &handle,
            ConsoleLineKind::Warn,
            &format!("[Crest Launcher] Natives setup failed: {e}"),
        ),
    }
    check_install_cancel()?;

    // 5. asset index + objects (parallel, 16 at a time)
    events::log(&handle, ConsoleLineKind::Info, "[Crest Launcher] Checking assets...");
    events::progress(&handle, 50, "");
    let asset_id = detail["assetIndex"]["id"].as_str().unwrap_or("legacy").to_string();
    let asset_url = detail["assetIndex"]["url"].as_str().unwrap_or_default().to_string();
    let idx_path = paths::asset_index_path(&handle, &asset_id);
    let idx_sha = detail["assetIndex"]["sha1"].as_str().map(str::to_string);
    await_install_cancellable(http::download_file(&asset_url, &idx_path, idx_sha.as_deref(), None, &|_d, _t| {})).await??;
    check_install_cancel()?;
    let idx: Value = tokio::fs::read(&idx_path)
        .await
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))?;
    let objects = idx["objects"].as_object().cloned().unwrap_or_default();
    // Collect into owned pairs first: avoids higher-ranked closure
    // inference issues with borrowed iterator items across async blocks.
    let entries: Vec<(String, String, u64)> = objects
        .iter()
        .filter_map(|(name, obj)| {
            let hash = obj["hash"].as_str()?.to_string();
            let size = obj["size"].as_u64().unwrap_or(0);
            Some((name.clone(), hash, size))
        })
        .filter(|(_, hash, _)| hash.len() >= 2)
        .collect();
    // Progress is based on the assets that are actually missing, and on
    // bytes rather than object count: on a re-install almost everything is
    // already cached, so counting every object pinned the bar at 50% until
    // the download finished (the old 50 -> 100 jump).
    let mut total_bytes: u64 = 0;
    let mut missing: Vec<(String, String, u64)> = Vec::new();
    for (name, hash, size) in entries {
        if !paths::asset_object_path(&handle, &hash).exists() {
            total_bytes = total_bytes.saturating_add(size);
            missing.push((name, hash, size));
        }
    }
    let total_bytes = total_bytes.max(1);
    let done_bytes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    if !missing.is_empty() {
        events::status(&handle, "Downloading assets…");
    }
    let mut tasks = futures::stream::iter(missing)
        .map(|(name, hash, size)| {
            let handle = handle.clone();
            let done_bytes = done_bytes.clone();
            async move {
                let url = format!("https://resources.download.minecraft.net/{}/{}", &hash[..2], hash);
                let dest = paths::asset_object_path(&handle, &hash);
                let asset_done = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
                let cb = {
                    let asset_done = asset_done.clone();
                    let done_bytes = done_bytes.clone();
                    move |d: u64, _t: u64| {
                        let prev = asset_done.swap(d, std::sync::atomic::Ordering::Relaxed);
                        if d > prev {
                            done_bytes.fetch_add(d - prev, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                };
                if let Err(e) = http::download_file(&url, &dest, Some(&hash), Some(size), &cb).await {
                    events::log(&handle, ConsoleLineKind::Warn, &format!("[Crest Launcher] Asset {name} failed: {e}"));
                }
                // Fast-path completions do not call the callback; count the
                // remainder so the bar finishes full.
                let done = asset_done.load(std::sync::atomic::Ordering::Relaxed);
                if size > done {
                    done_bytes.fetch_add(size - done, std::sync::atomic::Ordering::Relaxed);
                }
            }
        })
        .buffer_unordered(8);
    use futures::StreamExt;
    while tasks.next().await.is_some() {
        check_install_cancel()?;
        let done = done_bytes.load(std::sync::atomic::Ordering::Relaxed);
        let p = (50 + done.saturating_mul(40) / total_bytes) as u8;
        events::progress(&handle, p.min(90), "");
    }
    // The install step emits 100 once the marker is written.
    events::progress(&handle, 90, "");
    events::log(&handle, ConsoleLineKind::Ok, "[Crest Launcher] Assets download complete");
    check_install_cancel()?;

    // 6. persist version.json + .installed marker
    tokio::fs::write(
        inst_dir.join("version.json"),
        serde_json::to_vec(&detail).map_err(|e| e.to_string())?,
    )
    .await
    .map_err(|e| e.to_string())?;
    tokio::fs::write(inst_dir.join(".installed"), chrono::Local::now().to_rfc3339())
        .await
        .map_err(|e| e.to_string())?;

    events::progress(&handle, 100, "");
    events::state(&handle, "ready");
    events::log(&handle, ConsoleLineKind::Ok, &format!("[Crest Launcher] {version_id} installed"));
    Ok(serde_json::json!({ "installed": version_id }))
}

/// Delete a version instance directory.
#[tauri::command]
pub async fn delete_instance(app: AppHandle, version_id: String) -> Result<bool, String> {
    let dir = paths::instance_dir(&app, &version_id);
    if dir.exists() {
        tokio::fs::remove_dir_all(dir).await.map_err(|e| e.to_string())?;
        events::log(&app, ConsoleLineKind::Warn, &format!("[Crest Launcher] Deleted instance {version_id}"));
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(family_of("1.21.5", "release"), "1.21");
        assert_eq!(family_of("1.8.9", "release"), "1.8");
        assert_eq!(family_of("1.21", "release"), "1.21");
        assert_eq!(family_of("26", "release"), "26");
        assert_eq!(family_of("26.1", "release"), "26");
        assert_eq!(family_of("26.1.2", "release"), "26");
        assert_eq!(family_of("26.4", "release"), "26");
        assert_eq!(family_of("25w14a", "snapshot"), "25w");
        assert_eq!(family_of("1.16.5", "release"), "1.16");
        // pre-releases / RCs / snapshots fold into their family
        assert_eq!(family_of("1.21.5-pre3", "snapshot"), "1.21");
        assert_eq!(family_of("1.21-rc1", "snapshot"), "1.21");
        assert_eq!(family_of("1.14 Pre-Release 1", "snapshot"), "1.14");
        assert_eq!(family_of("26.4-snapshot-1", "snapshot"), "26");
        // old versions
        assert_eq!(family_of("b1.7.3", "old_beta"), "Beta");
        assert_eq!(family_of("a1.2.6", "old_alpha"), "Alpha");
        // odd ids keep their own card instead of panicking
        assert_eq!(family_of("1.RV-Pre1", "snapshot"), "1.RV-Pre1");
        assert_eq!(family_of("3D Shareware v1.34", "snapshot"), "3D Shareware v1.34");
    }

    #[test]
    fn modern_year_grouping() {
        let release = |id: &str| state::ManifestVersion {
            id: id.into(),
            kind: "release".into(),
            url: String::new(),
            time: String::new(),
            release_time: String::new(),
            compliance_level: 0,
        };
        let manifest = state::Manifest {
            latest: state::ManifestLatest::default(),
            versions: vec![
                release("26.4"),
                release("26.3"),
                release("26.2"),
                release("26.1.2"),
                release("26.1.1"),
                release("26.1"),
                release("1.21.5"),
            ],
        };
        let loaders = loaders_from_manifest(&manifest);
        let majors = &loaders[1].majors; // Vanilla: full unfiltered list
        assert_eq!(majors[0].id, "26");
        let subs: Vec<&str> = majors[0].subs.iter().map(|s| s.v.as_str()).collect();
        assert_eq!(
            subs,
            vec!["26.4", "26.3", "26.2", "26.1.2", "26.1.1", "26.1"]
        );
        assert!(majors.iter().any(|m| m.id == "1.21"));
    }

    #[test]
    fn crest_picker_is_curated_to_supported_tiers() {
        // Local copy of the release() builder above (that one is
        // scoped to its own test fn).
        let release = |id: &str| state::ManifestVersion {
            id: id.into(),
            kind: "release".into(),
            url: String::new(),
            time: String::new(),
            release_time: String::new(),
            compliance_level: 0,
        };
        let manifest = state::Manifest {
            latest: state::ManifestLatest::default(),
            versions: vec![
                release("26.4"),
                release("26.3"),
                release("1.21.11"),
                release("1.21.5"),
                release("1.20.4"),
                release("1.20.1"),
                release("1.19.4"),
                release("1.18.2"),
                release("1.17.1"),
                release("1.16.5"),
                release("1.16.4"),
                release("1.12.2"),
                release("1.8.9"),
                release("1.7.10"),
            ],
        };
        let loaders = loaders_from_manifest(&manifest);
        let crest = &loaders[0];
        let ids: Vec<&str> = crest.majors.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["26", "1.21", "1.20", "1.19", "1.18", "1.17", "1.16", "1.12", "1.8", "1.7"]
        );
        let subs_of = |id: &str| -> Vec<&str> {
            crest
                .majors
                .iter()
                .find(|m| m.id == id)
                .unwrap()
                .subs
                .iter()
                .map(|s| s.v.as_str())
                .collect()
        };
        assert_eq!(subs_of("26"), vec!["26.3"]); // 26.4 excluded (no preset builds yet)
        assert_eq!(subs_of("1.21"), vec!["1.21.11", "1.21.5"]); // all patches
        assert_eq!(subs_of("1.20"), vec!["1.20.4", "1.20.1"]);
        assert_eq!(subs_of("1.19"), vec!["1.19.4"]);
        assert_eq!(subs_of("1.18"), vec!["1.18.2"]);
        assert_eq!(subs_of("1.17"), vec!["1.17.1"]);
        assert_eq!(subs_of("1.16"), vec!["1.16.5", "1.16.4"]);
        assert_eq!(subs_of("1.12"), vec!["1.12.2"]);
        assert_eq!(subs_of("1.8"), vec!["1.8.9"]);
        assert_eq!(subs_of("1.7"), vec!["1.7.10"]);
        // Vanilla profile keeps the full manifest list (incl. 1.20).
        assert!(loaders[1].majors.iter().any(|m| m.id == "1.20"));
        assert!(loaders[1].majors.iter().any(|m| m.id == "1.8"));
    }

    #[test]
    fn ordering() {
        assert!(version_sort_key("26") > version_sort_key("1.21.4"));
        assert!(version_sort_key("26.1") > version_sort_key("1.21.4"));
        assert!(version_sort_key("1.21.4") > version_sort_key("1.8.9"));
        assert!(version_sort_key("1.8.9") > version_sort_key("1.8"));
    }

    #[test]
    fn rules_allow_follows_mojang_semantics() {
        use serde_json::json;
        assert!(rules_allow(None));
        assert!(rules_allow(Some(&json!([{"action": "allow"}]))));
        // Allow-only-on-other-OS must not allow here.
        assert!(!rules_allow(Some(
            &json!([{"action": "allow", "os": {"name": "other-os"}}])
        )));
        // Allow everywhere except current OS.
        let cur = current_os_name();
        assert!(!rules_allow(Some(
            &json!([{"action": "allow"}, {"action": "disallow", "os": {"name": cur}}])
        )));
        // Allow only on current OS.
        assert!(rules_allow(Some(
            &json!([{"action": "allow", "os": {"name": cur}}])
        )));
    }

    #[test]
    fn natives_match_score_filters_os_and_arch() {
        let is_linux = std::env::consts::OS == "linux";
        if is_linux {
            assert!(natives_match_score("natives-linux").is_some());
            assert!(natives_match_score("natives-windows").is_none());
            assert!(natives_match_score("natives-osx").is_none());
            // Wrong-arch variants never match; the generic one always does.
            assert!(natives_match_score("natives-linux-aarch_64").is_none() || std::env::consts::ARCH == "aarch64");
        } else {
            assert!(natives_match_score("natives-linux").is_none());
        }
        assert!(natives_match_score("sources").is_none());
        assert!(natives_match_score("natives-windows-x86").is_none() || std::env::consts::ARCH == "x86");
    }

    #[test]
    fn extract_jar_writes_entries_safely() {
        // Build a minimal stored-entry ZIP in memory.
        fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
            let mut local: Vec<u8> = Vec::new();
            let mut central: Vec<u8> = Vec::new();
            for (name, data) in entries {
                let offset = local.len() as u32;
                // Local file header (30 bytes) + name + data.
                local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
                local.extend_from_slice(&20u16.to_le_bytes()); // version needed
                local.extend_from_slice(&0u16.to_le_bytes()); // flags
                local.extend_from_slice(&0u16.to_le_bytes()); // method = stored
                local.extend_from_slice(&0u16.to_le_bytes()); // time
                local.extend_from_slice(&0u16.to_le_bytes()); // date
                local.extend_from_slice(&0u32.to_le_bytes()); // crc (reader ignores)
                local.extend_from_slice(&(data.len() as u32).to_le_bytes());
                local.extend_from_slice(&(data.len() as u32).to_le_bytes());
                local.extend_from_slice(&(name.len() as u16).to_le_bytes());
                local.extend_from_slice(&0u16.to_le_bytes()); // extra len
                local.extend_from_slice(name.as_bytes());
                local.extend_from_slice(data);
                // Central directory entry (46 bytes) + name.
                central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
                central.extend_from_slice(&20u16.to_le_bytes()); // version made by
                central.extend_from_slice(&20u16.to_le_bytes()); // version needed
                central.extend_from_slice(&0u16.to_le_bytes()); // flags
                central.extend_from_slice(&0u16.to_le_bytes()); // method
                central.extend_from_slice(&0u16.to_le_bytes()); // time
                central.extend_from_slice(&0u16.to_le_bytes()); // date
                central.extend_from_slice(&0u32.to_le_bytes()); // crc
                central.extend_from_slice(&(data.len() as u32).to_le_bytes());
                central.extend_from_slice(&(data.len() as u32).to_le_bytes());
                central.extend_from_slice(&(name.len() as u16).to_le_bytes());
                central.extend_from_slice(&0u16.to_le_bytes()); // extra len
                central.extend_from_slice(&0u16.to_le_bytes()); // comment len
                central.extend_from_slice(&0u16.to_le_bytes()); // disk start
                central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
                central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
                central.extend_from_slice(&offset.to_le_bytes());
                central.extend_from_slice(name.as_bytes());
            }
            let cd_offset = local.len() as u32;
            let mut zip = local;
            zip.extend_from_slice(&central);
            // End of central directory (22 bytes).
            zip.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
            zip.extend_from_slice(&0u16.to_le_bytes()); // disk
            zip.extend_from_slice(&0u16.to_le_bytes()); // cd disk
            zip.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            zip.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            zip.extend_from_slice(&(central.len() as u32).to_le_bytes());
            zip.extend_from_slice(&cd_offset.to_le_bytes());
            zip.extend_from_slice(&0u16.to_le_bytes()); // comment len
            zip
        }

        let dir = std::env::temp_dir().join(format!("crest-zip-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let jar = dir.join("natives.jar");
        std::fs::write(
            &jar,
            stored_zip(&[
                ("libfoo.so", b"fake-so"),
                ("sub/bar.dll", b"fake-dll"),
                ("../evil.txt", b"evil"),
            ]),
        )
        .unwrap();
        let dest = dir.join("natives");
        let written = extract_jar(&jar, &dest).unwrap();
        assert_eq!(written, 3);
        assert_eq!(std::fs::read(dest.join("libfoo.so")).unwrap(), b"fake-so");
        assert_eq!(std::fs::read(dest.join("sub/bar.dll")).unwrap(), b"fake-dll");
        // Traversal entry stays inside dest.
        assert!(dest.join("evil.txt").exists());
        assert!(!dir.join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
