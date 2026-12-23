//! Settings: get/set/reset, Java detection, log folder, cache clearing.

use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::state::{self, Settings};
use serde_json::Value;
use tauri::AppHandle;

#[tauri::command]
pub async fn get_startup_warnings() -> Result<Vec<String>, String> {
    let mut w = state::State::global().startup_warnings.write().await;
    Ok(std::mem::take(&mut *w))
}

#[tauri::command]
pub async fn get_settings(_app: AppHandle) -> Result<Settings, String> {
    // Resolve {gameDir}/{version} folder templates to real paths so the
    // UI never shows the Figma placeholders (existing settings files
    // already contain the templates — resolving here fixes them in place
    // for display without rewriting the stored defaults).
    Ok(state::State::global().settings.read().await.clone().with_resolved_folders())
}

/// Update settings (partial merge: any provided keys are set).
#[tauri::command]
pub async fn set_settings(app: AppHandle, patch: Value) -> Result<Settings, String> {
    let state = state::State::global();
    let mut s = state.settings.write().await;
    let discord_touched = patch.get("discord").is_some();
    let analytics_opted_in = patch.get("analytics").and_then(|v| v.as_bool()) == Some(true);
    new_vals_guard(&mut s, patch);
    // Keep min<=max consistent.
    if s.min_ram > s.max_ram {
        s.min_ram = s.max_ram;
    }
    state::save_settings(&app, &s).await?;
    // Discord presence follows the toggle immediately.
    if discord_touched {
        if s.discord {
            if let Some((details, state, started)) = crate::launch::current_game_info().await {
                crate::discord::set_game_presence(&details, &state, started).await;
            } else {
                crate::discord::set_idle_presence().await;
            }
        } else {
            crate::discord::clear_presence_async().await;
        }
    }
    drop(s);
    if analytics_opted_in {
        crate::analytics::spawn_ping(app.clone());
    }
    Ok(state.settings.read().await.clone().with_resolved_folders())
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
        "modsDir" => {
            if let Some(x) = as_str() { s.mods_dir = x; }
        }
        "discord" => {
            if let Some(x) = as_b() { s.discord = x; }
        }
        "badge" => {
            if let Some(x) = as_b() { s.badge = x; }
        }
        "badgeConsentAsked" => {
            if let Some(x) = as_b() { s.badge_consent_asked = x; }
        }
        "analytics" => {
            if let Some(x) = as_b() {
                s.analytics = x;
                if x && s.analytics_id.trim().is_empty() {
                    s.analytics_id = uuid::Uuid::new_v4().to_string();
                }
            }
        }
        "analyticsConsentAsked" => {
            if let Some(x) = as_b() { s.analytics_consent_asked = x; }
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
        "lastSeenLauncherVersion" => {
            if let Some(x) = as_str() { s.last_seen_launcher_version = x; }
        }
        "discreteGpu" => {
            if let Some(x) = as_b() { s.discrete_gpu = x; }
        }
        "performancePreset" => {
            if let Some(x) = as_b() { s.performance_preset = x; }
        }
        "essentialsPreset" => {
            if let Some(x) = as_b() { s.essentials_preset = x; }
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

/// Total physical RAM of this machine, for sizing the RAM sliders
/// (previously hardcoded 16 GB / 8 GB regardless of the PC).
#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SystemMemory {
    pub total_bytes: u64,
    pub total_gb: f64,
}

#[tauri::command]
pub async fn system_memory() -> Result<SystemMemory, String> {
    let total_bytes =
        detect_total_memory_bytes().ok_or("could not detect installed RAM")?;
    Ok(SystemMemory {
        total_bytes,
        total_gb: total_bytes as f64 / 1073741824.0,
    })
}

/// Linux-only: the other platforms read total RAM through their own APIs.
#[cfg(any(target_os = "linux", test))]
fn parse_mem_total_kb(meminfo: &str) -> Option<u64> {
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest
                .split_whitespace()
                .next()
                .and_then(|n| n.parse().ok())?;
            return Some(kb.saturating_mul(1024));
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn detect_total_memory_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_mem_total_kb(&text)
}

#[cfg(target_os = "macos")]
fn detect_total_memory_bytes() -> Option<u64> {
    let out = std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().ok()
}

#[cfg(target_os = "windows")]
fn detect_total_memory_bytes() -> Option<u64> {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }
    extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }
    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok != 0 && status.ull_total_phys > 0 {
        Some(status.ull_total_phys)
    } else {
        None
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn detect_total_memory_bytes() -> Option<u64> {
    None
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
    let via = open_in_file_manager(&dir).await?;
    events::log(
        &app,
        ConsoleLineKind::Info,
        &format!("[Settings] Opening logs folder: {} (via {via})", dir.display()),
    );
    Ok(true)
}

/// Open a Settings "Folders" path (Browse buttons) in the system file
/// manager. Placeholders/{~/relative} are resolved against the current
/// settings and the directory is created if needed (screenshots/saves
/// rarely exist before the game runs), so Browse always has somewhere
/// real to open. Returns Err (surfaced as a toast) instead of silently
/// doing nothing when no opener works.
#[tauri::command]
pub async fn open_folder(app: AppHandle, path: String) -> Result<bool, String> {
    let settings = state::State::global().settings.read().await.clone();
    let target = resolve_folder_path(&settings, &path);
    if target.as_os_str().is_empty() {
        return Err("That folder path is empty".into());
    }
    let target = if target.is_file() {
        target
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or(target.clone())
    } else {
        target
    };
    std::fs::create_dir_all(&target)
        .map_err(|e| format!("Could not create {}: {e}", target.display()))?;
    let via = open_in_file_manager(&target).await?;
    events::log(
        &app,
        ConsoleLineKind::Info,
        &format!("[Settings] Opening folder: {} (via {via})", target.display()),
    );
    Ok(true)
}

/// Terminal programs to try for a folder, best first. The working
/// directory is set on the child process, so terminals that accept
/// it (all of these) open right in the target folder.
/// (macOS opens Terminal.app directly and never calls this.)
#[cfg(not(target_os = "macos"))]
fn terminal_candidates() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(t) = std::env::var("TERMINAL") {
        let t = t.trim();
        if !t.is_empty() {
            out.push(t.to_string());
        }
    }
    #[cfg(target_os = "linux")]
    {
        for t in [
            "xdg-terminal-emulator",
            "kgx",
            "gnome-terminal",
            "konsole",
            "xfce4-terminal",
            "kitty",
            "alacritty",
            "wezterm",
            "foot",
            "st",
            "xterm",
        ] {
            if !out.iter().any(|x| x == t) {
                out.push(t.into());
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        out.push("wt".into());
        out.push("cmd".into());
    }
    out
}

/// Open a terminal with its working directory set to a Settings
/// folder path (the Browse buttons). Resolves placeholders and
/// creates the directory first, like open_folder.
#[tauri::command]
pub async fn open_terminal(app: AppHandle, path: String) -> Result<bool, String> {
    let settings = state::State::global().settings.read().await.clone();
    let target = resolve_folder_path(&settings, &path);
    if target.as_os_str().is_empty() {
        return Err("That folder path is empty".into());
    }
    let target = if target.is_file() {
        target
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or(target.clone())
    } else {
        target
    };
    std::fs::create_dir_all(&target)
        .map_err(|e| format!("Could not create {}: {e}", target.display()))?;

    #[cfg(target_os = "macos")]
    {
        let st = std::process::Command::new("open")
            .arg("-a")
            .arg("Terminal")
            .arg(&target)
            .spawn();
        return match st {
            Ok(_) => {
                events::log(
                    &app,
                    ConsoleLineKind::Info,
                    &format!("[Settings] Opening terminal in: {}", target.display()),
                );
                Ok(true)
            }
            Err(e) => Err(format!("Could not open a terminal: {e}")),
        };
    }

    #[cfg(not(target_os = "macos"))]
    {
        for term in terminal_candidates() {
            let mut cmd = std::process::Command::new(&term);
            #[cfg(target_os = "windows")]
            if term == "wt" {
                cmd.arg("-d").arg(&target);
            }
            if cmd.current_dir(&target).spawn().is_ok() {
                events::log(
                    &app,
                    ConsoleLineKind::Info,
                    &format!("[Settings] Opening terminal ({term}) in: {}", target.display()),
                );
                return Ok(true);
            }
        }
        Err("No terminal emulator found (tried $TERMINAL, xdg-terminal-emulator, gnome-terminal, konsole, kitty, alacritty, xterm)".into())
    }
}

/// Resolve a folder field value to a real path: {gameDir}/{version}
/// placeholders and ~ expansion, relative paths anchored at the game dir.
fn resolve_folder_path(s: &Settings, raw: &str) -> std::path::PathBuf {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return std::path::PathBuf::new();
    }
    let version = s.selected_version.trim();
    let version = if version.is_empty() { "1.21.5" } else { version };
    let expanded = crate::paths::expand(trimmed, &s.resolved_game_dir(), version);
    let expanded = crate::paths::expand_home(&expanded);
    let p = std::path::PathBuf::from(&expanded);
    if p.is_relative() {
        std::path::PathBuf::from(s.resolved_game_dir()).join(p)
    } else {
        p
    }
}

/// Opener programs to try for a folder, best first. xdg-open/gio are the
/// standard Linux hand-offs; the file managers themselves are the
/// fallback for minimal setups where xdg-open has no handler configured
/// (spawn succeeds but nothing opens — the old silent failure).
fn opener_candidates(p: &std::path::Path) -> Vec<(String, Vec<String>)> {
    let s = p.to_string_lossy().into_owned();
    #[cfg(target_os = "linux")]
    {
        // Native file managers first (Dolphin/Thunar/...): they
        // open the folder directly and reliably, unlike xdg-open
        // handlers that may be missing or point elsewhere.
        vec![
            ("dolphin".into(), vec![s.clone()]),
            ("thunar".into(), vec![s.clone()]),
            ("nautilus".into(), vec![s.clone()]),
            ("nemo".into(), vec![s.clone()]),
            ("caja".into(), vec![s.clone()]),
            ("pcmanfm".into(), vec![s.clone()]),
            ("exo-open".into(), vec![s.clone()]),
            ("kde-open".into(), vec![s.clone()]),
            ("gnome-open".into(), vec![s.clone()]),
            ("xdg-open".into(), vec![s.clone()]),
            ("gio".into(), vec!["open".into(), s]),
        ]
    }
    #[cfg(target_os = "macos")]
    {
        vec![("open".into(), vec![s])]
    }
    #[cfg(target_os = "windows")]
    {
        vec![("explorer".into(), vec![s])]
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        vec![]
    }
}

fn opener_on_path(prog: &str) -> bool {
    if prog.contains('/') || prog.contains('\\') {
        return std::path::Path::new(prog).exists();
    }
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    #[allow(unused_mut)]
    let mut names = vec![prog.to_string()];
    #[cfg(target_os = "windows")]
    names.push(format!("{prog}.exe"));
    for dir in std::env::split_paths(&path) {
        for name in &names {
            if dir.join(name).exists() {
                return true;
            }
        }
    }
    false
}

/// Try each opener until one takes the folder. Spawn-success alone is
/// not enough (xdg-open happily exits nonzero when nothing handles the
/// path), so a candidate only counts when it exits 0 or is still running
/// after a grace period (foreground file managers). Returns the opener
/// that worked; Err lists every attempt so the UI can tell the user.
async fn open_in_file_manager(p: &std::path::Path) -> Result<String, String> {
    use std::process::Stdio;
    let mut failures: Vec<String> = Vec::new();
    for (prog, args) in opener_candidates(p) {
        if !opener_on_path(&prog) {
            failures.push(format!("{prog}: not found"));
            continue;
        }
        let mut child = match std::process::Command::new(&prog)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                failures.push(format!("{prog}: {e}"));
                continue;
            }
        };
        for i in 0..20 {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        return Ok(prog);
                    }
                    failures.push(format!("{prog}: exited {status}"));
                    break;
                }
                Ok(None) if i == 19 => return Ok(prog), // still running: opened
                Ok(None) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
                Err(e) => {
                    failures.push(format!("{prog}: {e}"));
                    break;
                }
            }
        }
    }
    Err(format!(
        "No file manager could open {}. Tried: {}",
        p.display(),
        failures.join("; ")
    ))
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

/// Reset settings to the defaults (settings.html "Reset to defaults").
#[tauri::command]
pub async fn reset_settings(app: AppHandle) -> Result<Settings, String> {
    let state = state::State::global();
    let fresh = Settings::default();
    *state.settings.write().await = fresh.clone();
    state::save_settings(&app, &fresh).await?;
    events::log(&app, ConsoleLineKind::Info, "[Settings] Reset to defaults");
    Ok(fresh.with_resolved_folders())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_apply() {
        let mut s = Settings::default();
        let patch: Value =
            serde_json::from_str(r#"{"maxRam": 8, "jvmArgs": "-XX:+UseZGC", "resolution": "windowed"}"#).unwrap();
        new_vals_guard(&mut s, patch);
        assert_eq!(s.max_ram, 8.0);
        assert_eq!(s.jvm_args, "-XX:+UseZGC");
        assert_eq!(s.resolution, "windowed");
    }

    #[test]
    fn folders_resolve_to_real_paths() {
        // The Figma templates must never reach the UI: they resolve
        // against gameDir + the selected version.
        let mut s = Settings::default();
        s.game_dir = "/home/tester/.crest".into();
        s.selected_version = "26.4".into();
        let shown = s.with_resolved_folders();
        assert_eq!(shown.game_dir, "/home/tester/.crest");
        assert_eq!(shown.shots_dir, "/home/tester/.crest/versions/26.4/screenshots");
        assert_eq!(shown.saves_dir, "/home/tester/.crest/versions/26.4/saves");
        // Stored settings keep the templates so paths follow the version.
        assert!(s.shots_dir.contains("{version}"));

        // A custom absolute path passes through untouched.
        s.shots_dir = "/opt/mc/shots".into();
        assert_eq!(s.resolved_shots_dir(), "/opt/mc/shots");
    }

    #[test]
    fn resolve_folder_path_handles_templates_and_relative() {
        let mut s = Settings::default();
        s.game_dir = "/home/tester/.crest".into();
        s.selected_version = "1.21.5".into();
        assert_eq!(
            resolve_folder_path(&s, "{gameDir}/versions/{version}/screenshots"),
            std::path::PathBuf::from("/home/tester/.crest/versions/1.21.5/screenshots")
        );
        assert_eq!(
            resolve_folder_path(&s, "screenshots"),
            std::path::PathBuf::from("/home/tester/.crest/screenshots")
        );
        assert_eq!(resolve_folder_path(&s, "  "), std::path::PathBuf::new());
        assert_eq!(
            resolve_folder_path(&s, "/opt/mc"),
            std::path::PathBuf::from("/opt/mc")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_openers_start_with_native_then_fallbacks() {
        let cands = opener_candidates(std::path::Path::new("/tmp"));
        let pos = |name: &str| cands.iter().position(|(p, _)| p == name);
        assert_eq!(cands[0].0, "dolphin");
        assert!(pos("xdg-open").is_some());
        assert!(pos("nautilus") < pos("xdg-open"));
        assert!(cands.iter().any(|(p, a)| p == "gio" && a[0] == "open"));
        assert!(cands.len() > 3);
    }

    #[test]
    fn mem_total_parsed_from_meminfo() {
        let text = "MemTotal:       16384000 kB\nMemFree:         1024000 kB\n";
        assert_eq!(parse_mem_total_kb(text), Some(16384000u64 * 1024));
        assert_eq!(parse_mem_total_kb("MemFree: 1 kB\n"), None);
    }

    #[test]
    fn unknown_keys_ignored() {
        let mut s = Settings::default();
        let patch: Value = serde_json::from_str(r#"{"nonsense": 1, "minRam": 2.5}"#).unwrap();
        new_vals_guard(&mut s, patch);
        assert_eq!(s.min_ram, 2.5);
    }

    #[test]
    fn analytics_defaults_off_until_opt_in() {
        let s = Settings::default();
        assert!(!s.analytics);
        assert!(!s.analytics_consent_asked);
        assert!(s.analytics_id.is_empty());
    }

    #[test]
    fn old_settings_with_badge_on_still_require_consent_prompt() {
        let s: Settings = serde_json::from_str(r#"{"badge": true}"#).unwrap();
        assert!(s.badge);
        assert!(!s.badge_consent_asked);
        assert!(!Settings::default().badge);
    }
}
