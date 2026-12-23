//! Shared types, constants, and path/version helpers for Modrinth integration.

use serde::Serialize;
use tauri::AppHandle;

pub const MODRINTH: &str = "https://api.modrinth.com/v2";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModResult {
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    pub tags: Vec<String>,
    pub downloads: String,
    pub likes: String,
    pub updated: String,
    pub icon_url: Option<String>,
    pub slug: String,
    pub loaders: Vec<String>,
    pub versions: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DepInfo {
    pub project_id: String,
    pub dependency_type: String,
    pub version_id: Option<String>,
    pub file_name: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct ModVersionInfo {
    pub(super) version_id: String,
    pub(super) project_id: String,
    pub(super) version_number: String,
    pub(super) name: String,
    pub(super) game_versions: Vec<String>,
    pub(super) loaders: Vec<String>,
    pub(super) dependencies: Vec<DepInfo>,
    pub(super) file_name: String,
    pub(super) url: String,
    pub(super) sha1: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct InstalledModInfo {
    pub(super) file: String,
    pub(super) size: u64,
    pub(super) sha1: Option<String>,
    pub(super) project_id: Option<String>,
    pub(super) version_id: Option<String>,
    pub(super) version_number: Option<String>,
    pub(super) name: Option<String>,
    pub(super) game_versions: Vec<String>,
    pub(super) loaders: Vec<String>,
    pub(super) dependencies: Vec<DepInfo>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PreflightIssue {
    pub kind: String, // duplicate | wrong-loader | wrong-version | incompatible | missing-dep
    pub severity: String, // "hard" | "warning"
    pub mod_file: String,
    pub project_id: Option<String>,
    pub message: String,
    pub fix: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MissingDep {
    pub project_id: String,
    pub name: String,
    pub dependency_type: String,
    pub required_by: Vec<String>,
    pub version_id: Option<String>,
    pub version_number: Option<String>,
    pub file_name: Option<String>,
    pub url: Option<String>,
    pub sha1: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub file: String,
    pub project_id: String,
    pub name: String,
    pub old_version: String,
    pub new_version: String,
    pub new_version_id: String,
    pub new_file_name: String,
    pub new_url: String,
    pub sha1: Option<String>,
    pub dependencies: Vec<DepInfo>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModPreflight {
    pub issues: Vec<PreflightIssue>,
    pub missing: Vec<MissingDep>,
    pub updates: Vec<UpdateInfo>,
    pub block_conflict: bool,
}

#[derive(Clone, Debug)]
pub(super) struct DepRequest {
    pub(super) project_id: String,
    pub(super) version_id: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct MissingRaw {
    pub(super) project_id: String,
    pub(super) version_id: Option<String>,
    pub(super) dependency_type: String,
    pub(super) required_by: Vec<String>,
}

pub(super) fn str_array(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

pub(super) fn sha1_hex(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    hex::encode(Sha1::digest(bytes))
}

pub(super) fn loader_slug(kind: crate::loaders::LoaderKind) -> &'static str {
    match kind {
        crate::loaders::LoaderKind::Fabric => "fabric",
        crate::loaders::LoaderKind::Forge => "forge",
        crate::loaders::LoaderKind::NeoForge => "neoforge",
        crate::loaders::LoaderKind::None => "",
    }
}

pub(super) async fn resolve_selection(
    app: &AppHandle,
    loader: Option<String>,
    addon: Option<String>,
) -> Result<(crate::loaders::LoaderKind, bool), String> {
    let settings = crate::state::State::global()
        .settings
        .read()
        .await
        .clone();
    let _ = app;
    let profile = loader
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&settings.selected_loader);
    let addon_s = addon
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&settings.selected_addon);
    let kind = crate::loaders::resolve_selection(profile, addon_s)?;
    Ok((kind, settings.deps))
}

/// Filenames from Modrinth are untrusted: keep only the final path
/// component and require a .jar name.
pub(super) fn safe_file_name(name: &str) -> Result<String, String> {
    let base = std::path::Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if base.is_empty() || base == "." || base == ".." || !base.to_ascii_lowercase().ends_with(".jar") {
        return Err(format!("Refusing unsafe mod filename: {name}"));
    }
    Ok(base.to_string())
}

/// Like safe_file_name but also allows .zip — datapack and
/// resource-pack files are zips, mods are jars.
pub(super) fn safe_download_name(name: &str) -> Result<String, String> {
    let base = std::path::Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let lower = base.to_ascii_lowercase();
    if base.is_empty()
        || base == "."
        || base == ".."
        || !(lower.ends_with(".jar") || lower.ends_with(".zip"))
    {
        return Err(format!("Refusing unsafe download filename: {name}"));
    }
    Ok(base.to_string())
}
