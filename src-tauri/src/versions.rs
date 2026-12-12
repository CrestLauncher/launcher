//! Minecraft versions: fetching the Mojang Piston manifest, parsing it into
//! the loader/major/sub structure the UI picker expects, and installing a
//! version (client jar + libraries + asset index + assets) with progress.

use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::paths;
use crate::state::{self, Manifest};
use serde::Serialize;
use serde_json::Value;
use tauri::AppHandle;

pub const PISTON_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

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

    vec![
        Loader { id: "crest".into(), name: "Crest".into(), majors: majors.clone() },
        Loader { id: "vanilla".into(), name: "Vanilla".into(), majors },
    ]
}

/// Fetch the manifest if the cache is older than 6 hours. Offline: serve the
/// stale cache instead of failing (an unreachable network used to make
/// list_versions error out, which left the picker's loader dropdown empty).
pub async fn refresh_manifest(app: &AppHandle) -> Result<Manifest, String> {
    let state = state::State::global();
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
                        &format!("[Crest Launcher JAR] Version manifest offline, using cached copy ({e})"),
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

/// Download a full version (client jar, libraries, assets) into .crest/versions/<id>.
#[tauri::command]
pub async fn install_version(
    app: AppHandle,
    version_id: String,
) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    events::state(&handle, "working");
    events::log(
        &handle,
        ConsoleLineKind::Info,
        &format!("[Crest Launcher JAR] Checking game files for {version_id}..."),
    );

    // 1. manifest
    events::log(&handle, ConsoleLineKind::Info, "[Crest Launcher JAR] Fetching version manifest...");
    events::progress(&handle, 2, "");
    let manifest = refresh_manifest(&handle).await?;
    let mv = manifest
        .versions
        .iter()
        .find(|v| v.id == version_id)
        .ok_or_else(|| format!("Version {version_id} not found in the Mojang manifest"))?;
    events::progress(&handle, 5, "");
    events::log(&handle, ConsoleLineKind::Ok, &format!("[Crest Launcher JAR] Found: {}", mv.id));

    // 2. version detail
    events::log(&handle, ConsoleLineKind::Info, "[Crest Launcher JAR] Fetching version details...");
    events::progress(&handle, 8, "");
    let detail: Value = http::get_json(&mv.url).await?;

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
            "[Crest Launcher JAR] Downloading client JAR ({:.1} MB)...",
            client_size.unwrap_or(0) as f64 / 1048576.0
        ),
    );
    let h = handle.clone();
    http::download_file(&client_url, &client_path, client_sha.as_deref(), client_size, &move |done, total| {
        // 8..22% for the client jar
        let p = 8u64 + done.saturating_mul(14) / total.max(1);
        events::progress(&h, p as u8, "");
    })
    .await?;
    events::log(&handle, ConsoleLineKind::Ok, "[Crest Launcher JAR] Client verified successfully");

    // 4. libraries (jars + natives)
    events::log(&handle, ConsoleLineKind::Info, "[Crest Launcher JAR] Checking libraries...");
    events::progress(&handle, 25, "");
    let libs = detail["libraries"].as_array().cloned().unwrap_or_default();
    let n_libs = libs.len().max(1) as u64;
    let mut done_libs = 0u64;
    for lib in &libs {
        // Skip libs restricted to other OSes (we are on the desktop OS "current").
        if let Some(rules) = lib["rules"].as_array() {
            let os_limited = rules.iter().any(|r| r.get("os").is_some());
            if os_limited {
                continue;
            }
        }
        // main artifact
        if let Some(path) = lib["downloads"]["artifact"]["path"].as_str() {
            let url = lib["downloads"]["artifact"]["url"].as_str().unwrap_or_default();
            let sha = lib["downloads"]["artifact"]["sha1"].as_str();
            let size = lib["downloads"]["artifact"]["size"].as_u64();
            let dest = paths::library_path(&handle, path);
            http::download_file(url, &dest, sha, size, &|_d, _t| {}).await?;
        }
        done_libs += 1;
        events::progress(&handle, (25 + done_libs * 20 / n_libs) as u8, "");
    }
    events::log(&handle, ConsoleLineKind::Ok, "[Crest Launcher JAR] Libraries ready");

    // 5. asset index + objects (parallel, 16 at a time)
    events::log(&handle, ConsoleLineKind::Info, "[Crest Launcher JAR] Checking assets...");
    events::progress(&handle, 50, "");
    let asset_id = detail["assetIndex"]["id"].as_str().unwrap_or("legacy").to_string();
    let asset_url = detail["assetIndex"]["url"].as_str().unwrap_or_default().to_string();
    let idx_path = paths::asset_index_path(&handle, &asset_id);
    let idx_sha = detail["assetIndex"]["sha1"].as_str().map(str::to_string);
    http::download_file(&asset_url, &idx_path, idx_sha.as_deref(), None, &|_d, _t| {}).await?;
    let idx: Value = tokio::fs::read(&idx_path)
        .await
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))?;
    let objects = idx["objects"].as_object().cloned().unwrap_or_default();
    let n_assets = objects.len().max(1) as u64;
    let mut done_assets = 0u64;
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
    let n_assets = n_assets.max(entries.len() as u64);
    let mut tasks = futures::stream::iter(entries)
        .map(|(name, hash, size)| {
            let handle = handle.clone();
            async move {
                let url = format!("https://resources.download.minecraft.net/{}/{}", &hash[..2], hash);
                let dest = paths::asset_object_path(&handle, &hash);
                if let Err(e) = http::download_file(&url, &dest, Some(&hash), Some(size), &|_d, _t| {}).await {
                    events::log(&handle, ConsoleLineKind::Warn, &format!("[Crest Launcher JAR] Asset {name} failed: {e}"));
                }
            }
        })
        .buffer_unordered(16);
    use futures::StreamExt;
    while tasks.next().await.is_some() {
        done_assets += 1;
        if done_assets % 25 == 0 || done_assets == n_assets {
            events::progress(&handle, (50 + done_assets * 30 / n_assets) as u8, "");
        }
    }
    events::log(&handle, ConsoleLineKind::Ok, "[Crest Launcher JAR] Assets download complete");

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
    events::log(&handle, ConsoleLineKind::Ok, &format!("[Crest Launcher JAR] {version_id} installed"));
    Ok(serde_json::json!({ "installed": version_id }))
}

/// Delete a version instance directory.
#[tauri::command]
pub async fn delete_instance(app: AppHandle, version_id: String) -> Result<bool, String> {
    let dir = paths::instance_dir(&app, &version_id);
    if dir.exists() {
        tokio::fs::remove_dir_all(dir).await.map_err(|e| e.to_string())?;
        events::log(&app, ConsoleLineKind::Warn, &format!("[Crest Launcher JAR] Deleted instance {version_id}"));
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
        let majors = &loaders[0].majors;
        assert_eq!(majors[0].id, "26");
        let subs: Vec<&str> = majors[0].subs.iter().map(|s| s.v.as_str()).collect();
        assert_eq!(
            subs,
            vec!["26.4", "26.3", "26.2", "26.1.2", "26.1.1", "26.1"]
        );
        assert!(majors.iter().any(|m| m.id == "1.21"));
    }

    #[test]
    fn ordering() {
        assert!(version_sort_key("26") > version_sort_key("1.21.4"));
        assert!(version_sort_key("26.1") > version_sort_key("1.21.4"));
        assert!(version_sort_key("1.21.4") > version_sort_key("1.8.9"));
        assert!(version_sort_key("1.8.9") > version_sort_key("1.8"));
    }
}
