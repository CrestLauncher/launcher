//! Global mutable state: settings, accounts, recent servers, version manifest.
//! All files live under <home>/.crest and are tiny JSON — load once at startup
//! into a tokio::sync::RwLock, mutate through commands, persist on change.

use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use tauri::AppHandle;

use crate::paths;

/// Everything that needs to survive restarts.
#[derive(Default)]
pub struct State {
    pub settings: tokio::sync::RwLock<Settings>,
    pub accounts: tokio::sync::RwLock<Vec<Account>>,
    pub recent_servers: tokio::sync::RwLock<Vec<RecentServer>>,
    pub manifest: tokio::sync::RwLock<Option<Manifest>>,
    /// Serializes manifest refreshes so startup and commands don't fetch/save concurrently.
    pub manifest_refresh: tokio::sync::Mutex<()>,
    /// In-flight Microsoft device-code logins: handle -> login state.
    pub ms_logins: tokio::sync::RwLock<std::collections::HashMap<String, MsLogin>>,
    /// Warnings collected during startup config load (shown in UI once ready).
    pub startup_warnings: tokio::sync::RwLock<Vec<String>>,
    /// Set if a corrupt config file could not be backed up; refuses overwriting it.
    pub settings_write_blocked: AtomicBool,
    pub accounts_write_blocked: AtomicBool,
}

/// Launcher settings (settings.json). Defaults mirror the mockup design.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub resolution: String, // "windowed" | "fullscreen"
    pub max_ram: f64,
    pub min_ram: f64,
    pub auto_update_launcher: bool,
    pub check_game_updates: bool,
    pub java: String,
    pub jvm_args: String,
    pub compat: bool,
    pub deps: bool,
    pub block_conflict: bool,
    pub auto_update_mods: bool,
    pub game_dir: String,
    pub shots_dir: String,
    pub saves_dir: String,
    pub mods_dir: String,
    pub discord: bool,
    /// Register the account so other players see its Crest badge.
    pub badge: bool,
    /// Whether the user has been asked for badge registration consent.
    pub badge_consent_asked: bool,
    /// Opt-in anonymous heartbeat for active user count (never sends accounts/tokens).
    pub analytics: bool,
    /// Random UUID v4 generated only after opting in to analytics.
    pub analytics_id: String,
    /// Whether the user has been asked for analytics opt-in consent.
    pub analytics_consent_asked: bool,
    pub selected_version: String,
    pub selected_loader: String, // "Crest" | "Vanilla"
    pub selected_addon: String,  // "fabric" | "forge" | "neoforge" | "vanilla" | "base"
    pub last_page: String,
    pub keep_console_open: bool,
    /// Launcher version the "What's new" dialog last showed for
    /// ("" = never; distinguishes post-update launches).
    pub last_seen_launcher_version: String,
    /// Hybrid laptops: launch the game on the discrete GPU via
    /// PRIME offload env vars (Linux effective; harmless elsewhere).
    pub discrete_gpu: bool,
    /// Auto-install the performance preset (Sodium bundle) on
    /// first launch of a modded version.
    pub performance_preset: bool,
    /// Auto-install the essentials preset (AppleSkin/Jade/Xaero)
    /// on launch for Crest-profile versions.
    pub essentials_preset: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            resolution: "fullscreen".into(),
            max_ram: 6.5,
            min_ram: 1.5,
            auto_update_launcher: true,
            check_game_updates: true,
            java: "Auto Detect".into(),
            jvm_args: String::new(),
            compat: true,
            deps: true,
            block_conflict: false,
            auto_update_mods: true,
            game_dir: paths::default_game_dir(),
            // Stored as templates so they follow gameDir/selectedVersion;
            // cloned through with_resolved_folders() before reaching the UI
            // so users only ever see (and open) real expanded paths.
            shots_dir: "{gameDir}/versions/{version}/screenshots".into(),
            saves_dir: "{gameDir}/versions/{version}/saves".into(),
            mods_dir: "{gameDir}/versions/{version}/mods".into(),
            discord: true,
            badge: false,
            badge_consent_asked: false,
            analytics: false,
            analytics_id: String::new(),
            analytics_consent_asked: false,
            selected_version: "1.21.5".into(),
            selected_loader: "Crest".into(),
            selected_addon: "fabric".into(),
            last_page: "play".into(),
            // Ship with the console visible (main.html default).
            keep_console_open: true,
            last_seen_launcher_version: String::new(),
            discrete_gpu: false,
            performance_preset: true,
            essentials_preset: true,
        }
    }
}

impl Settings {
    pub fn effective_min_ram(&self) -> f64 {
        self.min_ram.min(self.max_ram)
    }

    /// Version used to resolve the {version} folder placeholders.
    fn path_version(&self) -> &str {
        let v = self.selected_version.trim();
        if v.is_empty() { "1.21.5" } else { v }
    }

    /// Real (placeholder-free, ~-expanded) game folder path.
    pub fn resolved_game_dir(&self) -> String {
        let raw = self.game_dir.replace("{version}", self.path_version());
        paths::expand_home(&raw)
    }

    /// Real screenshots folder: the stored template (or a user's custom
    /// absolute path, which passes through expand untouched) resolved
    /// against the current game dir + selected version.
    pub fn resolved_shots_dir(&self) -> String {
        let raw = paths::expand(&self.shots_dir, &self.resolved_game_dir(), self.path_version());
        paths::expand_home(&raw)
    }

    /// Real saves folder (see resolved_shots_dir).
    pub fn resolved_saves_dir(&self) -> String {
        let raw = paths::expand(&self.saves_dir, &self.resolved_game_dir(), self.path_version());
        paths::expand_home(&raw)
    }

    /// Real mods folder for a specific version (see resolved_shots_dir).
    /// Relative templates anchor at the resolved game dir.
    pub fn resolved_mods_dir_for(&self, version: &str) -> String {
        let raw = paths::expand(&self.mods_dir, &self.resolved_game_dir(), version);
        let raw = paths::expand_home(&raw);
        let p = std::path::PathBuf::from(&raw);
        if p.is_relative() {
            format!("{}/{}", self.resolved_game_dir(), raw)
        } else {
            raw
        }
    }

    /// Real mods folder for the selected version (display).
    pub fn resolved_mods_dir(&self) -> String {
        self.resolved_mods_dir_for(self.path_version())
    }

    /// Clone with the folder fields resolved to real paths for display.
    /// The persisted settings keep their templates, so the folders follow
    /// the selected version / game dir instead of freezing to whichever
    /// version was selected when the settings were first saved.
    pub fn with_resolved_folders(&self) -> Self {
        let mut c = self.clone();
        c.game_dir = self.resolved_game_dir();
        c.shots_dir = self.resolved_shots_dir();
        c.saves_dir = self.resolved_saves_dir();
        c.mods_dir = self.resolved_mods_dir();
        c
    }
}

/// A saved account (accounts.json).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: u32,
    pub uuid: String,
    pub name: String,
    pub kind: String, // "Offline" | "Microsoft"
    #[serde(default)]
    pub skin_url: Option<String>,
    /// UUID of the player whose skin is applied locally (drives the
    /// face/body preview renders). None for uploaded custom skins.
    #[serde(default)]
    pub skin_source_uuid: Option<String>,
    /// Posed preview snapshot (PNG data URL captured from the 3D skin
    /// preview at apply time); the account drawer prefers it over the
    /// flat front renders.
    #[serde(default)]
    pub skin_preview_url: Option<String>,
    pub created: String,
    pub used: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms_access_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms_refresh_token: Option<String>,
    #[serde(default)]
    pub ms_expires_at: Option<i64>,
}

/// A recent-server entry (recent-servers.json).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RecentServer {
    pub name: String,
    pub address: String,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub players: String,
    /// SLP favicon (data URI) or listing-site logo URL, when known.
    #[serde(default)]
    pub icon: Option<String>,
    pub last_used: String,
}

/// Cached Mojang version manifest (cache/version-manifest.json).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Manifest {
    pub latest: ManifestLatest,
    pub versions: Vec<ManifestVersion>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct ManifestLatest {
    #[serde(default)]
    pub release: String,
    #[serde(default)]
    pub snapshot: String,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
// camelCase: the real Mojang manifest sends releaseTime/time (and our own
// cache round-trips in the same shape). Every field defaults so a partial
// or older cache file still deserializes instead of erroring out.
#[serde(rename_all = "camelCase")]
pub struct ManifestVersion {
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: String, // "release" | "snapshot" | "old_beta" | "old_alpha"
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub release_time: String,
    #[serde(default)]
    pub compliance_level: u8,
}

/// State of an in-flight Microsoft device-code login.
#[derive(Clone, Debug)]
pub struct MsLogin {
    pub device_code: String,
    // Mirrored into the start_microsoft response for the UI; not re-read here.
    #[allow(dead_code)]
    pub interval: u64,
    pub expires_at: i64, // unix seconds
    pub user_code: String,
    #[allow(dead_code)]
    pub verification_uri: String,
    pub status: String, // "pending" | "done" | "error" | "cancelled"
    pub error: Option<String>,
    /// Fully processed account once "done".
    pub account: Option<Account>,
}

impl State {
    pub fn global() -> &'static State {
        static STATE: OnceLock<State> = OnceLock::new();
        STATE.get_or_init(State::default)
    }
}

/// Outcome of loading a JSON state file at startup.
#[derive(Debug)]
enum LoadOutcome<T> {
    Loaded(T),
    Missing,
    Corrupt { warning: String, backed_up: bool },
}

/// Move a corrupt/unreadable config file aside as a timestamped `.bak`
/// without overwriting any existing backup.
fn backup_corrupt_file(path: &std::path::Path) -> Result<PathBuf, String> {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "config.json".to_string());
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let mut candidate = path.with_file_name(format!("{file_name}.{stamp}.bak"));
    let mut counter = 1u32;
    while candidate.exists() {
        candidate = path.with_file_name(format!("{file_name}.{stamp}-{counter}.bak"));
        counter += 1;
    }
    std::fs::rename(path, &candidate)
        .map_err(|e| format!("failed to back up {} to {}: {e}", path.display(), candidate.display()))?;
    Ok(candidate)
}

/// Load a typed JSON config file. A missing file is a normal first run.
/// If the file exists but fails to read or parse, move it to a timestamped
/// `.bak` and return a user-facing warning.
fn load_json_with_backup<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> LoadOutcome<T> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return LoadOutcome::Missing,
        Err(e) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            return match backup_corrupt_file(path) {
                Ok(bak) => LoadOutcome::Corrupt {
                    warning: format!(
                        "Could not read {name} ({e}). The original file was saved to {}. Defaults were loaded.",
                        bak.display()
                    ),
                    backed_up: true,
                },
                Err(bak_err) => LoadOutcome::Corrupt {
                    warning: format!(
                        "Could not read {name} ({e}) and could not back it up ({bak_err}). Refusing to overwrite the original file."
                    ),
                    backed_up: false,
                },
            };
        }
    };

    match serde_json::from_slice::<T>(&bytes) {
        Ok(val) => LoadOutcome::Loaded(val),
        Err(e) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            match backup_corrupt_file(path) {
                Ok(bak) => LoadOutcome::Corrupt {
                    warning: format!(
                        "{name} was corrupted ({e}). The original file was saved to {}. Defaults were loaded.",
                        bak.display()
                    ),
                    backed_up: true,
                },
                Err(bak_err) => LoadOutcome::Corrupt {
                    warning: format!(
                        "{name} was corrupted ({e}) and could not be backed up ({bak_err}). Refusing to overwrite the original file."
                    ),
                    backed_up: false,
                },
            }
        }
    }
}

/// Load all JSON state from disk. Called once in setup.
pub fn init(app: &AppHandle) {
    let state = State::global();
    let root = paths::crest_root(app);
    let _ = std::fs::create_dir_all(&root);

    let mut warnings: Vec<String> = Vec::new();

    // settings.json
    match load_json_with_backup::<Settings>(&root.join("settings.json")) {
        LoadOutcome::Loaded(s) => {
            // Settings.json written by an older version may miss new keys.
            *state.settings.blocking_write() = s;
        }
        LoadOutcome::Missing => {
            let mut s = Settings::default();
            s.game_dir = paths::default_game_dir();
            *state.settings.blocking_write() = s;
        }
        LoadOutcome::Corrupt { warning, backed_up } => {
            eprintln!("[Crest Launcher] WARNING: {warning}");
            if !backed_up {
                state.settings_write_blocked.store(true, Ordering::SeqCst);
            }
            warnings.push(warning);
            let mut s = Settings::default();
            s.game_dir = paths::default_game_dir();
            *state.settings.blocking_write() = s;
        }
    }

    // accounts.json
    match load_json_with_backup::<Vec<Account>>(&root.join("accounts.json")) {
        LoadOutcome::Loaded(mut list) => {
            if crate::tokens::migrate_plaintext_tokens(app, &mut list)
                && !state.accounts_write_blocked.load(Ordering::SeqCst)
            {
                if let Ok(val) = serde_json::to_value(&list) {
                    if let Err(e) = write_json(&root.join("accounts.json"), &val) {
                        eprintln!("[Accounts] Could not persist migrated accounts.json: {e}");
                    }
                }
            }
            *state.accounts.blocking_write() = list;
        }
        LoadOutcome::Missing => {}
        LoadOutcome::Corrupt { warning, backed_up } => {
            eprintln!("[Crest Launcher] WARNING: {warning}");
            if !backed_up {
                state.accounts_write_blocked.store(true, Ordering::SeqCst);
            }
            warnings.push(warning);
        }
    }

    if !warnings.is_empty() {
        *state.startup_warnings.blocking_write() = warnings;
    }

    // recent-servers.json
    if let Ok(v) = read_json(&root.join("recent-servers.json")) {
        if let Ok(list) = serde_json::from_value::<Vec<RecentServer>>(v) {
            *state.recent_servers.blocking_write() = list;
        }
    }

    // cache/version-manifest.json (tolerant: a partially written or older
    // file must not break the whole cache — keep what parses, drop the rest)
    if let Ok(v) = read_json(&root.join("cache").join("version-manifest.json")) {
        if let Ok(m) = serde_json::from_value::<Manifest>(v) {
            *state.manifest.blocking_write() = Some(m);
        }
    }
}

fn read_json(path: &PathBuf) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

pub async fn save_settings(app: &AppHandle, s: &Settings) -> Result<(), String> {
    if State::global().settings_write_blocked.load(Ordering::SeqCst) {
        return Err("Refusing to overwrite settings.json because the corrupt original could not be backed up.".into());
    }
    write_json(
        &paths::crest_root(app).join("settings.json"),
        &serde_json::to_value(s).map_err(|e| e.to_string())?,
    )
}

pub async fn save_accounts(app: &AppHandle, list: &[Account]) -> Result<(), String> {
    if State::global().accounts_write_blocked.load(Ordering::SeqCst) {
        return Err("Refusing to overwrite accounts.json because the corrupt original could not be backed up.".into());
    }
    write_json(
        &paths::crest_root(app).join("accounts.json"),
        &serde_json::to_value(list).map_err(|e| e.to_string())?,
    )
}

pub async fn save_recent_servers(app: &AppHandle, list: &[RecentServer]) -> Result<(), String> {
    write_json(
        &paths::crest_root(app).join("recent-servers.json"),
        &serde_json::to_value(list).map_err(|e| e.to_string())?,
    )
}

pub async fn save_manifest(app: &AppHandle, m: &Manifest) -> Result<(), String> {
    write_json(
        &paths::crest_root(app).join("cache").join("version-manifest.json"),
        &serde_json::to_value(m).map_err(|e| e.to_string())?,
    )
}

fn write_json(path: &std::path::Path, v: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    let body = serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?;
    // Atomic-ish write: temp then rename. The temp name is unique per save
    // so concurrent writers (e.g. the startup manifest refresh racing an
    // install) cannot rename each other's temp file away mid-write.
    static WRITE_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = match path.file_name() {
        Some(name) => path.with_file_name(format!(
            "{}.{}.{}.tmp",
            name.to_string_lossy(),
            std::process::id(),
            seq
        )),
        None => path.with_extension("json.tmp"),
    };
    std::fs::write(&tmp, &body)
        .map_err(|e| format!("Failed to write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!(
            "Failed to replace {} with {}: {e}",
            path.display(),
            tmp.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "crest-state-test-{name}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_is_normal_first_run() {
        let dir = temp_dir("missing");
        let path = dir.join("settings.json");
        match load_json_with_backup::<Settings>(&path) {
            LoadOutcome::Missing => {}
            other => panic!("expected Missing, got {other:?}"),
        }
        let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(entries.is_empty(), "missing file must not create any backup");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_settings_and_accounts_load_without_backup() {
        let dir = temp_dir("valid");
        let settings_path = dir.join("settings.json");
        let accounts_path = dir.join("accounts.json");
        std::fs::write(&settings_path, r#"{"maxRam": 4.0, "selectedVersion": "1.21.4"}"#).unwrap();
        std::fs::write(&accounts_path, r#"[]"#).unwrap();

        match load_json_with_backup::<Settings>(&settings_path) {
            LoadOutcome::Loaded(s) => {
                assert_eq!(s.max_ram, 4.0);
                assert_eq!(s.selected_version, "1.21.4");
            }
            other => panic!("expected Loaded settings, got {other:?}"),
        }
        match load_json_with_backup::<Vec<Account>>(&accounts_path) {
            LoadOutcome::Loaded(a) => assert!(a.is_empty()),
            other => panic!("expected Loaded accounts, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_json_is_backed_up_with_timestamp() {
        let dir = temp_dir("corrupt");
        let path = dir.join("accounts.json");
        let raw = b"{ not valid json !!!";
        std::fs::write(&path, raw).unwrap();

        match load_json_with_backup::<Vec<Account>>(&path) {
            LoadOutcome::Corrupt { warning, backed_up } => {
                assert!(backed_up);
                assert!(warning.contains("accounts.json"));
                assert!(warning.contains(".bak"));
            }
            other => panic!("expected Corrupt, got {other:?}"),
        }
        assert!(!path.exists(), "corrupt original should be moved to .bak");
        let baks: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.starts_with("accounts.json.") && n.ends_with(".bak")
            })
            .collect();
        assert_eq!(baks.len(), 1);
        assert_eq!(std::fs::read(baks[0].path()).unwrap(), raw);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_schema_is_backed_up_verbatim() {
        let dir = temp_dir("schema");
        let path = dir.join("accounts.json");
        let raw = br#"{"unexpected": "object"}"#;
        std::fs::write(&path, raw).unwrap();

        match load_json_with_backup::<Vec<Account>>(&path) {
            LoadOutcome::Corrupt { backed_up, .. } => assert!(backed_up),
            other => panic!("expected Corrupt, got {other:?}"),
        }
        let baks: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".bak"))
            .collect();
        assert_eq!(baks.len(), 1);
        assert_eq!(std::fs::read(baks[0].path()).unwrap(), raw);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multiple_backups_do_not_overwrite_each_other() {
        let dir = temp_dir("multi-bak");
        let path = dir.join("settings.json");
        std::fs::write(&path, b"first").unwrap();
        let bak1 = backup_corrupt_file(&path).unwrap();
        std::fs::write(&path, b"second").unwrap();
        let bak2 = backup_corrupt_file(&path).unwrap();
        assert_ne!(bak1, bak2);
        assert_eq!(std::fs::read(&bak1).unwrap(), b"first");
        assert_eq!(std::fs::read(&bak2).unwrap(), b"second");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
