//! Modloader support (Fabric / Forge / NeoForge) for the launch path.
//!
//! Profiles: Crest may only run Fabric (plus plain "Crest base");
//! Vanilla may run plain, Fabric, Forge, or NeoForge. `apply_loader`
//! installs the selected loader (downloading its libraries, and for
//! Forge/NeoForge running the official installer headlessly) and returns
//! an effective version detail — vanilla detail merged with the loader's
//! libraries, main class, and arguments — that the normal launch path in
//! `launch.rs` consumes unchanged.

use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::paths;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::AppHandle;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoaderKind {
    None,
    Fabric,
    Forge,
    NeoForge,
}

/// Map a (profile, addon) selection to a loader kind. Crest is
/// Fabric-only; Vanilla allows every loader. Unknown combos are errors
/// (the UI shouldn't produce them, but settings files can be stale).
pub fn resolve_selection(profile: &str, addon: &str) -> Result<LoaderKind, String> {
    let p = profile.trim().to_lowercase();
    let a = addon.trim().to_lowercase();
    match p.as_str() {
        "crest" => match a.as_str() {
            "fabric" => Ok(LoaderKind::Fabric),
            "base" | "vanilla" | "" => Ok(LoaderKind::None),
            _ => Err(format!(
                "Crest only supports the Fabric modloader (got '{addon}'). Pick Fabric or Crest base."
            )),
        },
        "vanilla" => match a.as_str() {
            "fabric" => Ok(LoaderKind::Fabric),
            "forge" => Ok(LoaderKind::Forge),
            "neoforge" => Ok(LoaderKind::NeoForge),
            "vanilla" | "base" | "" => Ok(LoaderKind::None),
            _ => Err(format!("Unknown Vanilla addon '{addon}'.")),
        },
        _ => Err(format!("Unknown loader profile '{profile}'.")),
    }
}

/// Maven coordinate ("group:artifact:version[:classifier]") -> jar path
/// inside a maven repository ("group/path/artifact/version/file.jar").
fn maven_path(name: &str) -> Option<String> {
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let file = match parts.get(3) {
        Some(classifier) => format!("{artifact}-{version}-{classifier}.jar"),
        None => format!("{artifact}-{version}.jar"),
    };
    Some(format!("{group}/{artifact}/{version}/{file}"))
}

fn detail_arg_array(detail: &Value, key: &str) -> Vec<Value> {
    if let Some(arr) = detail["arguments"][key].as_array() {
        return arr.clone();
    }
    if key == "game" {
        if let Some(s) = detail["minecraftArguments"].as_str() {
            return s.split_whitespace().map(|t| json!(t)).collect();
        }
    }
    Vec::new()
}

/// Dedupe key for a library: group:artifact:classifier (version ignored),
/// like Mojang inheritance — a loader's newer copy replaces the vanilla
/// one (e.g. Fabric's ASM 9.10.1 must supersede vanilla's ASM 9.6, or
/// Knot aborts on duplicate ASM classes). Classifier stays in the key so
/// natives variants (lwjgl vs lwjgl:natives-linux) are both kept.
fn library_dedupe_key(lib: &Value) -> String {
    if let Some(name) = lib["name"].as_str() {
        let parts: Vec<&str> = name.split(':').collect();
        if parts.len() >= 3 {
            return format!(
                "{}:{}:{}",
                parts[0],
                parts[1],
                parts.get(3).copied().unwrap_or("")
            );
        }
    }
    lib["downloads"]["artifact"]["path"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

/// Merge vanilla + loader details the way Mojang inheritance does:
/// libraries are concatenated (loader first, deduped by
/// group:artifact:classifier so loader versions win), arguments are
/// concatenated, mainClass/javaVersion come from the loader when
/// present, and assetIndex always stays vanilla's.
fn merge_detail(
    vanilla: &Value,
    loader_libs: Vec<Value>,
    main_class: Option<&str>,
    loader_arguments: Option<&Value>,
    loader_id: &str,
    loader_java_version: Option<&Value>,
) -> Value {
    let mut merged = vanilla.clone();
    merged["id"] = json!(loader_id);

    let mut seen: HashSet<String> = HashSet::new();
    let mut libs: Vec<Value> = Vec::new();
    let vanilla_libs = vanilla["libraries"].as_array().cloned().unwrap_or_default();
    for lib in loader_libs.iter().chain(vanilla_libs.iter()) {
        let key = library_dedupe_key(lib);
        if !key.is_empty() && !seen.insert(key) {
            continue;
        }
        libs.push(lib.clone());
    }
    merged["libraries"] = json!(libs);

    if let Some(mc) = main_class {
        merged["mainClass"] = json!(mc);
    }
    if let Some(jv) = loader_java_version {
        merged["javaVersion"] = jv.clone();
    }
    merged["assetIndex"] = vanilla["assetIndex"].clone();

    let mut game = detail_arg_array(vanilla, "game");
    let mut jvm = detail_arg_array(vanilla, "jvm");
    if let Some(args) = loader_arguments {
        if let Some(a) = args["game"].as_array() {
            game.extend(a.iter().cloned());
        }
        if let Some(a) = args["jvm"].as_array() {
            jvm.extend(a.iter().cloned());
        }
    }
    merged["arguments"] = json!({ "game": game, "jvm": jvm });
    if let Some(obj) = merged.as_object_mut() {
        obj.remove("minecraftArguments");
    }
    merged
}

/// Install the selected loader (if any) and return the effective detail
/// to launch. `vanilla` is the base version detail (already installed).
pub async fn apply_loader(
    app: &AppHandle,
    java: &str,
    mc_version: &str,
    vanilla: &Value,
    kind: LoaderKind,
) -> Result<Value, String> {
    match kind {
        LoaderKind::None => Ok(vanilla.clone()),
        LoaderKind::Fabric => fabric_detail(app, mc_version, vanilla).await,
        LoaderKind::Forge | LoaderKind::NeoForge => {
            forge_like_detail(app, java, mc_version, vanilla, kind).await
        }
    }
}

// ---------------- Fabric ----------------

async fn fabric_detail(app: &AppHandle, mc_version: &str, vanilla: &Value) -> Result<Value, String> {
    events::log(
        app,
        ConsoleLineKind::Info,
        &format!("[Crest Launcher] Resolving Fabric loader for {mc_version}..."),
    );
    let list_url = format!(
        "https://meta.fabricmc.net/v2/versions/loader/{}",
        urlencoding::encode(mc_version)
    );
    let list = crate::versions::await_install_cancellable(http::get_json(&list_url)).await??;
    let entries = list
        .as_array()
        .ok_or_else(|| "Fabric meta returned a non-list response".to_string())?;
    let entry = entries
        .iter()
        .find(|e| e["loader"]["stable"].as_bool() == Some(true))
        .or_else(|| entries.first())
        .ok_or_else(|| format!("No Fabric loader versions for Minecraft {mc_version}"))?;
    let loader_version = entry["loader"]["version"]
        .as_str()
        .ok_or("Fabric meta entry missing loader version")?
        .to_string();
    let loader_maven = entry["loader"]["maven"]
        .as_str()
        .ok_or("Fabric meta entry missing loader maven coordinate")?
        .to_string();
    events::log(
        app,
        ConsoleLineKind::Info,
        &format!("[Crest Launcher] Using Fabric loader {loader_version} for {mc_version}..."),
    );

    let profile_url = format!(
        "https://meta.fabricmc.net/v2/versions/loader/{}/{}",
        urlencoding::encode(mc_version),
        urlencoding::encode(&loader_version)
    );
    let profile = crate::versions::await_install_cancellable(http::get_json(&profile_url)).await??;
    let meta = &profile["launcherMeta"];
    let main_class = meta["mainClass"]["client"]
        .as_str()
        .unwrap_or("net.fabricmc.loader.impl.launch.knot.KnotClient")
        .to_string();

    // (name, maven base url, sha1, size)
    let mut wanted: Vec<(String, String, Option<String>, Option<u64>)> = Vec::new();
    for group in ["common", "client"] {
        if let Some(arr) = meta["libraries"][group].as_array() {
            for l in arr {
                if let (Some(name), Some(url)) = (l["name"].as_str(), l["url"].as_str()) {
                    wanted.push((
                        name.to_string(),
                        url.to_string(),
                        l["sha1"].as_str().map(str::to_string),
                        l["size"].as_u64(),
                    ));
                }
            }
        }
    }
    wanted.push((
        loader_maven,
        "https://maven.fabricmc.net/".to_string(),
        None,
        None,
    ));
    if let Some(im) = profile["intermediary"]["maven"].as_str() {
        wanted.push((im.to_string(), "https://maven.fabricmc.net/".to_string(), None, None));
    }

    let mut loader_libs: Vec<Value> = Vec::new();
    let total = wanted.len();
    for (i, (name, base, sha, size)) in wanted.into_iter().enumerate() {
        crate::versions::check_install_cancel()?;
        let Some(path) = maven_path(&name) else {
            continue;
        };
        // Per-library progress: this loop can take minutes on slow
        // links (maven.fabricmc.net is often very slow) and was
        // previously completely silent until the final "ready" line.
        events::log(
            app,
            ConsoleLineKind::Info,
            &format!("[Crest Launcher] Fabric library {}/{}: {}", i + 1, total, name),
        );
        let full = if base.ends_with(".jar") {
            base.clone()
        } else {
            format!("{}/{}", base.trim_end_matches('/'), path)
        };
        let dest = paths::library_path(app, &path);
        // In-file progress output every ~25% (throttled via the
        // atomic bucket), so a multi-minute single jar still shows
        // signs of life between the per-library lines.
        let h = app.clone();
        let nm = name.clone();
        let last_pct = Arc::new(AtomicU32::new(0));
        let last_pct2 = last_pct.clone();
        let on_progress = move |done: u64, total_b: u64| {
            if total_b == 0 {
                return;
            }
            let pct = (done.saturating_mul(100) / total_b) as u32;
            let prev = last_pct2.load(Ordering::SeqCst);
            if pct >= prev + 25 || (done >= total_b && prev < 100) {
                last_pct2.store(pct.max(prev), Ordering::SeqCst);
                events::log(
                    &h,
                    ConsoleLineKind::Info,
                    &format!(
                        "[Crest Launcher] {}: {}% ({:.1} MiB / {:.1} MiB)",
                        nm,
                        pct,
                        done as f64 / 1048576.0,
                        total_b as f64 / 1048576.0
                    ),
                );
            }
        };
        crate::versions::await_install_cancellable(http::download_file(
            &full,
            &dest,
            sha.as_deref(),
            size,
            &on_progress,
        ))
        .await??;
        loader_libs.push(json!({
            "name": name,
            "downloads": { "artifact": { "path": path, "url": full, "sha1": sha, "size": size } }
        }));
    }
    events::log(
        app,
        ConsoleLineKind::Ok,
        &format!("[Crest Launcher] Fabric loader {loader_version} ready for {mc_version} ({} jars)", loader_libs.len()),
    );
    Ok(merge_detail(
        vanilla,
        loader_libs,
        Some(&main_class),
        None,
        &format!("fabric-loader-{loader_version}-{mc_version}"),
        None,
    ))
}

// ---------------- Forge / NeoForge ----------------

async fn latest_from_metadata(url: &str, prefix: &str) -> Result<String, String> {
    let bytes = http::get_bytes(url).await?;
    let xml = String::from_utf8_lossy(&bytes);
    let re = regex::Regex::new(r"<version>([^<]+)</version>").map_err(|e| e.to_string())?;
    let mut best: Option<String> = None;
    for cap in re.captures_iter(&xml) {
        let v = cap[1].trim();
        if !v.starts_with(prefix) {
            continue;
        }
        let better = match &best {
            None => true,
            Some(b) => crate::versions::version_sort_key(v) > crate::versions::version_sort_key(b),
        };
        if better {
            best = Some(v.to_string());
        }
    }
    best.ok_or_else(|| format!("No versions with prefix '{prefix}' found at {url}"))
}

fn neoforge_prefix(mc_version: &str) -> String {
    let parts: Vec<&str> = mc_version.split('.').collect();
    let major = parts.get(1).copied().unwrap_or("21");
    let minor = parts.get(2).copied().unwrap_or("0");
    format!("{major}.{minor}.")
}

fn link_or_copy(src: &Path, dst: &Path) -> Result<(), String> {
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    {
        if std::os::unix::fs::symlink(src, dst).is_ok() {
            return Ok(());
        }
    }
    std::fs::copy(src, dst)
        .map_err(|e| format!("Failed to stage {} -> {}: {e}", src.display(), dst.display()))?;
    Ok(())
}

fn find_generated_version(staging: &Path, mc_version: &str) -> Option<(PathBuf, Value)> {
    let versions_dir = staging.join("versions");
    let rd = std::fs::read_dir(&versions_dir).ok()?;
    for entry in rd.flatten() {
        let dir = entry.path();
        let Some(dir_name) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if dir_name == mc_version {
            continue;
        }
        let candidate = dir.join(format!("{dir_name}.json"));
        let Ok(bytes) = std::fs::read(&candidate) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if value["inheritsFrom"].as_str() == Some(mc_version) {
            return Some((candidate, value));
        }
    }
    None
}

/// Copy any files the installer produced under `<staging>/libraries`
/// into the shared library cache (only missing ones). The generated
/// version JSON does not list every produced artifact — NeoForge's
/// ProductionClientProvider loads its srg/extra/patched-client jars
/// straight from the library directory at runtime, so they must exist
/// there even though they are not classpath libraries.
fn copy_staging_libraries(app: &AppHandle, staging: &Path) -> Result<usize, String> {
    let src_root = staging.join("libraries");
    if !src_root.is_dir() {
        return Ok(0);
    }
    let dst_root = paths::library_path(app, "");
    let mut copied = 0usize;
    let mut stack = vec![src_root.clone()];
    while let Some(dir) = stack.pop() {
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let Ok(rel) = path.strip_prefix(&src_root) else {
                continue;
            };
            let dst = dst_root.join(rel);
            if dst.exists() {
                continue;
            }
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
            }
            std::fs::copy(&path, &dst)
                .map_err(|e| format!("Failed to copy {} -> {}: {e}", path.display(), dst.display()))?;
            copied += 1;
        }
    }
    Ok(copied)
}

async fn ensure_cached_library(app: &AppHandle, lib: &Value, staging: &Path) -> Result<(), String> {
    let artifact = &lib["downloads"]["artifact"];
    let Some(path) = artifact["path"].as_str() else {
        return Ok(());
    };
    let dest = paths::library_path(app, path);
    if dest.exists() {
        return Ok(());
    }
    let staged = staging.join("libraries").join(path);
    if staged.exists() {
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }
        tokio::fs::copy(&staged, &dest)
            .await
            .map_err(|e| format!("Failed to copy {} -> {}: {e}", staged.display(), dest.display()))?;
        return Ok(());
    }
    let url = artifact["url"]
        .as_str()
        .filter(|u| !u.is_empty())
        .map(str::to_string)
        .or_else(|| {
            lib["url"]
                .as_str()
                .map(|b| format!("{}/{}", b.trim_end_matches('/'), path))
        });
    let Some(url) = url else {
        return Err(format!(
            "Loader library {path} was not produced by the installer and has no download URL"
        ));
    };
    crate::versions::check_install_cancel()?;
    events::log(
        app,
        ConsoleLineKind::Info,
        &format!("[Crest Launcher] Downloading loader library {path}..."),
    );
    crate::versions::await_install_cancellable(http::download_file(
        &url,
        &dest,
        artifact["sha1"].as_str(),
        artifact["size"].as_u64(),
        &|_d, _t| {},
    ))
    .await??;
    Ok(())
}

/// The Forge/NeoForge installers refuse to run ("There is no Minecraft
/// launcher profile ..., you need to run the launcher first!") unless
/// the target directory already has a launcher_profiles.json. Seed a
/// minimal one so headless installs into our staging dir work.
fn ensure_launcher_profiles(staging: &Path) -> Result<(), String> {
    std::fs::create_dir_all(staging)
        .map_err(|e| format!("Failed to create {}: {e}", staging.display()))?;
    let profiles = staging.join("launcher_profiles.json");
    if !profiles.exists() {
        std::fs::write(&profiles, "{\"profiles\":{},\"settings\":{},\"version\":3}")
            .map_err(|e| format!("Failed to write {}: {e}", profiles.display()))?;
    }
    Ok(())
}

async fn run_installer(
    app: &AppHandle,
    java: &str,
    installer: &Path,
    staging: &Path,
    arg: &str,
    label: &str,
) -> Result<(), String> {
    events::log(
        app,
        ConsoleLineKind::Info,
        &format!("[Crest Launcher] Running {label} installer (headless)..."),
    );
    let mut cmd = tokio::process::Command::new(java);
    cmd.arg("-jar")
        .arg(installer)
        .arg(format!("{arg}={}", staging.display()))
        .current_dir(staging);
    let out = tokio::time::timeout(Duration::from_secs(900), cmd.output())
        .await
        .map_err(|_| format!("{label} installer timed out after 900s"))?
        .map_err(|e| format!("Failed to run {label} installer: {e}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail_start = lines.len().saturating_sub(40);
    for line in &lines[tail_start..] {
        events::log(
            app,
            ConsoleLineKind::Info,
            &format!("[Crest Launcher] Installer: {line}"),
        );
    }
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{label} installer failed with {} (see installer lines above)",
            out.status
        ))
    }
}

async fn forge_like_detail(
    app: &AppHandle,
    java: &str,
    mc_version: &str,
    vanilla: &Value,
    kind: LoaderKind,
) -> Result<Value, String> {
    let (label, metadata_url, installer_arg) = match kind {
        LoaderKind::Forge => (
            "Forge",
            "https://files.minecraftforge.net/maven/net/minecraftforge/forge/maven-metadata.xml",
            "--installClient",
        ),
        _ => (
            "NeoForge",
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml",
            "--install-client",
        ),
    };
    let prefix = match kind {
        LoaderKind::Forge => format!("{mc_version}-"),
        _ => neoforge_prefix(mc_version),
    };
    events::log(
        app,
        ConsoleLineKind::Info,
        &format!("[Crest Launcher] Resolving latest {label} for {mc_version}..."),
    );
    let loader_version = latest_from_metadata(metadata_url, &prefix).await?;
    let staging = paths::crest_root(app)
        .join("loaders")
        .join(format!("{}-{loader_version}", label.to_lowercase()));

    let mut generated = find_generated_version(&staging, mc_version);
    if generated.is_none() {
        let installer_file = format!("{}-{loader_version}-installer.jar", label.to_lowercase());
        let installer_url = match kind {
            LoaderKind::Forge => format!(
                "https://files.minecraftforge.net/maven/net/minecraftforge/forge/{loader_version}/{installer_file}"
            ),
            _ => format!(
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader_version}/{installer_file}"
            ),
        };
        let installer_path = paths::cache_dir(app).join("loaders").join(&installer_file);
        if !installer_path.exists() {
            if let Some(parent) = installer_path.parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            events::log(
                app,
                ConsoleLineKind::Info,
                &format!("[Crest Launcher] Downloading {label} installer {loader_version}..."),
            );
            http::download_file(&installer_url, &installer_path, None, None, &|_d, _t| {}).await?;
        }
        // Stage the vanilla client where the installer expects it.
        let safe_mc = paths::safe_version(mc_version);
        let client_src = paths::instance_dir(app, mc_version).join(format!("{safe_mc}.jar"));
        let client_dst = staging
            .join("versions")
            .join(&safe_mc)
            .join(format!("{safe_mc}.jar"));
        link_or_copy(&client_src, &client_dst)?;
        tokio::fs::create_dir_all(&staging).await.map_err(|e| e.to_string())?;
        ensure_launcher_profiles(&staging)?;
        run_installer(app, java, &installer_path, &staging, installer_arg, label).await?;
        generated = find_generated_version(&staging, mc_version);
    }
    let Some((_path, gen)) = generated else {
        return Err(format!(
            "{label} installer did not produce a version JSON under {}",
            staging.display()
        ));
    };
    // Installer-produced artifacts that are not classpath libraries
    // (NeoForge's srg/extra/patched-client jars) must also land in the
    // shared library cache — FML loads them from there at runtime.
    copy_staging_libraries(app, &staging)?;

    let mut loader_libs: Vec<Value> = Vec::new();
    for lib in gen["libraries"].as_array().cloned().unwrap_or_default() {
        ensure_cached_library(app, &lib, &staging).await?;
        loader_libs.push(lib);
    }
    let loader_id = gen["id"]
        .as_str()
        .unwrap_or("loader")
        .to_string();
    events::log(
        app,
        ConsoleLineKind::Ok,
        &format!("[Crest Launcher] {label} {loader_version} ready for {mc_version}"),
    );
    Ok(merge_detail(
        vanilla,
        loader_libs,
        gen["mainClass"].as_str(),
        gen.get("arguments"),
        &loader_id,
        gen.get("javaVersion"),
    ))
}

#[cfg(test)]
mod tests {
    use super::{maven_path, merge_detail, resolve_selection, LoaderKind};

    #[test]
    fn selection_rules() {
        assert_eq!(resolve_selection("Crest", "fabric"), Ok(LoaderKind::Fabric));
        assert_eq!(resolve_selection("Crest", "base"), Ok(LoaderKind::None));
        assert!(resolve_selection("Crest", "forge").is_err());
        assert!(resolve_selection("Crest", "neoforge").is_err());
        assert_eq!(resolve_selection("Vanilla", "vanilla"), Ok(LoaderKind::None));
        assert_eq!(resolve_selection("Vanilla", "fabric"), Ok(LoaderKind::Fabric));
        assert_eq!(resolve_selection("Vanilla", "forge"), Ok(LoaderKind::Forge));
        assert_eq!(resolve_selection("Vanilla", "neoforge"), Ok(LoaderKind::NeoForge));
        assert!(resolve_selection("Quilt", "fabric").is_err());
    }

    #[test]
    fn maven_paths() {
        assert_eq!(
            maven_path("org.ow2.asm:asm:9.10.1").as_deref(),
            Some("org/ow2/asm/asm/9.10.1/asm-9.10.1.jar")
        );
        assert_eq!(
            maven_path("net.fabricmc:sponge-mixin:0.17.5+mixin.0.8.7").as_deref(),
            Some("net/fabricmc/sponge-mixin/0.17.5+mixin.0.8.7/sponge-mixin-0.17.5+mixin.0.8.7.jar")
        );
        assert_eq!(
            maven_path("org.lwjgl:lwjgl:3.3.3:natives-linux").as_deref(),
            Some("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar")
        );
        assert_eq!(maven_path("bad"), None);
    }

    #[test]
    fn merge_dedupes_by_ga_classifier_loader_wins() {
        let vanilla = serde_json::json!({
            "id": "1.21.5",
            "mainClass": "vanilla.Main",
            "assetIndex": { "id": "21" },
            "libraries": [
                { "name": "org.ow2.asm:asm:9.6",
                  "downloads": { "artifact": { "path": "org/ow2/asm/asm/9.6/asm-9.6.jar" } } },
                { "name": "org.lwjgl:lwjgl:3.3.3",
                  "downloads": { "artifact": { "path": "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar" } } },
                { "name": "org.lwjgl:lwjgl:3.3.3:natives-linux",
                  "downloads": { "artifact": { "path": "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar" } } }
            ],
            "arguments": { "game": [], "jvm": [] }
        });
        let loader = vec![serde_json::json!({
            "name": "org.ow2.asm:asm:9.10.1",
            "downloads": { "artifact": { "path": "org/ow2/asm/asm/9.10.1/asm-9.10.1.jar" } }
        })];
        let merged = merge_detail(&vanilla, loader, None, None, "test-loader", None);
        let paths: Vec<&str> = merged["libraries"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|l| l["downloads"]["artifact"]["path"].as_str())
            .collect();
        assert!(paths.contains(&"org/ow2/asm/asm/9.10.1/asm-9.10.1.jar"), "{paths:?}");
        assert!(!paths.contains(&"org/ow2/asm/asm/9.6/asm-9.6.jar"), "{paths:?}");
        assert!(paths.iter().any(|p| p.ends_with("-natives-linux.jar")), "{paths:?}");
        assert!(paths.iter().any(|p| p.ends_with("lwjgl-3.3.3.jar")), "{paths:?}");
    }
}
