//! Settings: get/set/reset, Java detection, log folder, cache clearing.

use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::state::{self, Settings};
use serde_json::Value;
use tauri::AppHandle;

#[tauri::command]
pub async fn get_settings(_app: AppHandle) -> Result<Settings, String> {
    Ok(state::State::global().settings.read().await.clone())
}

/// Update settings (partial merge: any provided keys are set).
#[tauri::command]
pub async fn set_settings(app: AppHandle, patch: Value) -> Result<Settings, String> {
    let state = state::State::global();
    let mut s = state.settings.write().await;
    new_vals_guard(&mut s, patch);
    // Keep min<=max consistent.
    if s.min_ram > s.max_ram {
        s.min_ram = s.max_ram;
    }
    state::save_settings(&app, &s).await?;
    Ok(s.clone())
}

/// Apply a JSON patch object onto Settings (unknown keys ignored).
fn new_vals_guard(s: &mut Settings, patch: Value) {
    if let Some(obj) = patch.as_object() {
        for (k, v) in obj {
            apply_one(s, k, v.clone());
        }
    }
}

fn apply_one(s: &mut Settings, k: &str, v: Value) {
    let as_str = || v.as_str().map(str::to_string);
    let as_f = || v.as_f64();
    let as_b = || v.as_bool();
    match k {
        "resolution" => {
            if let Some(x) = as_str() { s.resolution = x; }
        }
        "maxRam" => {
            if let Some(x) = as_f() { s.max_ram = x.clamp(0.5, 64.0); }
        }
        "minRam" => {
            if let Some(x) = as_f() { s.min_ram = x.clamp(0.5, 64.0); }
        }
        "autoUpdateLauncher" => {
            if let Some(x) = as_b() { s.auto_update_launcher = x; }
        }
        "checkGameUpdates" => {
            if let Some(x) = as_b() { s.check_game_updates = x; }
        }
        "java" => {
            if let Some(x) = as_str() { s.java = x; }
        }
        "jvmArgs" => {
            if let Some(x) = as_str() { s.jvm_args = x; }
        }
        "installer" => {
            if let Some(x) = as_str() { s.installer = x; }
        }
        "compat" => {
            if let Some(x) = as_b() { s.compat = x; }
        }
        "deps" => {
            if let Some(x) = as_b() { s.deps = x; }
        }
        "blockConflict" => {
            if let Some(x) = as_b() { s.block_conflict = x; }
        }
        "autoUpdateMods" => {
            if let Some(x) = as_b() { s.auto_update_mods = x; }
        }
        "gameDir" => {
            if let Some(x) = as_str() { s.game_dir = x; }
        }
        "shotsDir" => {
            if let Some(x) = as_str() { s.shots_dir = x; }
        }
        "savesDir" => {
            if let Some(x) = as_str() { s.saves_dir = x; }
        }
        "analytics" => {
            if let Some(x) = as_b() { s.analytics = x; }
        }
        "discord" => {
            if let Some(x) = as_b() { s.discord = x; }
        }
        "selectedVersion" => {
            if let Some(x) = as_str() { s.selected_version = x; }
        }
        "selectedLoader" => {
            if let Some(x) = as_str() { s.selected_loader = x; }
        }
        "selectedAddon" => {
            if let Some(x) = as_str() { s.selected_addon = x; }
        }
        "lastPage" => {
            if let Some(x) = as_str() { s.last_page = x; }
        }
        "keepConsoleOpen" => {
            if let Some(x) = as_b() { s.keep_console_open = x; }
        }
        "requireMsForOffline" => {
            if let Some(x) = as_b() { s.require_ms_for_offline = x; }
        }
        _ => {}
    }
}

/// Probe the system for Java runtimes (PATH + JAVA_HOME + common dirs).
#[tauri::command]
pub async fn detect_java(_app: AppHandle) -> Result<serde_json::Value, String> {
    let mut found: Vec<String> = Vec::new();

    // JAVA_HOME
    if let Ok(jh) = std::env::var("JAVA_HOME") {
        let bin = std::path::Path::new(&jh).join("bin").join("java");
        if bin.exists() {
            found.push(bin.to_string_lossy().to_string());
        }
    }
    // PATH
    if let Ok(out) = std::process::Command::new("bash")
        .arg("-lc")
        .arg("command -v java")
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() && !found.contains(&s) {
                found.push(s);
            }
        }
    }
    // common Linux locations
    for pat in ["/usr/lib/jvm/*/bin/java", "/usr/java/*/bin/java"] {
        if let Ok(paths) = glob(pat) {
            for p in paths {
                let s = p.to_string_lossy().to_string();
                if !found.contains(&s) {
                    found.push(s);
                }
            }
        }
    }

    // enrich with versions
    let mut out = Vec::new();
    for j in found {
        let ver = std::process::Command::new(&j)
            .arg("-version")
            .output()
            .ok()
            .map(|o| {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                );
                regex::Regex::new(r#"version "(\d+)"#)
                    .ok()
                    .and_then(|re| re.captures(&text))
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().to_string())
            })
            .flatten();
        out.push(serde_json::json!({
            "path": j,
            "version": ver,
        }));
    }
    Ok(serde_json::json!({ "javas": out }))
}

fn glob(pat: &str) -> Result<Vec<std::path::PathBuf>, String> {
    // tiny glob for the two fixed patterns above: /prefix/*/bin/java style
    if let Some(star) = pat.find('*') {
        let (prefix, rest) = pat.split_at(star);
        let rest = rest.trim_start_matches('*'); // consume the star
        if let Some(idx) = rest.rfind('/') {
            let mid = &rest[..idx]; // e.g. "/bin"  (contains the separator after the star)
            let tail = &rest[idx + 1..]; // "java"
            let dir = std::path::Path::new(prefix).join(mid.trim_start_matches('/'));
            let mut v = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let cand = e.path().join(tail);
                    if cand.is_file() {
                        v.push(cand);
                    }
                }
            }
            return Ok(v);
        }
    }
    Ok(vec![])
}

/// Open the logs folder in the system file manager.
#[tauri::command]
pub async fn open_logs_folder(app: AppHandle) -> Result<bool, String> {
    let dir = crate::paths::logs_dir(&app);
    let _ = std::fs::create_dir_all(&dir);
    let ok = open_path(&dir);
    events::log(&app, ConsoleLineKind::Info, &format!("[Settings] Opening logs folder: {}", dir.display()));
    Ok(ok)
}

/// Delete the download cache (assets/libraries/clients) to reclaim space.
#[tauri::command]
pub async fn clear_cache(app: AppHandle) -> Result<serde_json::Value, String> {
    let cache = crate::paths::cache_dir(&app);
    let mut freed: u64 = 0;
    if let Ok(rd) = std::fs::read_dir(&cache) {
        for e in rd.flatten() {
            if let Ok(md) = e.metadata() {
                freed += md.len();
            }
        }
    }
    let _ = tokio::fs::remove_dir_all(&cache).await;
    tokio::fs::create_dir_all(&cache).await.map_err(|e| e.to_string())?;
    events::log(
        &app,
        ConsoleLineKind::Ok,
        &format!("[Settings] Cache cleared ({:.1} MB)", freed as f64 / 1048576.0),
    );
    let _ = http::client();
    Ok(serde_json::json!({ "freedBytes": freed }))
}

fn open_path(p: &std::path::Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(p)
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(p).spawn().is_ok()
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer").arg(p).spawn().is_ok()
    }
}

/// Reset settings to the defaults (settings.html "Reset to defaults").
#[tauri::command]
pub async fn reset_settings(app: AppHandle) -> Result<Settings, String> {
    let state = state::State::global();
    let fresh = Settings::default();
    *state.settings.write().await = fresh.clone();
    state::save_settings(&app, &fresh).await?;
    events::log(&app, ConsoleLineKind::Info, "[Settings] Reset to defaults");
    Ok(fresh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_apply() {
        let mut s = Settings::default();
        let patch: Value =
            serde_json::from_str(r#"{"maxRam": 8, "jvmArgs": "-XX:+UseZGC", "resolution": "windowed", "requireMsForOffline": false}"#).unwrap();
        new_vals_guard(&mut s, patch);
        assert_eq!(s.max_ram, 8.0);
        assert_eq!(s.jvm_args, "-XX:+UseZGC");
        assert_eq!(s.resolution, "windowed");
        assert!(!s.require_ms_for_offline);
    }

    #[test]
    fn unknown_keys_ignored() {
        let mut s = Settings::default();
        let patch: Value = serde_json::from_str(r#"{"nonsense": 1, "minRam": 2.5}"#).unwrap();
        new_vals_guard(&mut s, patch);
        assert_eq!(s.min_ram, 2.5);
    }
}
