//! Crest Launcher — Tauri backend entry point.
//!
//! All heavy work (downloads, game process management, network protocols)
//! lives in Rust; the Svelte UI only renders state and calls commands.

mod accounts;
mod events;
mod http;
mod launch;
mod md5;
mod mods;
mod news;
mod paths;
mod servers;
mod settings;
mod skins;
mod state;
mod versions;

/// Where the launcher keeps everything: <home>/.crest
pub fn crest_root(app: &tauri::AppHandle) -> std::path::PathBuf {
    paths::crest_root(app)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            state::init(&handle);
            // Create the root data tree on first run.
            paths::ensure_dirs(&handle)?;
            // Kick off a background refresh of the version manifest so the
            // picker opens instantly; a command-level cache handles misses.
            let h2 = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let _ = versions::refresh_manifest(&h2).await;
                let _ = news::refresh(&h2).await;
            });
            // DevTools: always open in debug builds; in release builds set
            // CREST_DEVTOOLS=1 to get them (for inspecting the webview).
            #[cfg(debug_assertions)]
            let open_devtools = true;
            #[cfg(not(debug_assertions))]
            let open_devtools = std::env::var("CREST_DEVTOOLS").ok().as_deref() == Some("1");
            if open_devtools {
                use tauri::Manager;
                if let Some(w) = app.get_webview_window("main") {
                    w.open_devtools();
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // versions
            versions::list_versions,
            versions::install_version,
            versions::installed_versions,
            versions::delete_instance,
            // launch
            launch::launch_game,
            launch::game_running,
            launch::kill_game,
            // mods
            mods::search_mods,
            mods::list_installed_mods,
            mods::install_mod,
            mods::uninstall_mod,
            mods::get_facets,
            // skins
            skins::search_skins,
            skins::profile_skin,
            skins::apply_skin,
            skins::upload_skin,
            // accounts
            accounts::list_accounts,
            accounts::add_offline,
            accounts::begin_microsoft,
            accounts::poll_microsoft,
            accounts::cancel_microsoft,
            accounts::delete_account,
            accounts::select_account,
            accounts::skin_face,
            // servers
            servers::recent_servers,
            servers::add_recent_server,
            servers::ping_server,
            servers::browse_servers,
            // settings & misc
            settings::get_settings,
            settings::set_settings,
            settings::reset_settings,
            settings::detect_java,
            settings::open_logs_folder,
            settings::clear_cache,
            news::get_news
        ])
        .run(tauri::generate_context!())
        .expect("error while running Crest Launcher");
}
