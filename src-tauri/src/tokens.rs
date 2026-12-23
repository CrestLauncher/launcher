//! Secure storage for Microsoft/Minecraft access and refresh tokens.
//!
//! Uses the OS keychain via `keyring` when available and verifies writes
//! before removing plain-text copies from `accounts.json`. Falls back to a
//! `0600` (on Unix) JSON file under `<home>/.crest/tokens.json` when no
//! keychain backend is available, logging a warning (never logging tokens).

use crate::events::{self, ConsoleLineKind};
use crate::paths;
use crate::state::Account;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const SERVICE: &str = "org.corecommit.crestlauncher";

#[derive(Serialize, Deserialize, Default, Clone)]
struct StoredPair {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    access: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh: Option<String>,
}

fn fallback_path(app: &AppHandle) -> PathBuf {
    paths::crest_root(app).join("tokens.json")
}

fn keyring_key(kind: &str, uuid: &str) -> String {
    format!("ms-{kind}:{uuid}")
}

fn write_and_verify_keyring(kind: &str, uuid: &str, value: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(SERVICE, &keyring_key(kind, uuid))
        .map_err(|e| format!("keychain entry failed: {e}"))?;
    entry
        .set_password(value)
        .map_err(|e| format!("keychain write failed: {e}"))?;
    let readback = entry
        .get_password()
        .map_err(|e| format!("keychain verification read failed: {e}"))?;
    if readback != value {
        return Err("keychain verification mismatch".into());
    }
    Ok(())
}

fn read_keyring(kind: &str, uuid: &str) -> Option<String> {
    let entry = keyring::Entry::new(SERVICE, &keyring_key(kind, uuid)).ok()?;
    entry.get_password().ok().filter(|s| !s.is_empty())
}

fn delete_keyring(kind: &str, uuid: &str) {
    if let Ok(entry) = keyring::Entry::new(SERVICE, &keyring_key(kind, uuid)) {
        let _ = entry.delete_credential();
    }
}

fn read_fallback(path: &Path) -> HashMap<String, StoredPair> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_fallback(path: &Path, map: &HashMap<String, StoredPair>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create token directory: {e}"))?;
    }
    let body = serde_json::to_vec_pretty(map).map_err(|e| e.to_string())?;
    let tmp = path.with_file_name(format!("tokens.{}.tmp", std::process::id()));

    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| format!("failed to create fallback token file: {e}"))?;
        f.write_all(&body)
            .map_err(|e| format!("failed to write fallback token file: {e}"))?;
        drop(f);
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }

    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, &body)
            .map_err(|e| format!("failed to write fallback token file: {e}"))?;
    }

    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("failed to replace fallback token file: {e}")
    })
}

fn remove_from_fallback(path: &Path, uuid: &str) {
    if !path.exists() {
        return;
    }
    let mut map = read_fallback(path);
    if map.remove(uuid).is_some() {
        if map.is_empty() {
            let _ = std::fs::remove_file(path);
        } else {
            let _ = write_fallback(path, &map);
        }
    }
}

/// Store Microsoft/Minecraft tokens securely for `uuid`.
///
/// Prefers the OS keychain and verifies each write by reading it back.
/// If the keychain is unavailable, falls back to `<crest_root>/tokens.json`
/// with `0600` permissions on Unix and emits a warning.
pub fn store_tokens(
    app: &AppHandle,
    uuid: &str,
    access: Option<&str>,
    refresh: Option<&str>,
) -> Result<(), String> {
    let mut keychain_ok = true;
    let mut first_err = None;

    if let Some(tok) = access.filter(|s| !s.is_empty()) {
        if let Err(e) = write_and_verify_keyring("access", uuid, tok) {
            keychain_ok = false;
            first_err.get_or_insert(e);
        }
    }
    if keychain_ok {
        if let Some(tok) = refresh.filter(|s| !s.is_empty()) {
            if let Err(e) = write_and_verify_keyring("refresh", uuid, tok) {
                keychain_ok = false;
                first_err.get_or_insert(e);
            }
        }
    }

    let fb = fallback_path(app);
    if keychain_ok {
        remove_from_fallback(&fb, uuid);
        return Ok(());
    }

    // Fallback to a 0600 file when no keychain is available.
    let reason = first_err.unwrap_or_else(|| "keychain unavailable".to_string());
    let msg = format!(
        "[Accounts] OS keychain unavailable ({reason}); storing sign-in tokens in a restricted file (0600 on Unix)."
    );
    eprintln!("{msg}");
    events::log(app, ConsoleLineKind::Warn, &msg);

    let mut map = read_fallback(&fb);
    let entry = map.entry(uuid.to_string()).or_default();
    if let Some(tok) = access.filter(|s| !s.is_empty()) {
        entry.access = Some(tok.to_string());
    }
    if let Some(tok) = refresh.filter(|s| !s.is_empty()) {
        entry.refresh = Some(tok.to_string());
    }
    write_fallback(&fb, &map)
}

/// Retrieve `(access_token, refresh_token)` for `uuid`.
pub fn get_tokens(app: &AppHandle, uuid: &str) -> (Option<String>, Option<String>) {
    let mut access = read_keyring("access", uuid);
    let mut refresh = read_keyring("refresh", uuid);
    if access.is_none() || refresh.is_none() {
        let map = read_fallback(&fallback_path(app));
        if let Some(pair) = map.get(uuid) {
            if access.is_none() {
                access = pair.access.clone().filter(|s| !s.is_empty());
            }
            if refresh.is_none() {
                refresh = pair.refresh.clone().filter(|s| !s.is_empty());
            }
        }
    }
    (access, refresh)
}

/// Remove stored tokens for `uuid` from both the OS keychain and fallback file.
pub fn delete_tokens(app: &AppHandle, uuid: &str) {
    delete_keyring("access", uuid);
    delete_keyring("refresh", uuid);
    remove_from_fallback(&fallback_path(app), uuid);
}

/// Migrate any plain-text tokens still stored inside `accounts.json` to the
/// OS keychain (or 0600 fallback file). Only clears the plain-text fields
/// after the new write has been verified. Returns `true` if any account changed.
pub fn migrate_plaintext_tokens(app: &AppHandle, accounts: &mut [Account]) -> bool {
    let mut changed = false;
    for acct in accounts.iter_mut() {
        let has_access = acct.ms_access_token.as_deref().is_some_and(|s| !s.is_empty());
        let has_refresh = acct.ms_refresh_token.as_deref().is_some_and(|s| !s.is_empty());
        if !has_access && !has_refresh {
            continue;
        }
        match store_tokens(
            app,
            &acct.uuid,
            acct.ms_access_token.as_deref(),
            acct.ms_refresh_token.as_deref(),
        ) {
            Ok(()) => {
                acct.ms_access_token = None;
                acct.ms_refresh_token = None;
                changed = true;
            }
            Err(e) => {
                eprintln!(
                    "[Accounts] Could not migrate tokens for account {}: {e}. Keeping existing entry in accounts.json.",
                    acct.name
                );
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "crest-tokens-test-{name}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fallback_roundtrip_and_removal() {
        let dir = temp_dir("fb");
        let path = dir.join("tokens.json");
        let mut map = HashMap::new();
        map.insert(
            "uuid-1".to_string(),
            StoredPair {
                access: Some("dummy-a".to_string()),
                refresh: Some("dummy-r".to_string()),
            },
        );
        write_fallback(&path, &map).unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "fallback token file must be 0600");
        }

        let loaded = read_fallback(&path);
        assert_eq!(loaded["uuid-1"].access.as_deref(), Some("dummy-a"));
        assert_eq!(loaded["uuid-1"].refresh.as_deref(), Some("dummy-r"));

        remove_from_fallback(&path, "uuid-1");
        assert!(!path.exists(), "empty fallback file should be removed");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
