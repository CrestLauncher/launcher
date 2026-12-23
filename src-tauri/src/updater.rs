//! Launcher self-update: check the latest GitHub release, download
//! the platform asset, verify it against SHA256SUMS.txt, and install
//! it where the platform allows (AppImage self-replace + relaunch,
//! Windows installer launch, macOS DMG open; .pkg/.deb downloads are
//! handed back with the exact install command for the user to run).

use crate::events::{self, ConsoleLineKind};
use crate::http;
use serde::Serialize;
use serde_json::Value;
use std::cmp::Ordering;
use std::path::Path;
use tauri::AppHandle;

const RELEASES_LATEST_URL: &str =
    "https://api.github.com/repos/CrestLauncher/launcher/releases/latest";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub available: bool,
    pub current: String,
    pub latest: String,
    pub name: String,
    pub notes: String,
    pub url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
}

/// Returned by apply_update when a game session is live: the update
/// must never install (or exit the launcher) under a running game.
/// The frontend treats this as "defer until the game closes".
pub const GAME_RUNNING_DEFERRED: &str = "GAME_RUNNING_DEFERRED";

fn current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Split "1.0.0-alpha.11" into (core numeric segments, prerelease
/// segments). core pads with zeros when comparing.
fn parse_version(v: &str) -> (Vec<u64>, Vec<String>) {
    let v = v.trim().strip_prefix('v').unwrap_or_else(|| v.trim());
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, p),
        None => (v, ""),
    };
    let core_nums: Vec<u64> = core
        .split('.')
        .map(|s| s.parse::<u64>().unwrap_or(0))
        .collect();
    let pre_segs: Vec<String> = if pre.is_empty() {
        Vec::new()
    } else {
        pre.split(['.', '-'])
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect()
    };
    (core_nums, pre_segs)
}

fn compare_versions(a: &str, b: &str) -> Ordering {
    let (ac, ap) = parse_version(a);
    let (bc, bp) = parse_version(b);
    for i in 0..ac.len().max(bc.len()) {
        let x = ac.get(i).copied().unwrap_or(0);
        let y = bc.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    // No prerelease outranks any prerelease (semver).
    match (ap.is_empty(), bp.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            for i in 0..ap.len().max(bp.len()) {
                let (x, y) = (ap.get(i), bp.get(i));
                match (x, y) {
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(x), Some(y)) => {
                        let xn = x.parse::<u64>().ok();
                        let yn = y.parse::<u64>().ok();
                        let o = match (xn, yn) {
                            (Some(m), Some(n)) => m.cmp(&n),
                            // Numeric segments sort before alphanumeric.
                            (Some(_), None) => Ordering::Less,
                            (None, Some(_)) => Ordering::Greater,
                            (None, None) => x.cmp(y),
                        };
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                    (None, None) => break,
                }
            }
            Ordering::Equal
        }
    }
}

fn is_newer(latest: &str, current: &str) -> bool {
    compare_versions(latest, current) == Ordering::Greater
}

fn asset_name_url(a: &Value) -> Option<(String, String, Option<u64>)> {
    Some((
        a["name"].as_str()?.to_string(),
        a["browser_download_url"].as_str()?.to_string(),
        a["size"].as_u64(),
    ))
}

/// Pick the release asset for this platform/install type.
fn pick_asset(assets: &[Value]) -> Option<(String, String, Option<u64>)> {
    let find = |pred: &dyn Fn(&str) -> bool| {
        assets.iter().filter_map(asset_name_url).find(|(n, _, _)| pred(n))
    };
    if cfg!(target_os = "windows") {
        return find(&|n: &str| n.ends_with("-setup.exe"));
    }
    if cfg!(target_os = "macos") {
        return find(&|n: &str| n.ends_with(".dmg"));
    }
    // Linux: AppImage installs self-replace; package-manager installs
    // (Arch .pkg.tar.zst / .deb) are downloaded for a manual install.
    let exe = std::env::current_exe().ok();
    let running_appimage = std::env::var_os("APPIMAGE").is_some()
        || exe
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_lowercase().contains(".appimage"))
            .unwrap_or(false);
    if running_appimage {
        if let Some(a) = find(&|n: &str| n.to_lowercase().ends_with(".appimage")) {
            return Some(a);
        }
    }
    find(&|n: &str| n.contains("x86_64.pkg.tar.zst") && !n.contains("debug"))
        .or_else(|| find(&|n: &str| n.ends_with(".deb")))
        .or_else(|| find(&|n: &str| n.to_lowercase().ends_with(".appimage")))
}

fn update_info_from_release(release: &Value) -> Result<UpdateInfo, String> {
    let raw_tag = release["tag_name"]
        .as_str()
        .ok_or("GitHub release response missing tag_name")?;
    let tag = raw_tag
        .trim()
        .strip_prefix('v')
        .unwrap_or_else(|| raw_tag.trim())
        .to_string();
    let current = current_version();
    let (asset_name, asset_url, asset_size) = match pick_asset(
        release["assets"]
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or(&[]),
    ) {
        Some((n, u, s)) => (Some(n), Some(u), s),
        None => (None, None, None),
    };
    Ok(UpdateInfo {
        available: is_newer(&tag, &current),
        current,
        latest: tag,
        name: release["name"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        notes: release["body"].as_str().unwrap_or_default().to_string(),
        url: release["html_url"].as_str().unwrap_or_default().to_string(),
        asset_name,
        asset_url,
        asset_size,
    })
}

/// Last successful /releases/latest response + its ETag. Polling
/// with If-None-Match gets 304s back for unchanged releases, and
/// GitHub doesn't count 304s against the rate limit — that's what
/// makes frequent polling (see PlayPage's 30s timer) legal-ish and
/// cheap. When a release changes we get a 200 and react at once,
/// which is the closest thing to a ChildAdded signal a desktop app
/// gets from GitHub: no engine is watching for us, so we watch
/// politely and pounce the millisecond the ETag moves.
fn latest_cache() -> &'static tokio::sync::Mutex<Option<(String, Value)>> {
    static CACHE: std::sync::OnceLock<tokio::sync::Mutex<Option<(String, Value)>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| tokio::sync::Mutex::new(None))
}

fn latest_cache_file(app: &AppHandle) -> std::path::PathBuf {
    crate::paths::cache_dir(app)
        .join("updates")
        .join("latest-release-cache.json")
}

async fn load_persisted_latest(app: &AppHandle) -> Option<(String, Value)> {
    let text = tokio::fs::read_to_string(latest_cache_file(app)).await.ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some((v["etag"].as_str()?.to_string(), v["release"].clone()))
}

async fn fetch_latest(app: &AppHandle) -> Result<Value, String> {
    // Seed the in-memory cache from disk once per process: with the
    // persisted ETag, even the first poll after a restart is a free
    // 304 instead of burning API quota on every launch. (On shared
    // carrier NAT IPs the unauthenticated 60/hr budget is mostly
    // spent by strangers, so free polls are the whole game.)
    if latest_cache().lock().await.is_none() {
        if let Some(pair) = load_persisted_latest(app).await {
            *latest_cache().lock().await = Some(pair);
        }
    }
    let cached_etag = {
        let guard = latest_cache().lock().await;
        guard.as_ref().map(|(e, _)| e.clone())
    };
    let (fresh, etag) =
        http::get_json_conditional(RELEASES_LATEST_URL, cached_etag.as_deref()).await?;
    match fresh {
        Some(v) => {
            if let Some(e) = etag {
                let file = latest_cache_file(app);
                if let Some(dir) = file.parent() {
                    let _ = tokio::fs::create_dir_all(dir).await;
                }
                let _ = tokio::fs::write(
                    &file,
                    serde_json::json!({ "etag": e, "release": v }).to_string(),
                )
                .await;
                *latest_cache().lock().await = Some((e, v.clone()));
            }
            Ok(v)
        }
        None => {
            let guard = latest_cache().lock().await;
            guard
                .as_ref()
                .map(|(_, v)| v.clone())
                .ok_or_else(|| "304 without a cached release".to_string())
        }
    }
}

/// Check GitHub for a newer Crest Launcher release.
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> Result<UpdateInfo, String> {
    let release = fetch_latest(&app).await?;
    update_info_from_release(&release)
}

fn parse_sums(text: &str, asset_name: &str) -> Option<String> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(hash), Some(name)) = (parts.next(), parts.next()) {
            if name.trim_start_matches('*') == asset_name {
                return Some(hash.to_lowercase());
            }
        }
    }
    None
}

fn find_on_path(prog: &str) -> Option<std::path::PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var).find_map(|d| {
        let p = d.join(prog);
        p.is_file().then_some(p)
    })
}

fn relaunch_self(app: &AppHandle) {
    if let Ok(exe) = std::env::current_exe() {
        // A package upgrade (pacman/apt) replaces the binary on disk, so
        // /proc/self/exe now resolves to "<path> (deleted)". Strip that
        // suffix so we re-exec the freshly installed file — spawning the
        // "(deleted)" path fails, which left the launcher closed with
        // nothing reopening after an Arch/.deb auto-update.
        let raw = exe.to_string_lossy();
        let cleaned = raw.strip_suffix(" (deleted)").unwrap_or(&raw);
        let path = std::path::PathBuf::from(cleaned);
        let args: Vec<String> = std::env::args().skip(1).collect();
        match std::process::Command::new(&path).args(&args).spawn() {
            Ok(_) => {}
            Err(e) => events::log(
                app,
                ConsoleLineKind::Warn,
                &format!(
                    "[Updater] Updated, but could not restart automatically ({e}). Please reopen Crest Launcher."
                ),
            ),
        }
    }
}

/// Try a Polkit GUI-elevated install (`pkexec <argv...>`). This is
/// what makes Arch/.deb updates truly one-click: the desktop shows
/// its normal password prompt instead of us begging the user to
/// open a terminal. Any failure (no pkexec, no auth agent, wrong
/// password, pacman lock) returns false and the caller falls back
/// to telling the user the manual command.
async fn try_pkexec_install(app: &AppHandle, argv: &[String]) -> bool {
    let Some(pkexec) = find_on_path("pkexec") else {
        return false;
    };
    // Warn BEFORE the prompt appears so it never feels like a
    // phishing jump-scare: the dialog is the OS's own Polkit prompt
    // naming the exact install command, and Crest never sees the
    // password — cancelling it just falls back to manual install.
    events::log(
        app,
        ConsoleLineKind::Warn,
        &format!(
            "[Updater] Installing via your system's admin prompt (pkexec {}). Approve only if that prompt shows this install — cancelling is safe and falls back to a manual command.",
            argv.join(" ")
        ),
    );
    matches!(
        tokio::process::Command::new(pkexec).args(argv).status().await,
        Ok(s) if s.success()
    )
}

/// Find the download URL for `SHA256SUMS.txt` in a GitHub release payload.
fn find_sums_url(release: &Value) -> Option<String> {
    release["assets"].as_array().and_then(|arr| {
        arr.iter()
            .find(|a| a["name"].as_str() == Some("SHA256SUMS.txt"))
            .and_then(|a| a["browser_download_url"].as_str())
            .map(str::to_string)
    })
}

/// Strictly verify an update asset's SHA-256 against `SHA256SUMS.txt`.
/// Fails if the checksum file is missing, unreadable, omits the asset, or disagrees.
fn verify_asset_checksum(
    sums_text: Result<&str, &str>,
    asset_name: &str,
    actual_sha256: &str,
) -> Result<(), String> {
    let text = sums_text.map_err(|e| {
        format!("Update aborted: failed to download SHA256SUMS.txt ({e}). Unverified download deleted.")
    })?;
    let expected = parse_sums(text, asset_name).ok_or_else(|| {
        format!("Update aborted: SHA256SUMS.txt has no entry for {asset_name}. Unverified download deleted.")
    })?;
    if actual_sha256 != expected {
        return Err(format!(
            "Update aborted: checksum mismatch for {asset_name} (expected {expected}, got {actual_sha256}). Unverified download deleted."
        ));
    }
    Ok(())
}

/// Delete an unverified update download on disk and log the failure clearly.
async fn abort_unverified(app: &AppHandle, dest: &Path, msg: String) -> Result<String, String> {
    let _ = tokio::fs::remove_file(dest).await;
    events::log(app, ConsoleLineKind::Error, &format!("[Updater] {msg}"));
    Err(msg)
}

/// Download the latest release asset, strictly verify its SHA-256 against the
/// release's SHA256SUMS.txt, install it as far as the platform allows, and
/// return a human-readable outcome.
#[tauri::command]
pub async fn apply_update(app: AppHandle) -> Result<String, String> {
    let release = fetch_latest(&app).await?;
    let info = update_info_from_release(&release)?;
    if !info.available {
        return Ok(format!("You're up to date (Crest Launcher {}).", info.current));
    }
    // Forced updates still NEVER stomp on a live game session: the
    // launcher exiting mid-game to self-replace would orphan the
    // process and kill its stdout/stderr plumbing. The frontend
    // re-arms this as soon as the game closes.
    if crate::launch::is_game_running().await {
        return Err(GAME_RUNNING_DEFERRED.to_string());
    }
    let (asset_name, asset_url, asset_size) =
        match (info.asset_name, info.asset_url, info.asset_size) {
            (Some(n), Some(u), s) => (n, u, s),
        _ => {
            return Ok(format!(
                "Version {} is available, but no installer for this system. Details: {}",
                info.latest, info.url
            ))
        }
    };
    let safe_name = Path::new(&asset_name)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or("Invalid asset name")?;
    let dir = crate::paths::cache_dir(&app).join("updates");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    let dest = dir.join(&safe_name);

    events::log(
        &app,
        ConsoleLineKind::Info,
        &format!("[Updater] Downloading Crest Launcher {} ({safe_name})...", info.latest),
    );
    events::update_progress(&app, "Downloading update…", 0);
    let h = app.clone();
    http::download_file(&asset_url, &dest, None, asset_size, &move |done, total| {
        let p = done.saturating_mul(90) / total.max(1);
        events::progress(&h, p as u8, "");
        events::update_progress(&h, "Downloading update…", p as u8);
    })
    .await
    .map_err(|e| format!("Update download failed: {e}"))?;

    // Strictly verify against SHA256SUMS.txt — refuse to install without a match.
    let Some(sums_url) = find_sums_url(&release) else {
        return abort_unverified(
            &app,
            &dest,
            "Update aborted: release is missing SHA256SUMS.txt. Unverified download deleted.".to_string(),
        )
        .await;
    };
    events::update_progress(&app, "Verifying update…", 92);
    let sums_text = match http::get_text(&sums_url).await {
        Ok(t) => t,
        Err(e) => {
            return abort_unverified(
                &app,
                &dest,
                format!("Update aborted: failed to download SHA256SUMS.txt ({e}). Unverified download deleted."),
            )
            .await;
        }
    };
    let actual = match sha256_file(&dest).await {
        Ok(h) => h,
        Err(e) => {
            return abort_unverified(
                &app,
                &dest,
                format!("Update aborted: failed to compute SHA-256 ({e}). Unverified download deleted."),
            )
            .await;
        }
    };
    if let Err(msg) = verify_asset_checksum(Ok(&sums_text), &safe_name, &actual) {
        return abort_unverified(&app, &dest, msg).await;
    }
    events::log(
        &app,
        ConsoleLineKind::Ok,
        "[Updater] Checksum verified.",
    );

    // Second guard at the point of no return: the user may have hit
    // Launch while the download was crawling. The completed download
    // stays cached (size-verified fast path on the next attempt).
    if crate::launch::is_game_running().await {
        return Err(GAME_RUNNING_DEFERRED.to_string());
    }

    let lower = safe_name.to_lowercase();
    if lower.ends_with("-setup.exe") {
        events::update_progress(&app, "Running installer…", 96);
        std::process::Command::new(&dest)
            .spawn()
            .map_err(|e| format!("Failed to launch installer: {e}"))?;
        events::log(
            &app,
            ConsoleLineKind::Ok,
            "[Updater] Installer launched — Crest Launcher will close.",
        );
        app.exit(0);
    }
    if lower.ends_with(".appimage") {
        events::update_progress(&app, "Installing update…", 96);
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut tmp_os = exe.as_os_str().to_owned();
        tmp_os.push(".tmp");
        let tmp = std::path::PathBuf::from(tmp_os);
        tokio::fs::copy(&dest, &tmp)
            .await
            .map_err(|e| format!("Failed to stage update: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).await;
        }
        tokio::fs::rename(&tmp, &exe)
            .await
            .map_err(|e| format!("Failed to replace AppImage: {e}"))?;
        let args: Vec<String> = std::env::args().skip(1).collect();
        std::process::Command::new(&exe)
            .args(&args)
            .spawn()
            .map_err(|e| format!("Failed to relaunch: {e}"))?;
        events::log(&app, ConsoleLineKind::Ok, "[Updater] Updated — restarting…");
        app.exit(0);
    }
    if lower.ends_with(".dmg") {
        std::process::Command::new("open")
            .arg(&dest)
            .spawn()
            .map_err(|e| format!("Failed to open disk image: {e}"))?;
        return Ok(format!(
            "Downloaded to {}. Open it and drag Crest Launcher into Applications.",
            dest.display()
        ));
    }
    if lower.ends_with(".pkg.tar.zst") {
        // Arch: try the Polkit GUI prompt first (one-click truly
        // automatic); fall back to the manual command if pkexec or
        // an auth agent isn't available.
        let dest_str = dest.to_string_lossy().to_string();
        let argv: Vec<String> = ["pacman", "-U", "--noconfirm", dest_str.as_str()]
            .iter()
            .map(|s| s.to_string())
            .collect();
        if try_pkexec_install(&app, &argv).await {
            events::log(
                &app,
                ConsoleLineKind::Ok,
                "[Updater] Updated via pacman — restarting…",
            );
            relaunch_self(&app);
            app.exit(0);
        }
        return Ok(format!(
            "Downloaded to {}. Install it with: sudo pacman -U {}",
            dest.display(),
            dest.display()
        ));
    }
    if lower.ends_with(".deb") {
        let dest_str = dest.to_string_lossy().to_string();
        let argv: Vec<String> = ["apt-get", "install", "-y", dest_str.as_str()]
            .iter()
            .map(|s| s.to_string())
            .collect();
        if try_pkexec_install(&app, &argv).await {
            events::log(
                &app,
                ConsoleLineKind::Ok,
                "[Updater] Updated via apt — restarting…",
            );
            relaunch_self(&app);
            app.exit(0);
        }
        return Ok(format!(
            "Downloaded to {}. Install it with: sudo apt install {}",
            dest.display(),
            dest.display()
        ));
    }
    Ok(format!(
        "Downloaded Crest Launcher {} to {}",
        info.latest,
        dest.display()
    ))
}

// ---------------- SHA-256 (self-contained, no extra dependency) ----------------

const SHA256_H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];
const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: SHA256_H0,
            buf: [0u8; 64],
            buf_len: 0,
            total: 0,
        }
    }

    fn compress(state: &mut [u32; 8], block: &[u8]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h) =
            (state[0], state[1], state[2], state[3], state[4], state[5], state[6], state[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.state, &block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let (block, rest) = data.split_at(64);
            Self::compress(&mut self.state, block);
            data = rest;
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let bit_len = self.total.wrapping_mul(8);
        let mut pad = vec![0x80u8];
        while (self.buf_len + pad.len()) % 64 != 56 {
            pad.push(0);
        }
        self.update(&pad);
        self.update(&bit_len.to_be_bytes());
        self.state.iter().map(|w| format!("{w:08x}")).collect()
    }
}

async fn sha256_file(path: &Path) -> Result<String, String> {
    use tokio::io::AsyncReadExt;
    let mut f = tokio::fs::File::open(path)
        .await
        .map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 262144];
    loop {
        let n = f.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize_hex())
}

#[cfg(test)]
mod tests {
    use super::{compare_versions, find_sums_url, is_newer, parse_sums, verify_asset_checksum, Sha256};
    use std::cmp::Ordering;

    fn digest(data: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(data);
        h.finalize_hex()
    }

    #[test]
    fn sha256_vectors() {
        assert_eq!(
            digest(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let long = vec![b'a'; 1_000_000];
        assert_eq!(
            digest(&long),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn version_ordering() {
        assert!(is_newer("1.0.0-alpha.10", "1.0.0-alpha.9"));
        assert!(is_newer("1.0.0-alpha.11", "1.0.0-alpha.10"));
        assert!(!is_newer("1.0.0-alpha.9", "1.0.0-alpha.10"));
        assert!(!is_newer("v1.0.0-alpha.10", "1.0.0-alpha.10"));
        assert!(is_newer("1.0.0", "1.0.0-alpha.11"));
        assert!(is_newer("1.0.0-beta.1", "1.0.0-alpha.99"));
        assert_eq!(
            compare_versions("26.4", "26.4.0"),
            Ordering::Equal
        );
        assert_eq!(
            compare_versions("1.0.0-alpha.9", "1.0.0-alpha.10"),
            Ordering::Less
        );
    }

    #[test]
    fn sums_parsing() {
        let text = "abc123  Crest-Launcher_1.0.0_x64-setup.exe\ndef456 *crest-launcher-1.0.0_x86_64.pkg.tar.zst\n";
        assert_eq!(
            parse_sums(text, "crest-launcher-1.0.0_x86_64.pkg.tar.zst").as_deref(),
            Some("def456")
        );
        assert_eq!(parse_sums(text, "missing.dmg"), None);
    }

    #[test]
    fn find_sums_url_handles_present_and_missing() {
        let with_sums = serde_json::json!({
            "assets": [
                { "name": "app.AppImage", "browser_download_url": "https://example/app.AppImage" },
                { "name": "SHA256SUMS.txt", "browser_download_url": "https://example/SHA256SUMS.txt" }
            ]
        });
        assert_eq!(
            find_sums_url(&with_sums).as_deref(),
            Some("https://example/SHA256SUMS.txt")
        );
        let without_sums = serde_json::json!({
            "assets": [
                { "name": "app.AppImage", "browser_download_url": "https://example/app.AppImage" }
            ]
        });
        assert_eq!(find_sums_url(&without_sums), None);
    }

    #[test]
    fn verify_asset_checksum_rejects_unverified_states() {
        let asset = "crest-launcher.AppImage";
        let expected = digest(b"legit-binary");
        let sums = format!("{expected}  {asset}\n");

        // Download failure
        let err = verify_asset_checksum(Err("network timeout"), asset, &expected).unwrap_err();
        assert!(err.contains("failed to download SHA256SUMS.txt"));

        // Missing entry
        let err = verify_asset_checksum(Ok("deadbeef  other-file.dmg\n"), asset, &expected).unwrap_err();
        assert!(err.contains("has no entry"));

        // Mismatch
        let wrong = digest(b"tampered-binary");
        let err = verify_asset_checksum(Ok(&sums), asset, &wrong).unwrap_err();
        assert!(err.contains("checksum mismatch"));

        // Valid match
        assert!(verify_asset_checksum(Ok(&sums), asset, &expected).is_ok());
    }
}
