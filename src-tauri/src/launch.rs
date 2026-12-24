//! Launching the game: JVM args, classpath, auth, and streaming the child
//! process stdout/stderr into the launcher console as [GAME] lines.

use crate::events::{self, ConsoleLineKind};
use crate::paths;
use crate::state::{self, Settings};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::Mutex;
use tauri::AppHandle;

/// The running game child process (if any).
static GAME: std::sync::OnceLock<Mutex<Option<GameHandle>>> = std::sync::OnceLock::new();

/// Atomic flag preventing concurrent launches.
static LAUNCH_IN_PROGRESS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// RAII guard for `LAUNCH_IN_PROGRESS`; releases on success, error, cancel, or unwind.
struct LaunchGuard;

impl LaunchGuard {
    fn try_acquire() -> Option<Self> {
        use std::sync::atomic::Ordering;
        LAUNCH_IN_PROGRESS
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for LaunchGuard {
    fn drop(&mut self) {
        LAUNCH_IN_PROGRESS.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

struct GameHandle {
    child: Arc<tokio::sync::Mutex<tokio::process::Child>>,
    started: chrono::DateTime<chrono::Local>,
    version: String,
    loader_label: String,
}

/// Resolve the java executable: settings override > JAVA_HOME > `java` on PATH.
pub fn find_java(settings: &Settings) -> Result<String, String> {
    let choice = settings.java.trim();
    if !choice.is_empty() && choice != "Auto Detect" && !choice.starts_with("Auto Detect") {
        // Explicit major label from Settings ("Java 21" / "21"): find a real
        // binary for it instead of treating the label as a command name.
        if let Some(m) = requested_java_major(choice) {
            if let Some(found) = find_java_for_major(m) {
                return Ok(found);
            }
            return Err(format!(
                "Java {m} was not found. Install Java {m} or choose Auto Detect in Settings > Java & Runtime."
            ));
        }
        // A specific java binary or JAVA version label; try as path first.
        let expanded = if choice.contains('/') || choice.contains('\\') {
            shellexpand_home(&settings, choice)
        } else {
            choice.to_string()
        };
        if std::path::Path::new(&expanded).exists() {
            return Ok(expanded);
        }
        // Treat as a command name and hope it's on PATH.
        return Ok(expanded);
    }
    if let Ok(jh) = std::env::var("JAVA_HOME") {
        let cand = std::path::Path::new(&jh).join("bin").join("java");
        if cand.exists() {
            return Ok(cand.to_string_lossy().to_string());
        }
    }
    // `java` on PATH?
    if java_major("java").is_some() || which_java().is_some() {
        return Ok("java".into());
    }
    Err("No Java runtime found. Install Java 21 (or set it in Settings > Java & Runtime).".into())
}

/// "21" / "Java 21" / "java21" -> Some(21); anything else -> None.
fn requested_java_major(choice: &str) -> Option<u32> {
    let t = choice.trim();
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
        return t.parse().ok();
    }
    let lower = t.to_lowercase();
    let rest = lower.strip_prefix("java ")?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

fn java_candidates() -> Vec<std::path::PathBuf> {
    let exe = if cfg!(target_os = "windows") { "java.exe" } else { "java" };
    let mut roots: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(jh) = std::env::var("JAVA_HOME") {
        roots.push(std::path::PathBuf::from(jh));
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".sdkman/candidates/java"));
        roots.push(home.join(".local/share/mise/installs/java"));
        roots.push(home.join(".asdf/installs/java"));
    }
    for r in ["/usr/lib/jvm", "/usr/lib64/jvm", "/opt/java", "/opt/jdk", "/Library/Java/JavaVirtualMachines"] {
        roots.push(std::path::PathBuf::from(r));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        for sub in ["Java", "Eclipse Adoptium", "Microsoft", "Amazon Corretto"] {
            roots.push(std::path::PathBuf::from(&pf).join(sub));
        }
    }
    let mut out = Vec::new();
    for root in roots {
        let direct = root.join("bin").join(exe);
        if direct.exists() {
            out.push(direct);
        }
        if let Ok(rd) = std::fs::read_dir(&root) {
            for entry in rd.flatten() {
                let d = entry.path();
                for cand in [d.join("bin").join(exe), d.join("Contents/Home/bin").join(exe)] {
                    if cand.exists() {
                        out.push(cand);
                    }
                }
            }
        }
    }
    out
}

fn find_java_for_major(major: u32) -> Option<String> {
    for cand in java_candidates() {
        let s = cand.to_string_lossy().into_owned();
        if java_major(&s) == Some(major) {
            return Some(s);
        }
    }
    if java_major("java") == Some(major) {
        return Some("java".into());
    }
    None
}

fn which_java() -> Option<String> {
    let out = std::process::Command::new("bash")
        .arg("-lc")
        .arg("command -v java")
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

fn shellexpand_home(_s: &Settings, p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(rest).to_string_lossy().to_string();
        }
    }
    p.to_string()
}

/// Parse "21" / "Java 21" / "/usr/lib/jvm/.../bin/java" into a major version
/// number for legacy-version compatibility warnings.
pub fn java_major(java: &str) -> Option<u32> {
    let probe = std::process::Command::new(java)
        .arg("-version")
        .output()
        .ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&probe.stdout),
        String::from_utf8_lossy(&probe.stderr)
    );
    // version "21.0.2" etc
    let re = regex::Regex::new(r#"version "(\d+)"#).ok()?;
    let caps = re.captures(&text)?;
    caps.get(1)?.as_str().parse().ok()
}

fn java_exe_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    }
}

/// Java major to download when a version JSON pins none (pre-1.17
/// versions predate javaVersion metadata and need Java 8).
fn default_major_for(version_id: &str, required: Option<u32>) -> u32 {
    if let Some(m) = required {
        return m;
    }
    let mut parts = version_id.split('.');
    let major: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(1);
    let minor_digits: String = parts
        .next()
        .unwrap_or("")
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let minor: u32 = minor_digits.parse().unwrap_or(0);
    match (major, minor) {
        (1, m) if m < 17 => 8,
        (1, 17) => 16,
        _ => 21,
    }
}

fn adoptium_platform() -> (&'static str, &'static str) {
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "mac",
        _ => "linux",
    };
    let arch: &'static str = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        "x86" => "x86",
        "arm" => "arm",
        other => other,
    };
    (os, arch)
}

/// Runtimes extracted before tar modes were preserved land with a
/// non-executable `java` binary; repair the bit in place.
fn ensure_executable(path: &str) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = std::fs::metadata(path) {
            let mode = m.permissions().mode();
            if mode & 0o111 == 0 {
                let _ = std::fs::set_permissions(
                    path,
                    std::fs::Permissions::from_mode(mode | 0o755),
                );
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

fn find_runtime_java(app: &AppHandle, major: u32) -> Option<String> {
    let root = paths::crest_root(app)
        .join("runtimes")
        .join(format!("java-{major}"));
    let exe = java_exe_name();
    let direct = root.join("bin").join(exe);
    if direct.exists() {
        let s = direct.to_string_lossy().into_owned();
        ensure_executable(&s);
        return Some(s);
    }
    if let Ok(rd) = std::fs::read_dir(&root) {
        for entry in rd.flatten() {
            for cand in [
                entry.path().join("bin").join(exe),
                entry.path().join("Contents/Home/bin").join(exe),
            ] {
                if cand.exists() {
                    let s = cand.to_string_lossy().into_owned();
                    ensure_executable(&s);
                    return Some(s);
                }
            }
        }
    }
    None
}

fn tar_cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn tar_octal(bytes: &[u8]) -> usize {
    let s = String::from_utf8_lossy(bytes);
    let t = s.trim_matches(|c| c == '\0' || c == ' ');
    usize::from_str_radix(t, 8).unwrap_or(0)
}

fn sanitize_rel(path: &str) -> Option<std::path::PathBuf> {
    let rel: std::path::PathBuf = std::path::Path::new(path)
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_os_string()),
            _ => None,
        })
        .collect();
    if rel.as_os_str().is_empty() {
        None
    } else {
        Some(rel)
    }
}

/// Minimal streaming tar.gz extractor (ustar + GNU long names) for the
/// Adoptium JRE archives. Path-traversal safe like extract_jar.
fn extract_tar_gz(archive: &std::path::Path, dest: &std::path::Path) -> Result<usize, String> {
    use std::io::Read;
    let file = std::fs::File::open(archive)
        .map_err(|e| format!("Failed to open {}: {e}", archive.display()))?;
    let mut gz = flate2::read::GzDecoder::new(file);
    let mut written = 0usize;
    let mut long_name: Option<String> = None;
    loop {
        let mut header = [0u8; 512];
        match gz.read_exact(&mut header) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => {
                return Err(format!(
                    "Failed to read tar archive {}: {e}",
                    archive.display()
                ))
            }
        }
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let mut name = tar_cstr(&header[0..100]);
        let prefix = tar_cstr(&header[345..500]);
        if !prefix.is_empty() {
            name = format!("{prefix}/{name}");
        }
        if let Some(ln) = long_name.take() {
            name = ln;
        }
        let size = tar_octal(&header[124..136]);
        let typeflag = header[156];
        let padded = ((size + 511) / 512) * 512;
        let mut remaining = padded;
        match typeflag {
            b'L' => {
                let mut buf = vec![0u8; size];
                gz.read_exact(&mut buf)
                    .map_err(|e| format!("Failed to read tar long name in {}: {e}", archive.display()))?;
                long_name = Some(tar_cstr(&buf));
                remaining -= size;
            }
            b'5' => {
                if let Some(rel) = sanitize_rel(&name) {
                    let _ = std::fs::create_dir_all(dest.join(rel));
                }
            }
            b'0' | 0 => {
                if let Some(rel) = sanitize_rel(&name) {
                    if !name.ends_with('/') {
                        let out = dest.join(&rel);
                        if let Some(parent) = out.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let mut f = std::fs::File::create(&out).map_err(|e| {
                            format!("Failed to create {}: {e}", out.display())
                        })?;
                        let mut limited = gz.by_ref().take(size as u64);
                        std::io::copy(&mut limited, &mut f).map_err(|e| {
                            format!("Failed to extract {}: {e}", out.display())
                        })?;
                        // Preserve the tar mode (bin/java needs +x;
                        // a plain File::create would leave 0644 and
                        // the runtime would fail with EACCES).
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            let mode = tar_octal(&header[100..108]);
                            if mode != 0 {
                                let _ = std::fs::set_permissions(
                                    &out,
                                    std::fs::Permissions::from_mode(mode as u32 & 0o777),
                                );
                            }
                        }
                        written += 1;
                        remaining -= size;
                    }
                }
            }
            _ => {}
        }
        if remaining > 0 {
            let mut sink = std::io::sink();
            std::io::copy(&mut gz.by_ref().take(remaining as u64), &mut sink)
                .map_err(|e| format!("Failed to skip tar data in {}: {e}", archive.display()))?;
        }
    }
    Ok(written)
}

async fn download_java_runtime(app: &AppHandle, major: u32) -> Result<String, String> {
    let (os, arch) = adoptium_platform();
    let api_url = format!(
        "https://api.adoptium.net/v3/assets/feature_releases/{major}/ga?architecture={arch}&heap_size=normal&image_type=jre&jvm_impl=hotspot&os={os}&project=jdk&vendor=eclipse"
    );
    events::log(
        app,
        ConsoleLineKind::Info,
        &format!("[Crest Launcher] Downloading Java {major} runtime ({os}/{arch}) from Adoptium..."),
    );
    let data = crate::http::get_json(&api_url)
        .await
        .map_err(|e| format!("Failed to query Adoptium for Java {major}: {e}"))?;
    let pkg = data
        .as_array()
        .and_then(|a| a.first())
        .and_then(|r| r["binaries"].as_array())
        .and_then(|b| b.first())
        .map(|b| &b["package"])
        .filter(|p| p["link"].as_str().is_some())
        .ok_or_else(|| format!("No Java {major} JRE download found for {os}/{arch}"))?;
    let link = pkg["link"].as_str().unwrap().to_string();
    let name = pkg["name"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("java-{major}-jre.tar.gz"));
    let size = pkg["size"].as_u64();
    let cache_dir = paths::cache_dir(app).join("runtimes");
    tokio::fs::create_dir_all(&cache_dir)
        .await
        .map_err(|e| format!("Failed to create {}: {e}", cache_dir.display()))?;
    let archive = cache_dir.join(&name);
    let h = app.clone();
    let dl = crate::versions::await_install_cancellable(crate::http::download_file(
        &link,
        &archive,
        None,
        size,
        &move |done, total| {
            events::progress(&h, (50 + done.saturating_mul(49) / total.max(1)) as u8, "");
        },
    ))
    .await;
    match dl {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(format!("Failed to download Java {major} runtime: {e}")),
        Err(e) => return Err(e),
    }
    let dest = paths::crest_root(app)
        .join("runtimes")
        .join(format!("java-{major}"));
    tokio::fs::create_dir_all(&dest)
        .await
        .map_err(|e| format!("Failed to create {}: {e}", dest.display()))?;
    if name.ends_with(".zip") {
        crate::versions::extract_jar(&archive, &dest)?;
    } else {
        extract_tar_gz(&archive, &dest)?;
    }
    let java = find_runtime_java(app, major)
        .ok_or_else(|| format!("Downloaded Java {major} runtime did not contain a java binary"))?;
    events::log(
        app,
        ConsoleLineKind::Ok,
        &format!("[Crest Launcher] Java {major} runtime ready: {java}"),
    );
    Ok(java)
}

/// Resolve a Java binary for this launch: user's setting/JAVA_HOME/PATH
/// first (an explicit Settings choice always wins), then a previously
/// downloaded runtime, then system installs for the required major —
/// and finally auto-download Temurin JRE for that major.
async fn ensure_java(
    app: &AppHandle,
    settings: &Settings,
    required: Option<u32>,
    version_id: &str,
) -> Result<String, String> {
    let need = default_major_for(version_id, required);
    let choice = settings.java.trim();
    let explicit = !choice.is_empty() && !choice.starts_with("Auto Detect");
    if let Ok(found) = find_java(settings) {
        if explicit {
            return Ok(found);
        }
        match java_major(&found) {
            Some(m) if m >= need => return Ok(found),
            Some(m) => events::log(
                app,
                ConsoleLineKind::Warn,
                &format!("[Crest Launcher] Java {m} is too old for {version_id} (needs Java {need}) — downloading Java {need} runtime..."),
            ),
            None => {
                if required.is_none() {
                    return Ok(found);
                }
                events::log(
                    app,
                    ConsoleLineKind::Warn,
                    &format!("[Crest Launcher] Could not determine Java version of {found} — downloading Java {need} runtime..."),
                );
            }
        }
    }
    if let Some(p) = find_runtime_java(app, need) {
        return Ok(p);
    }
    if let Some(p) = find_java_for_major(need) {
        events::log(
            app,
            ConsoleLineKind::Info,
            &format!("[Crest Launcher] Java {need} found at {p}"),
        );
        return Ok(p);
    }
    events::status(app, &format!("Downloading Java {need} runtime…"));
    download_java_runtime(app, need).await
}

/// Is a game currently running? Async helper for in-runtime callers (the
/// smoke test): never use `blocking_lock()` there — Tokio panics with
/// "Cannot block the current thread from within a runtime".
pub(crate) async fn is_game_running() -> bool {
    let lock = GAME.get_or_init(|| Mutex::new(None));
    let inner = {
        let guard = lock.lock().await;
        let Some(g) = guard.as_ref() else {
            return false;
        };
        g.child.clone()
    };
    let mut child = inner.lock().await;
    matches!(child.try_wait(), Ok(None))
}

/// Is a game currently running?
#[tauri::command]
pub async fn game_running() -> bool {
    is_game_running().await
}

/// (details, state, started_unix) for Discord presence, if running.
pub(crate) async fn current_game_info() -> Option<(String, String, i64)> {
    let lock = GAME.get_or_init(|| Mutex::new(None));
    let guard = lock.lock().await;
    guard.as_ref().map(|g| {
        (
            format!("Minecraft {}", g.version),
            g.loader_label.clone(),
            g.started.timestamp(),
        )
    })
}

/// Kill the running game.
#[tauri::command]
pub async fn kill_game() -> Result<bool, String> {
    let lock = GAME.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().await;
    if let Some(g) = guard.as_mut() {
        let inner = g.child.clone();
        drop(guard);
        let _ = inner.lock().await.start_kill();
        // Do NOT clear GAME here: the exit watcher below is what clears
        // it and emits "ready". Nulling it first makes the watcher return
        // early, leaving the UI stuck on "running" after a manual kill.
        Ok(true)
    } else {
        Ok(false)
    }
}

/// The launch entry point. Wraps the real work so failures always reset
/// the UI launch state instead of leaving it stuck on "working".
#[tauri::command]
pub async fn launch_game(
    app: AppHandle,
    version_id: String,
    loader: Option<String>,
    addon: Option<String>,
) -> Result<serde_json::Value, String> {
    if state::State::global().accounts.read().await.is_empty() {
        return Err("Create an account first, then you can launch Minecraft.".into());
    }
    // Atomically refuse concurrent launches without touching UI state or
    // cancelling the active launch.
    let Some(_guard) = LaunchGuard::try_acquire() else {
        return Err("A launch is already in progress.".into());
    };
    if is_game_running().await {
        return Err("Minecraft is already running.".into());
    }
    let handle = app.clone();
    // Cancellation stays armed for the whole launch (version
    // install, Java runtime, loader resolution/downloads), not
    // just while install_version runs.
    crate::versions::begin_cancellable_op();
    events::state(&handle, "working");
    events::log(&handle, ConsoleLineKind::Info, &format!("[Crest Launcher] Preparing to launch {version_id}..."));
    let result = match launch_game_inner(handle.clone(), version_id.clone(), loader, addon).await {
        Ok(v) => Ok(v),
        Err(e) if e == crate::versions::INSTALL_CANCELLED => {
            // User cancelled: reset quietly without an error toast.
            events::log(&handle, ConsoleLineKind::Warn, "[Crest Launcher] Download cancelled");
            events::state(&handle, "ready");
            Err(e)
        }
        Err(e) => {
            events::log(&handle, ConsoleLineKind::Error, &format!("[Crest Launcher] Launch failed: {e}"));
            events::state(&handle, "error");
            Err(e)
        }
    };
    crate::versions::end_cancellable_op();
    result
}

// ---- offline applied-skin resource pack (singleplayer) ----

/// Leading numeric (major, minor, patch) of a version id. Parsing
/// stops at the first non-numeric component (snapshot suffixes like
/// `_pre1` or `25w20a` simply yield what came before them).
fn version_tuple(version_id: &str) -> (u32, u32, u32) {
    let core = version_id.split('-').next().unwrap_or("");
    let mut nums = [0u32; 3];
    let mut i = 0;
    for part in core.split('.') {
        match part.parse::<u32>() {
            Ok(n) if i < 3 => {
                nums[i] = n;
                i += 1;
            }
            _ => break,
        }
    }
    (nums[0], nums[1], nums[2])
}

/// pack.mcmeta contents for a Minecraft version. Before 1.21.9 the
/// pack declares a single `pack_format`; from 1.21.9 the schema is
/// `min_format`/`max_format` as [major, minor] pairs. Unknown future
/// versions get a wide-open range so the pack stays compatible.
fn pack_meta(version_id: &str) -> String {
    let (major, minor, patch) = version_tuple(version_id);
    let desc = "\"description\":\"Crest Launcher applied skin\"";
    if (major, minor, patch) >= (1, 21, 9) {
        // Vanilla's own 26.4 pack.mcmeta declares plain-integer
        // min/max formats. Known exact values per release; unknown
        // future versions get a wide-open range so they stay loaded.
        let (lo, hi) = match (major, minor, patch) {
            (1, 21, 9..=10) => (69, 69),
            (1, 21, 11) => (75, 75),
            (26, 1, _) => (84, 84),
            (26, 2, _) => (88, 88),
            (26, 3, _) => (97, 97), // 26.3 = resource format 97.1
            (26, 4, _) => (104, 104),
            // Unknown future release. The floor must stay >= 65: a range
            // that reaches below the pre-1.21.9 resource format (65) also
            // REQUIRES pack_format + supported_formats, and without them
            // the game rejects the pack outright — which is exactly why
            // 26.3 (previously falling through to a 0..9999 range) showed
            // no skin while 26.4 worked.
            _ => (69, 9999),
        };
        format!("{{\"pack\":{{\"min_format\":{lo},\"max_format\":{hi},{desc}}}}}")
    } else {
        let format = match (major, minor) {
            (1, 0..=8) => 1, // pre-1.8 packs predate pack_format; best effort
            (1, 9..=10) => 2,
            (1, 11..=12) => 3,
            (1, 13..=14) => 4,
            (1, 15) => 5,
            (1, 16) => if patch <= 1 { 5 } else { 6 },
            (1, 17) => 7,
            (1, 18) => 8,
            (1, 19) => match patch { 3 => 12, 4 => 13, _ => 9 },
            (1, 20) => match patch { 0 | 1 => 15, 2 => 18, 5 | 6 => 32, _ => 22 },
            (1, 21) => match patch {
                0 | 1 => 34,
                2 | 3 => 42,
                4 => 46,
                5 => 55,
                6 => 63,
                _ => 64,
            },
            _ => 34,
        };
        format!("{{\"pack\":{{\"pack_format\":{format},{desc}}}}}")
    }
}

/// Java `UUID.hashCode()` for a dashed UUID string.
fn java_uuid_hash(uuid: &str) -> i32 {
    let hex: String = uuid.chars().filter(|c| *c != '-').collect();
    let Ok(v) = u128::from_str_radix(&hex, 16) else {
        return 0;
    };
    let most = (v >> 64) as u64;
    let least = v as u64;
    ((most ^ (most >> 32) ^ least ^ (least >> 32)) as u32) as i32
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

/// Minimal stored (uncompressed) ZIP writer — enough for a resource
/// pack with a handful of small files.
fn zip_stored(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let dos_date: u16 = ((2024u16 - 1980) << 9) | (1 << 5) | 1;
    for (name, data) in entries {
        let crc = crc32(data);
        let offset = out.len() as u32;
        let size = data.len() as u32;
        out.extend_from_slice(&0x04034b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x02014b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method
        central.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central.extend_from_slice(&dos_date.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x06054b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Seed fast graphics defaults into a fresh instance's options.txt.
/// Only when the file is completely absent — quietly rewriting a
/// user's own options behind their back would be an excellent way
/// to get yelled at. Missing keys keep vanilla defaults in-game.
/// Values mirror the aggressive Lunar-style defaults: low render/
/// simulation distance, fast graphics, no smooth lighting, no entity
/// shadows, minimal particles, biome blend off, VSync off.
async fn seed_fast_options(game_dir: &std::path::Path, handle: &AppHandle) {
    let options = game_dir.join("options.txt");
    if options.exists() {
        return;
    }
    const BODY: &str =
        "enableVsync:false\nmaxFramerate:260\ngraphicsMode:0\nrenderDistance:8\nsimulationDistance:6\nparticles:2\nentityDistanceScaling:0.75\nentityShadows:false\nbiomeBlendRadius:0\nao:false\nfullscreen:false\n";
    match tokio::fs::write(&options, BODY).await {
        Ok(()) => events::log(
            handle,
            ConsoleLineKind::Ok,
            "[Crest Launcher] Seeded fast graphics defaults for this instance.",
        ),
        Err(e) => events::log(
            handle,
            ConsoleLineKind::Warn,
            &format!("[Crest Launcher] Could not seed graphics defaults: {e}"),
        ),
    }
}

/// Add or remove the generated pack in options.txt's resourcePacks
/// list (and clear it from incompatibleResourcePacks so the game
/// keeps it enabled). Other lines are preserved verbatim.
async fn set_pack_enabled(options: &std::path::Path, enabled: bool) -> Result<(), String> {
    const ENTRY: &str = "file/crest-skin.zip";
    // Distinguish a missing file (fine — fresh install) from a real
    // read error: never rewrite a file we could not read properly.
    let text = match tokio::fs::read_to_string(options).await {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("cannot read options.txt: {e}")),
    };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut saw_packs = false;
    for line in &mut lines {
        for key in ["resourcePacks:", "incompatibleResourcePacks:"] {
            let rest = match line.strip_prefix(key) {
                Some(r) => r.to_string(),
                None => continue,
            };
            // Unparseable pack list: bail out leaving the file
            // untouched rather than wiping the user's packs.
            let mut packs: Vec<String> = serde_json::from_str(&rest).map_err(|e| {
                format!("options.txt {key} line is not valid JSON ({e}); leaving it alone")
            })?;
            packs.retain(|p| p != ENTRY);
            if key == "resourcePacks:" {
                saw_packs = true;
                if enabled {
                    if !packs.iter().any(|p| p == "vanilla") {
                        packs.insert(0, "vanilla".to_string());
                    }
                    packs.push(ENTRY.to_string());
                }
            }
            *line = format!(
                "{key}{}",
                serde_json::to_string(&packs).unwrap_or_default()
            );
            break;
        }
    }
    if !saw_packs {
        if enabled {
            lines.push(format!("resourcePacks:[\"vanilla\",\"{ENTRY}\"]"));
        } else if text.is_empty() {
            return Ok(()); // nothing to disable; don't create options.txt
        }
    }
    let mut out = lines.join("\n");
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    // Atomic-ish write: temp sibling, then rename over options.txt.
    let tmp = options.with_file_name(format!(
        "options.txt.{}.tmp",
        std::process::id()
    ));
    tokio::fs::write(&tmp, out)
        .await
        .map_err(|e| e.to_string())?;
    tokio::fs::rename(&tmp, options)
        .await
        .map_err(|e| e.to_string())
}

/// Remove the generated pack and disable it (guest/premium launches
/// and offline accounts without an applied skin).
async fn disable_offline_skin_pack(game_dir: &std::path::Path) {
    let options = game_dir.join("options.txt");
    let _ = set_pack_enabled(&options, false).await;
    let _ = tokio::fs::remove_file(game_dir.join("resourcepacks").join("crest-skin.zip"))
        .await;
}

/// For offline accounts with a launcher-applied skin (stored as a
/// data URL): (re)generate `resourcepacks/crest-skin.zip` replacing
/// the default player textures and enable it, so the skin shows in
/// singleplayer. Otherwise remove the pack and disable it.
async fn ensure_offline_skin_pack(
    handle: &AppHandle,
    game_dir: &std::path::Path,
    version_id: &str,
    account: &state::Account,
) -> Result<(), String> {
    let pack_path = game_dir.join("resourcepacks").join("crest-skin.zip");
    let options = game_dir.join("options.txt");
    let mut tex = account
        .skin_url
        .as_deref()
        .and_then(|u| u.strip_prefix("data:image/png;base64,"))
        .and_then(|b| crate::skins::base64_decode(b).ok())
        .filter(|b| b.starts_with(b"\x89PNG"));
    if tex.is_none() {
        // Uploaded custom skins are stored as file:// paths.
        if let Some(p) = account
            .skin_url
            .as_deref()
            .and_then(|u| u.strip_prefix("file://"))
        {
            if let Ok(bytes) = tokio::fs::read(p).await {
                if bytes.starts_with(b"\x89PNG") {
                    tex = Some(bytes);
                }
            }
        }
    }
    if tex.is_none() {
        // Older applied skins are stored as plain texture URLs.
        if let Some(u) = account
            .skin_url
            .as_deref()
            .filter(|u| u.starts_with("http"))
        {
            if let Ok(data) = crate::accounts::skin_texture(u.to_string()).await {
                let decoded = data
                    .strip_prefix("data:image/png;base64,")
                    .and_then(|b| crate::skins::base64_decode(b).ok())
                    .filter(|b| b.starts_with(b"\x89PNG"));
                if decoded.is_some() {
                    tex = decoded;
                    // Normalize to a data URL so later launches skip
                    // the network fetch entirely.
                    let st = state::State::global();
                    let mut accounts = st.accounts.write().await;
                    if let Some(sel) = accounts.iter_mut().find(|x| x.id == account.id) {
                        sel.skin_url = Some(data);
                        let _ = state::save_accounts(handle, &accounts).await;
                    }
                }
            }
        }
    }
    match tex {
        Some(bytes) => {
            tokio::fs::create_dir_all(game_dir.join("resourcepacks"))
                .await
                .map_err(|e| e.to_string())?;
            let meta = pack_meta(version_id);
            // Target only the default-skin variant this account's
            // UUID is assigned, so other profile-less players keep
            // their own looks. ≥1.19.3: floorMod(hash, 18) indexes
            // slim[alex..zuri] then wide[alex..zuri] (verified
            // against the 1.21.5 client jar's static initializer).
            // Older: odd hash -> Alex (slim), even -> Steve.
            let mut entries = vec![("pack.mcmeta".to_string(), meta.into_bytes())];
            let (major, minor, patch) = version_tuple(version_id);
            let hash = java_uuid_hash(&account.uuid);
            if (major, minor, patch) >= (1, 19, 3) {
                const NAMES: [&str; 9] = [
                    "alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri",
                ];
                let idx = hash.rem_euclid(18) as usize;
                let (model, name) = if idx < 9 {
                    ("slim", NAMES[idx])
                } else {
                    ("wide", NAMES[idx - 9])
                };
                entries.push((
                    format!("assets/minecraft/textures/entity/player/{model}/{name}.png"),
                    bytes,
                ));
            } else {
                let slim = hash & 1 != 0;
                // entity/ paths since the 1.6 assets rework (verified
                // in the 1.8.9 jar); mob/ is the pre-1.6 layout.
                let path = match (major, minor, slim) {
                    (_, _, true) if (major, minor) < (1, 6) => {
                        "assets/minecraft/textures/mob/alex.png"
                    }
                    (_, _, true) => "assets/minecraft/textures/entity/alex.png",
                    _ if (major, minor) < (1, 6) => {
                        "assets/minecraft/textures/mob/steve.png"
                    }
                    _ => "assets/minecraft/textures/entity/steve.png",
                };
                entries.push((path.to_string(), bytes));
            }
            tokio::fs::write(&pack_path, zip_stored(&entries))
                .await
                .map_err(|e| e.to_string())?;
            set_pack_enabled(&options, true).await?;
            events::log(
                handle,
                ConsoleLineKind::Ok,
                "[Crest Launcher] Applied skin packed for offline singleplayer.",
            );
        }
        None => {
            disable_offline_skin_pack(game_dir).await;
        }
    }
    Ok(())
}

/// Log substrings that mean the client has created its window / GL context.
/// Vanilla prints "Backend library: LWJGL" for every loader; the others are
/// belt-and-braces for different render paths.
fn client_ready_marker(line: &str) -> bool {
    line.contains("Backend library: LWJGL")
        || line.contains("OpenGL Renderer:")
        || line.contains("Sound engine started")
}

pub(crate) async fn launch_game_inner(
    handle: AppHandle,
    version_id: String,
    loader: Option<String>,
    addon: Option<String>,
) -> Result<serde_json::Value, String> {
    // If the version is not installed yet, install it first.
    let inst_dir = paths::instance_dir(&handle, &version_id);
    let marker = inst_dir.join(".installed");
    if !marker.exists() {
        events::status(&handle, &format!("Installing Minecraft {version_id}…"));
        events::log(&handle, ConsoleLineKind::Info, &format!("[Crest Launcher] {version_id} is not installed yet — installing first. This can take a while."));
        crate::versions::install_version(handle.clone(), version_id.clone()).await?;
    }

    let settings = state::State::global().settings.read().await.clone();

    // ---- account ----
    let accounts = state::State::global().accounts.read().await.clone();
    let selected = accounts.first(); // select_account keeps it at the front
    let is_ms = selected.map_or(false, crate::accounts::is_microsoft);
    let (username, uuid, access_token) = match selected {
        Some(a) if is_ms => {
            // Tokens last about a day, so renew one that is expired or close to it.
            let mut token = crate::tokens::get_tokens(&handle, &a.uuid)
                .0
                .or_else(|| a.ms_access_token.clone())
                .unwrap_or_default();
            let soon = chrono::Utc::now().timestamp() + 600;
            if a.ms_expires_at.map_or(true, |e| e <= soon) {
                match crate::skins::try_refresh(&handle, a).await {
                    Ok(fresh) => token = fresh,
                    Err(e) => events::log(&handle, ConsoleLineKind::Warn, &format!("[Accounts] Sign-in refresh failed: {e}")),
                }
            }
            (a.name.clone(), a.uuid.clone(), token)
        }
        Some(a) => (a.name.clone(), a.uuid.clone(), "0".to_string()),
        None => ("Guest".into(), offline_uuid("Guest"), "0".to_string()),
    };

    if selected.is_some() {
        let token = is_ms.then(|| access_token.clone());
        crate::badge::spawn_register(handle.clone(), username.clone(), uuid.clone(), token);
    }

    // ---- version detail (read first: its javaVersion drives runtime resolution) ----
    let vjson_path = inst_dir.join("version.json");
    let vanilla_detail: Value = tokio::fs::read(&vjson_path)
        .await
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))?;

    // ---- java (auto-downloads the required runtime when none is found) ----
    let required_major = vanilla_detail["javaVersion"]["majorVersion"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok());
    events::status(&handle, "Checking Java…");
    let java = ensure_java(&handle, &settings, required_major, &version_id).await?;
    let major = java_major(&java);
    if let Some(m) = major {
        events::log(&handle, ConsoleLineKind::Info, &format!("[Crest Launcher] Java {m} detected."));
    }

    // ---- modloader (Fabric/Forge/NeoForge; Crest is Fabric-only) ----
    let profile_name = loader
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&settings.selected_loader)
        .to_string();
    let selection = crate::loaders::resolve_selection(
        &profile_name,
        addon
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&settings.selected_addon),
    )?;
    let loader_label = match selection {
        crate::loaders::LoaderKind::Fabric => "Fabric".to_string(),
        crate::loaders::LoaderKind::Forge => "Forge".to_string(),
        crate::loaders::LoaderKind::NeoForge => "NeoForge".to_string(),
        crate::loaders::LoaderKind::None => {
            if profile_name == "Crest" {
                "Crest".to_string()
            } else {
                "Vanilla".to_string()
            }
        }
    };

    // Hard-conflict gate (backend enforcement behind the UI dialog):
    // only confirmed hard conflicts block, and any check failure is
    // logged and skipped so a slow Modrinth never stalls a launch.
    if settings.compat
        && settings.block_conflict
        && selection != crate::loaders::LoaderKind::None
    {
        match crate::mods::preflight_hard_conflicts(&handle, &version_id, selection).await {
            Ok(hard) if !hard.is_empty() => {
                return Err(format!("Mod conflicts block launch: {}", hard.join("; ")));
            }
            Ok(_) => {}
            Err(e) => events::log(
                &handle,
                ConsoleLineKind::Warn,
                &format!("[Crest Launcher] Compatibility check skipped: {e}"),
            ),
        }
    }
    events::status(&handle, &format!("Setting up {loader_label}…"));
    let detail = crate::loaders::apply_loader(&handle, &java, &version_id, &vanilla_detail, selection)
        .await?;

    // Required Java major (modern versions pin one; older ones don't).
    if let Some(required) = detail["javaVersion"]["majorVersion"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
    {
        if let Some(m) = major {
            if m < required {
                return Err(format!(
                    "Minecraft {version_id} needs Java {required}, but Java {m} was selected. Install Java {required} or pick it in Settings > Java & Runtime."
                ));
            }
        }
    }

    // ---- classpath ----
    // NOTE: classpath separator is ':' on Unix / ';' on Windows — NOT
    // std::path::MAIN_SEPARATOR ('/'), which would join every jar into one
    // nonexistent path and the JVM reports the main class as not found.
    let cp_separator = if cfg!(target_os = "windows") { ";" } else { ":" };
    let mut classpath = String::new();
    // client jar
    let client = inst_dir.join(format!("{}.jar", paths::safe_version(&version_id)));
    classpath.push_str(&client.to_string_lossy());
    // libraries from detail
    if let Some(libs) = detail["libraries"].as_array() {
        for lib in libs {
            if !crate::versions::rules_allow(lib.get("rules")) {
                continue;
            }
            if let Some(path) = lib["downloads"]["artifact"]["path"].as_str() {
                let p = paths::library_path(&handle, path);
                classpath.push_str(&format!("{}{}", cp_separator, p.to_string_lossy()));
            }
        }
    }

    // ---- JVM memory ----
    let max_ram_mb = (settings.max_ram * 1024.0) as i64;
    let min_ram_mb = (settings.effective_min_ram() * 1024.0) as i64;
    let mut jvm = vec![
        format!("-Xms{min_ram_mb}M"),
        format!("-Xmx{max_ram_mb}M"),
        "-XX:+UseG1GC".into(),
        "-XX:+ParallelRefProcEnabled".into(),
        "-XX:MaxGCPauseMillis=200".into(),
        "-XX:+UnlockExperimentalVMOptions".into(),
        "-XX:+DisableExplicitGC".into(),
        "-XX:G1NewSizePercent=30".into(),
        "-XX:G1MaxNewSizePercent=40".into(),
        "-XX:G1HeapRegionSize=8M".into(),
        "-XX:G1ReservePercent=20".into(),
        "-XX:G1HeapWastePercent=5".into(),
        "-XX:G1MixedGCCountTarget=4".into(),
        "-XX:InitiatingHeapOccupancyPercent=15".into(),
        "-XX:G1MixedGCLiveThresholdPercent=90".into(),
        "-XX:G1RSetUpdatingPauseTimePercent=5".into(),
        "-XX:SurvivorRatio=32".into(),
        "-XX:+PerfDisableSharedMem".into(),
        "-XX:MaxTenuringThreshold=1".into(),
        "-Dusing.aikar.flags=https://mcflags.emc.gs".into(),
        "-Daikar.new.flags=true".into(),
    ];
    // extra jvm args from settings
    for a in settings.jvm_args.split_whitespace() {
        jvm.push(a.to_string());
    }

    // ---- natives (extract classifier jars if an older install lacks them) ----
    let natives_dir = inst_dir.join("natives");
    match crate::versions::ensure_natives(&handle, &version_id, &detail).await {
        Ok(n) if n > 0 => events::log(
            &handle,
            ConsoleLineKind::Ok,
            &format!("[Crest Launcher] Natives ready ({n} files extracted)"),
        ),
        Ok(_) => {}
        Err(e) => return Err(format!("Native libraries setup failed: {e}")),
    }
    let _ = tokio::fs::create_dir_all(&natives_dir).await;
    jvm.push(format!("-Djava.library.path={}", natives_dir.to_string_lossy()));

    // ---- game args ----
    let asset_id = detail["assetIndex"]["id"].as_str().unwrap_or("legacy").to_string();
    let assets_dir = paths::crest_root(&handle).join("cache").join("assets");
    // The game must run with the per-version instance as its game
    // directory: mods/resourcepacks/saves/shaderpacks are stored
    // under versions/<id>/ (paths::instance_dir and the folder
    // templates), and Fabric/Forge look for mods in
    // <gameDir>/mods. Pointing gameDirectory at the shared root
    // made installed mods invisible in-game ("(Modded)" title with
    // zero mods loaded). A gameDir template containing an explicit
    // {version} placeholder is honoured as-is.
    let game_dir = if settings.game_dir.contains("{version}") {
        expand_game_dir(&settings, &version_id)
    } else {
        inst_dir.clone()
    };
    let _ = tokio::fs::create_dir_all(&game_dir).await;
    seed_fast_options(&game_dir, &handle).await;

    let mut args: Vec<String> = Vec::new();
    // Minecraft>=1.6 style args come from detail["minecraftArguments"] or
    // detail["arguments"]["game"]; entries may be plain strings or
    // rule-gated objects — resolved below once tokens exist.
    let raw_args: Vec<Value> = detail["arguments"]["game"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            detail["minecraftArguments"]
                .as_str()
                .unwrap_or_default()
                .split_whitespace()
                .map(|s| Value::String(s.to_string()))
                .collect()
        });

    let mut tokens: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    tokens.insert("auth_player_name".into(), username.clone());
    tokens.insert("auth_uuid".into(), uuid.clone());
    tokens.insert("auth_access_token".into(), access_token.clone());
    tokens.insert("auth_xuid".into(), "0".into());
    tokens.insert("clientid".into(), "crest".into());
    tokens.insert("user_type".into(), if access_token == "0" { "legacy".into() } else { "msa".into() });
    tokens.insert(
        "version_name".into(),
        detail["id"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| version_id.clone()),
    );
    tokens.insert("version_type".into(), "Crest".into());
    tokens.insert("game_assets".into(), "1".into());
    tokens.insert("assets_root".into(), assets_dir.to_string_lossy().to_string());
    tokens.insert("game_directory".into(), game_dir.to_string_lossy().to_string());
    tokens.insert("assets_dir_name".into(), asset_id.clone());
    tokens.insert("assets_index_name".into(), asset_id.clone());
    tokens.insert("launcher_name".into(), "Crest".into());
    tokens.insert("launcher_version".into(), env!("CARGO_PKG_VERSION").into());
    tokens.insert("classpath".into(), classpath.clone());
    tokens.insert("natives_directory".into(), natives_dir.to_string_lossy().to_string());
    tokens.insert("library_directory".into(), paths::crest_root(&handle).join("cache").join("libraries").to_string_lossy().to_string());
    tokens.insert("classpath_separator".into(), cp_separator.to_string());

    // Version-provided JVM args (e.g. --enable-native-access on newer
    // Java), minus the classpath/library-path ones we add manually.
    if let Some(jvm_args) = detail["arguments"]["jvm"].as_array() {
        for a in resolve_version_args(jvm_args, &tokens) {
            // resolve_version_args already interpolated ${classpath} into
            // the real classpath string, so compare against both forms.
            // Letting it through makes Java treat the classpath as the
            // main class ("Could not find or load main class ...jar...").
            if a == "-cp"
                || a == "${classpath}"
                || a.as_str() == classpath.as_str()
                || a.starts_with("-Djava.library.path=")
            {
                continue;
            }
            // NeoForge's ignoreList only names the profile jar
            // (${version_name}.jar = the loader id), but our vanilla
            // client jar keeps its own filename (e.g. 1.21.5.jar). Add it
            // so ModLauncher doesn't also turn it into a duplicate
            // "minecraft"-exporting module (_1._21._5).
            let a = if selection == crate::loaders::LoaderKind::NeoForge {
                match a.strip_prefix("-DignoreList=") {
                    Some(rest) => {
                        let jar_name = client
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        if !jar_name.is_empty() && !rest.split(',').any(|e| e == jar_name) {
                            format!("{a},{jar_name}")
                        } else {
                            a
                        }
                    }
                    None => a,
                }
            } else {
                a
            };
            jvm.push(a);
        }
    }

    args.extend(resolve_version_args(&raw_args, &tokens));
    if settings.resolution == "fullscreen" {
        args.push("--fullscreen".into());
    } else {
        args.push("--width".into());
        args.push("1280".into());
        args.push("--height".into());
        args.push("720".into());
    }

    // Offline accounts: show the launcher-applied skin in singleplayer
    // via a generated resource pack (it only affects profile-less
    // default models). Best effort — never block the launch. Guest
    // and premium launches remove any stale pack from this game dir.
    match selected {
        Some(a) if !is_ms => {
            if let Err(e) = ensure_offline_skin_pack(&handle, &game_dir, &version_id, a).await {
                events::log(
                    &handle,
                    ConsoleLineKind::Warn,
                    &format!("[Crest Launcher] Offline skin pack skipped: {e}"),
                );
            }
        }
        _ => disable_offline_skin_pack(&game_dir).await,
    }

    // ---- spawn ----
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut cmd = tokio::process::Command::new(&java);
    cmd.args(&jvm)
        .arg("-cp")
        .arg(&classpath)
        .arg(detail["mainClass"].as_str().unwrap_or("net.minecraft.client.main.Main"))
        .args(&args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .current_dir(&game_dir);

    if settings.discrete_gpu {
        // Hybrid laptops: without this the game often silently runs
        // on the integrated GPU at a fraction of the FPS (the classic
        // "why is my FPS 30" trap). Harmless on single-GPU machines.
        cmd.env("DRI_PRIME", "1")
            .env("__NV_PRIME_RENDER_OFFLOAD", "1")
            .env("__GLX_VENDOR_LIBRARY_NAME", "nvidia")
            .env("__VK_LAYER_NV_optimus", "NVIDIA_only");
    }
    events::status(&handle, &format!("Starting Minecraft {version_id}…"));
    events::log(&handle, ConsoleLineKind::Info, &format!("[Crest Launcher] Launching Minecraft {version_id}..."));
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start java: {e}\nTried: {java}"))?;
    let pid = child.id();

    // Take the pipes BEFORE moving the child into the shared handle.
    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");
    let child = Arc::new(tokio::sync::Mutex::new(child));

    // The process is up, but the client takes many seconds to create its
    // window and reach the menu. Stay in "loading" until the log shows the
    // renderer/window is up, then flip to "running". A timeout is the safety
    // net so the button can never stick on "loading".
    let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let h2 = handle.clone();
    let ready2 = ready.clone();
    let servers_dir = game_dir.clone();
    tauri::async_runtime::spawn(async move {
        let mut out = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = out.next_line().await {
            let l = line.trim();
            if l.is_empty() { continue; }
            // Game output is prefixed like the mockup console ([GAME] …).
            events::log(&h2, ConsoleLineKind::Game, &format!("[GAME] {l}"));
            if let Some(address) = crate::recents::connect_address(l) {
                let (app, dir) = (h2.clone(), servers_dir.clone());
                tauri::async_runtime::spawn(crate::recents::remember(app, dir, address));
            }
            // Some game builds print "[PROGRESS] n" lines; forward them.
            if let Some(p) = l.strip_prefix("[PROGRESS] ").and_then(|s| s.trim().parse::<u8>().ok()) {
                events::progress(&h2, p, "");
            }
            if !ready2.load(std::sync::atomic::Ordering::SeqCst) && client_ready_marker(l) {
                ready2.store(true, std::sync::atomic::Ordering::SeqCst);
                events::status(&h2, "");
                events::state(&h2, "running");
            }
        }
    });
    let h_ready = handle.clone();
    let ready3 = ready.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(150)).await;
        if !ready3.swap(true, std::sync::atomic::Ordering::SeqCst) {
            events::status(&h_ready, "");
            events::state(&h_ready, "running");
        }
    });
    let h3 = handle.clone();
    tauri::async_runtime::spawn(async move {
        let mut err = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = err.next_line().await {
            let l = line.trim();
            if l.is_empty() { continue; }
            events::log(&h3, ConsoleLineKind::Warn, l);
        }
    });

    let started_at = chrono::Local::now();
    {
        let lock = GAME.get_or_init(|| Mutex::new(None));
        let mut guard = lock.lock().await;
        *guard = Some(GameHandle {
            child: child.clone(),
            started: started_at,
            version: version_id.clone(),
            loader_label: loader_label.clone(),
        });
    }

    // watcher for exit: poll try_wait once a second; clean up state on exit.
    let h4 = handle.clone();
    let v4 = version_id.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let lock = GAME.get_or_init(|| Mutex::new(None));
            let guard = lock.lock().await;
            let Some(g) = guard.as_ref() else { return };
            let inner = g.child.clone();
            drop(guard);
            // Scope the child lock: drop it before sleeping/cleanup so
            // is_game_running() and kill_game() are never blocked behind us.
            let status = {
                let mut child = inner.lock().await;
                match child.try_wait() {
                    Ok(Some(status)) => Ok(Some(status)),
                    Ok(None) => Ok(None),
                    Err(e) => Err(e.to_string()),
                }
            };
            match status {
                Ok(Some(status)) => {
                    let lock = GAME.get_or_init(|| Mutex::new(None));
                    *lock.lock().await = None;
                    crate::discord::restore_idle_presence().await;
                    events::log(&h4, ConsoleLineKind::Ok, &format!("[Crest Launcher] {v4} exited (code {status})."));
                    events::state(&h4, "ready");
                    events::progress(&h4, 0, "");
                    return;
                }
                Ok(None) => {}
                Err(e) => {
                    let lock = GAME.get_or_init(|| Mutex::new(None));
                    *lock.lock().await = None;
                    crate::discord::restore_idle_presence().await;
                    events::log(&h4, ConsoleLineKind::Error, &format!("[Crest Launcher] Game process error: {e}"));
                    events::state(&h4, "error");
                    return;
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    });

    if settings.discord {
        crate::discord::set_game_presence(
            &format!("Minecraft {version_id}"),
            &loader_label,
            started_at.timestamp(),
        )
        .await;
    }
    events::progress(&handle, 100, "");
    events::state(&handle, "loading");
    events::status(&handle, "Loading Minecraft…");
    events::log(&handle, ConsoleLineKind::Ok, &format!("[Crest Launcher] Game launched successfully (pid {pid:?})"));
    Ok(serde_json::json!({ "launched": version_id, "pid": pid }))
}

fn interpolate(arg: &str, tokens: &std::collections::HashMap<String, String>) -> String {
    let mut rendered = arg.to_string();
    // Longest keys first so ${classpath_separator} is replaced before
    // ${classpath} can corrupt it (NeoForge's -p module path uses both).
    let mut keys: Vec<&String> = tokens.keys().collect();
    keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
    for k in keys {
        if let Some(v) = tokens.get(k) {
            rendered = rendered.replace(&format!("${{{k}}}"), v);
        }
    }
    rendered
}

/// Resolve a Mojang `arguments` list (game or jvm): plain strings are
/// interpolated; rule objects contribute their `value` (string or list)
/// only when their rules allow this OS.
fn resolve_version_args(
    values: &[Value],
    tokens: &std::collections::HashMap<String, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for v in values {
        match v {
            Value::String(s) => out.push(interpolate(s, tokens)),
            Value::Object(o) => {
                if !crate::versions::rules_allow(o.get("rules")) {
                    continue;
                }
                match o.get("value") {
                    Some(Value::String(s)) => out.push(interpolate(s, tokens)),
                    Some(Value::Array(arr)) => {
                        for a in arr {
                            if let Some(s) = a.as_str() {
                                out.push(interpolate(s, tokens));
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out
}

/// Where the game writes its world data: game_dir setting with {version}
/// replaced, ~/ expanded.
fn expand_game_dir(s: &Settings, version: &str) -> std::path::PathBuf {
    let raw = paths::expand(&s.game_dir, &s.game_dir, version);
    std::path::PathBuf::from(shellexpand_home(s, &raw))
}

/// Offline-mode UUID: MD5("OfflinePlayer:<name>") with version nibble forced
/// to 3 (name-based UUID, RFC 4122), matching vanilla servers. Two players
/// with the same name always get the same UUID; different names differ.
pub fn offline_uuid(name: &str) -> String {
    // No md5 crate — compute via sha2 fallback? Both are wrong; instead use
    // the well-known trick: MD5 = first 16 bytes of SHA-256 is NOT MD5.
    // We carry a tiny vendored MD5 (public domain) in md5.rs.
    let digest = crate::md5::md5_hex(format!("OfflinePlayer:{name}").as_bytes());
    let mut bytes = hex::decode(&digest).expect("md5 hex");
    // RFC4122 version 3 + variant
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{}-{}-{}-{}-{}",
        hex::encode(&bytes[0..4]),
        hex::encode(&bytes[4..6]),
        hex::encode(&bytes[6..8]),
        hex::encode(&bytes[8..10]),
        hex::encode(&bytes[10..16])
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_uuid_is_deterministic() {
        assert_eq!(offline_uuid("Steve"), offline_uuid("Steve"));
        assert_ne!(offline_uuid("Steve"), offline_uuid("Alex"));
        assert_eq!(offline_uuid("Steve").len(), 36); // dashed 8-4-4-4-12
    }

    #[test]
    fn sort_key_ordering() {
        assert!(crate::versions::version_sort_key("1.21.4") > crate::versions::version_sort_key("1.8.9"));
    }

    #[test]
    fn extract_tar_gz_writes_entries_safely() {
        use std::io::Write;
        fn tar_entry(name: &str, data: &[u8]) -> Vec<u8> {
            let mut h = vec![0u8; 512];
            h[0..name.len()].copy_from_slice(name.as_bytes());
            let size_oct = format!("{:011o}\0", data.len());
            h[124..124 + size_oct.len()].copy_from_slice(size_oct.as_bytes());
            h[156] = b'0';
            h[257..263].copy_from_slice(b"ustar\0");
            let mut out = h;
            out.extend_from_slice(data);
            let pad = (512 - data.len() % 512) % 512;
            out.extend(vec![0u8; pad]);
            out
        }
        let mut tar = Vec::new();
        tar.extend(tar_entry("jdk-21/bin/java", b"fake-java"));
        tar.extend(tar_entry("../evil.txt", b"evil"));
        tar.extend(vec![0u8; 1024]);
        let mut enc =
            flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&tar).unwrap();
        let gz = enc.finish().unwrap();

        let dir = std::env::temp_dir().join(format!("crest-tar-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("jre.tar.gz");
        std::fs::write(&archive, gz).unwrap();
        let dest = dir.join("out");
        let written = extract_tar_gz(&archive, &dest).unwrap();
        assert_eq!(written, 2);
        assert_eq!(
            std::fs::read(dest.join("jdk-21/bin/java")).unwrap(),
            b"fake-java"
        );
        assert!(dest.join("evil.txt").exists());
        assert!(!dir.join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_major_mapping() {
        assert_eq!(default_major_for("26.4", Some(25)), 25);
        assert_eq!(default_major_for("1.21.5", Some(21)), 21);
        assert_eq!(default_major_for("1.16.5", None), 8);
        assert_eq!(default_major_for("1.17.1", None), 16);
        assert_eq!(default_major_for("1.20.4", None), 21);
    }

    #[test]
    fn launch_guard_is_exclusive_and_releases_on_drop() {
        let first = LaunchGuard::try_acquire();
        assert!(first.is_some());
        assert!(LaunchGuard::try_acquire().is_none(), "second concurrent launch must be refused");
        drop(first);
        let second = LaunchGuard::try_acquire();
        assert!(second.is_some(), "guard must release after drop");
        drop(second);
    }
}
