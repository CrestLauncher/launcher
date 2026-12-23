//! Global mutable state: settings, accounts, recent servers, version manifest.
//! All files live under <home>/.crest and are tiny JSON — load once at startup
//! into a tokio::sync::RwLock, mutate through commands, persist on change.

use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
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
    pub analytics: bool,
    pub discord: bool,
    /// Register the account so other players see its Crest badge.
    pub badge: bool,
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
            analytics: true,
            discord: true,
            badge: true,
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
    #[serde(default)]
    pub ms_access_token: Option<String>,
    #[serde(default)]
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

/// Load all JSON state from disk. Called once in setup.
pub fn init(app: &AppHandle) {
    let state = State::global();
    let root = paths::crest_root(app);
    let _ = std::fs::create_dir_all(&root);

    // settings.json
    if let Ok(v) = read_json(&root.join("settings.json")) {
        if let Ok(s) = serde_json::from_value::<Settings>(v) {
            // Settings.json written by an older version may miss new keys.
            *state.settings.blocking_write() = s;
        }
    } else {
        let mut s = Settings::default();
        s.game_dir = paths::default_game_dir();
        *state.settings.blocking_write() = s;
    }

    // accounts.json
    if let Ok(v) = read_json(&root.join("accounts.json")) {
        if let Ok(list) = serde_json::from_value::<Vec<Account>>(v) {
            *state.accounts.blocking_write() = list;
        }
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
    write_json(
        &paths::crest_root(app).join("settings.json"),
        &serde_json::to_value(s).map_err(|e| e.to_string())?,
    )
}

pub async fn save_accounts(app: &AppHandle, list: &[Account]) -> Result<(), String> {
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
