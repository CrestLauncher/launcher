//! Filesystem layout for the launcher.
//!
//! <root>/.crest
//! ├── settings.json
//! ├── accounts.json
//! ├── recent-servers.json
//! ├── versions/          — one folder per version id ("1.21.5", "26.1-snapshot")
//! │   └── <id>/          — the instance: jar, libraries, assets, mods
//! ├── cache/             — shared download cache (asset index, client jars)
//! └── logs/

use std::path::PathBuf;
use tauri::{AppHandle, Manager};

pub fn crest_root(app: &AppHandle) -> PathBuf {
    // Prefer the real home dir; fall back to the app data dir in sandboxed runs.
    dirs::home_dir()
        .unwrap_or_else(|| {
            app.path()
                .app_data_dir()
                .expect("no home and no app data dir")
        })
        .join(".crest")
}

pub fn instance_dir(app: &AppHandle, version: &str) -> PathBuf {
    crest_root(app).join("versions").join(safe_version(version))
}

pub fn cache_dir(app: &AppHandle) -> PathBuf {
    crest_root(app).join("cache")
}

pub fn logs_dir(app: &AppHandle) -> PathBuf {
    crest_root(app).join("logs")
}

/// A version id like "1.21.5" is already safe; guard against path traversal anyway.
pub fn safe_version(v: &str) -> String {
    v.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

pub fn ensure_dirs(app: &AppHandle) -> std::io::Result<()> {
    let root = crest_root(app);
    for d in [
        root.clone(),
        root.join("versions"),
        root.join("cache"),
        root.join("cache").join("assets"),
        root.join("cache").join("libraries"),
        root.join("cache").join("clients"),
        root.join("logs"),
    ] {
        std::fs::create_dir_all(d)?;
    }
    Ok(())
}

/// Path of the per-instance mods folder, creating it if needed.
/// Honors the Settings > Folders mods directory template when set
/// (default resolves to the same per-instance path).
pub fn mods_dir(app: &AppHandle, version: &str) -> PathBuf {
    let p = crate::state::State::global()
        .settings
        .try_read()
        .ok()
        .and_then(|s| {
            let resolved = s.resolved_mods_dir_for(version);
            if resolved.trim().is_empty() {
                None
            } else {
                Some(PathBuf::from(resolved))
            }
        })
        .unwrap_or_else(|| instance_dir(app, version).join("mods"));
    let _ = std::fs::create_dir_all(&p);
    p
}

/// Where the asset index for a version is cached ("assets/indexes/<id>.json").
pub fn asset_index_path(app: &AppHandle, asset_id: &str) -> PathBuf {
    crest_root(app)
        .join("cache")
        .join("assets")
        .join("indexes")
        .join(format!("{}.json", safe_version(asset_id)))
}

pub fn asset_object_path(app: &AppHandle, hash: &str) -> PathBuf {
    crest_root(app)
        .join("cache")
        .join("assets")
        .join("objects")
        .join(&hash[..2])
        .join(hash)
}

pub fn library_path(app: &AppHandle, path: &str) -> PathBuf {
    // path like "com/google/guava/guava/32.1.2-jre/guava-32.1.2-jre.jar"
    crest_root(app).join("cache").join("libraries").join(path)
}

/// Default <gameDir> shown in settings: ~/.crest
pub fn default_game_dir() -> String {
    dirs::home_dir()
        .map(|h| h.join(".crest").to_string_lossy().to_string())
        .unwrap_or_else(|| ".crest".into())
}

/// Expand {gameDir}/{version} placeholders used by the folders settings.
pub fn expand(template: &str, game_dir: &str, version: &str) -> String {
    template
        .replace("{gameDir}", game_dir)
        .replace("{version}", version)
}

/// Expand a leading `~/` (or bare `~`) against the user's home directory.
pub fn expand_home(p: &str) -> String {
    if p == "~" {
        if let Some(h) = dirs::home_dir() {
            return h.to_string_lossy().into_owned();
        }
    } else if let Some(rest) = p.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(rest).to_string_lossy().into_owned();
        }
    }
    p.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_replaces_placeholders() {
        assert_eq!(
            expand(
                "{gameDir}/versions/{version}/screenshots",
                "/home/u/.crest",
                "1.21.5"
            ),
            "/home/u/.crest/versions/1.21.5/screenshots"
        );
        // Absolute paths without placeholders pass through untouched.
        assert_eq!(expand("/opt/mc/shots", "/home/u/.crest", "1.21.5"), "/opt/mc/shots");
    }

    #[test]
    fn expand_home_only_touches_tilde() {
        assert_eq!(expand_home("/home/u/.crest"), "/home/u/.crest");
        assert_eq!(expand_home("relative/path"), "relative/path");
        assert_eq!(expand_home("~u/path"), "~u/path");
        if let Some(h) = dirs::home_dir() {
            assert_eq!(expand_home("~"), h.to_string_lossy());
            assert_eq!(
                expand_home("~/.crest/versions"),
                h.join(".crest/versions").to_string_lossy()
            );
        }
    }
}
