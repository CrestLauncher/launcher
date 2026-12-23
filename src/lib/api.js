// Thin typed wrappers over Tauri invoke(). One function per backend command.

import { invoke } from "@tauri-apps/api/core";

// Releases only — the picker no longer offers snapshots/pre-releases.
export async function listVersions() {
  return invoke("list_versions");
}
export async function installVersion(versionId) {
  return invoke("install_version", { versionId });
}
export async function cancelInstall() {
  return invoke("cancel_install");
}
export async function installedVersions() {
  return invoke("installed_versions");
}
export async function deleteInstance(versionId) {
  return invoke("delete_instance", { versionId });
}

export async function launchGame(versionId, loader, addon) {
  return invoke("launch_game", { versionId, loader: loader ?? null, addon: addon ?? null });
}
export async function gameRunning() {
  return invoke("game_running");
}
export async function killGame() {
  return invoke("kill_game");
}

export async function searchMods(q, opts = {}) {
  return invoke("search_mods", {
    query: q ?? "",
    projectType: opts.projectType ?? null,
    gameVersion: opts.gameVersion ?? null,
    loaders: opts.loaders ?? null,
    excludeLoaders: opts.excludeLoaders ?? null,
    categories: opts.categories ?? null,
    excludeCategories: opts.excludeCategories ?? null,
    facetGroups: opts.facetGroups ?? null,
    environment: opts.environment ?? null,
    sort: opts.sort ?? null,
    offset: opts.offset ?? 0,
    limit: opts.limit ?? null,
  });
}
export async function getFacets() {
  return invoke("get_facets");
}
export async function listInstalledMods(version) {
  return invoke("list_installed_mods", { version });
}
export async function installMod(project, version, loaders) {
  return invoke("install_mod", { project, version, loaders: loaders ?? null });
}
export async function uninstallMod(version, file) {
  return invoke("uninstall_mod", { version, file });
}
export async function modPreflight(version, loader, addon) {
  return invoke("mod_preflight", { version, loader: loader ?? null, addon: addon ?? null });
}
export async function installMissingDeps(version, loader, addon) {
  return invoke("install_missing_deps", { version, loader: loader ?? null, addon: addon ?? null });
}
export async function applyModUpdates(version, loader, addon) {
  return invoke("apply_mod_updates", { version, loader: loader ?? null, addon: addon ?? null });
}
export async function installProjectFile(project, version, destSubdir) {
  return invoke("install_project_file", { project, version, destSubdir });
}
export async function installModpack(project, version) {
  return invoke("install_modpack", { project, version: version ?? null });
}

export async function searchSkins(mode, query, page) {
  return invoke("search_skins", { mode, query, page: page ?? 1 });
}
export async function profileSkin(username) {
  return invoke("profile_skin", { username });
}
export async function applySkin(name, skinUrl, accountId) {
  return invoke("apply_skin", { name, skinUrl, accountId });
}
export async function uploadSkin(path) {
  return invoke("upload_skin", { path });
}
export async function saveSkinPreview(dataUrl, accountId) {
  return invoke("save_skin_preview", { dataUrl, accountId });
}

export async function listAccounts() {
  return invoke("list_accounts");
}
export async function addOffline(name) {
  return invoke("add_offline", { name });
}
export async function beginMicrosoft() {
  return invoke("begin_microsoft");
}
export async function pollMicrosoft(handle) {
  return invoke("poll_microsoft", { handle });
}
export async function cancelMicrosoft(handle) {
  return invoke("cancel_microsoft", { handle });
}
export async function renameAccount(id, name) {
  return invoke("rename_account", { id, name });
}
export async function deleteAccount(id) {
  return invoke("delete_account", { id });
}
export async function selectAccount(id) {
  return invoke("select_account", { id });
}
export async function skinFace(name) {
  return invoke("skin_face", { name });
}

export async function skinTexture(url) {
  return invoke("skin_texture", { url });
}

export async function recentServers() {
  return invoke("recent_servers");
}
export async function addRecentServer(name, address, players = "", tags = "", icon = "") {
  return invoke("add_recent_server", { name, address, players, tags, icon: icon || null });
}
export async function pingServer(address) {
  return invoke("ping_server", { address });
}
export async function browseServers(tags, query, page) {
  return invoke("browse_servers", { tags, query, page: page ?? 1 });
}

export async function analyticsConfigured() {
  return invoke("analytics_configured");
}
export async function badgeConfigured() {
  return invoke("badge_configured");
}
export async function getStartupWarnings() {
  return invoke("get_startup_warnings");
}
export async function getSettings() {
  return invoke("get_settings");
}
export async function setSettings(patch) {
  return invoke("set_settings", { patch });
}
export async function resetSettings() {
  return invoke("reset_settings");
}
export async function detectJava() {
  return invoke("detect_java");
}
export async function systemMemory() {
  return invoke("system_memory");
}
export async function openLogsFolder() {
  return invoke("open_logs_folder");
}
export async function openFolder(path) {
  return invoke("open_folder", { path });
}
export async function openTerminal(path) {
  return invoke("open_terminal", { path });
}
export async function clearCache() {
  return invoke("clear_cache");
}

export async function getNews() {
  return invoke("get_news");
}
export async function checkForUpdate() {
  return invoke("check_for_update");
}
export async function applyUpdate() {
  return invoke("apply_update");
}
export async function ensurePerformancePreset(version, loader, addon) {
  return invoke("ensure_performance_preset", { version, loader: loader ?? null, addon: addon ?? null });
}
export async function ensureEssentialsPreset(version, loader, addon) {
  return invoke("ensure_essentials_preset", { version, loader: loader ?? null, addon: addon ?? null });
}
export async function toggleDevtools() {
  return invoke("toggle_devtools");
}
