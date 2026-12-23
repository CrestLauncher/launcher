//! Crest Launcher — Tauri backend entry point.
//!
//! All heavy work (downloads, game process management, network protocols)
//! lives in Rust; the Svelte UI only renders state and calls commands.

mod accounts;
mod analytics;
mod badge;
mod discord;
mod events;
mod http;
mod launch;
mod loaders;
mod md5;
mod mods;
mod news;
mod paths;
mod servers;
mod settings;
mod skins;
mod state;
mod tokens;
mod updater;
mod versions;

/// Where the launcher keeps everything: <home>/.crest
pub fn crest_root(app: &tauri::AppHandle) -> std::path::PathBuf {
    paths::crest_root(app)
}

fn args_include_flag<I>(args: I, flag: &str) -> bool
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    args.into_iter().any(|arg| arg.as_ref() == flag)
}

fn dev_mode_enabled() -> bool {
    tauri::is_dev()
        || args_include_flag(
            std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()),
            "--dev",
        )
}

/// Exit the smoke-test process without running atexit handlers.
/// `std::process::exit` segfaulted inside WebKitGTK's atexit cleanup in CI
/// (after printing PASS), turning a successful run into a failure.
fn smoke_exit(code: i32) -> ! {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    extern "C" {
        fn _exit(status: i32) -> !;
    }
    unsafe { _exit(code) }
}

/// CI smoke mode (`--launch-smoke-test`, see .github/workflows/launch-mc.yml):
/// launch a version, verify the game process stays alive, then exit 0/1.
fn launch_smoke_test_enabled() -> bool {
    args_include_flag(
        std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()),
        "--launch-smoke-test",
    )
}

/// Responsive UI scale: the webview zoom follows the window size relative
/// to the 1280x800 design baseline, clamped so the UI never gets squeezed
/// unreadable on small windows or blown up on huge ones. Quantized to
/// 0.05 steps so dragging the window doesn't repaint on every pixel.
fn zoom_for_logical_size(width: f64, height: f64) -> f64 {
    let raw = (width / 1280.0).min(height / 800.0).clamp(0.9, 1.0);
    (raw * 20.0).round() / 20.0
}

/// Toggle WebView devtools, but only for a `--dev` launch (or `tauri dev`).
/// The frontend suppresses the native context menu and the default
/// devtools shortcuts; F12 is the only path in. The Tauri `devtools`
/// feature is always enabled in Cargo.toml, so the API exists in release
/// builds too — the runtime `--dev` check above is the real gate.
#[tauri::command]
fn toggle_devtools(app: tauri::AppHandle) -> bool {
    if !dev_mode_enabled() {
        return false;
    }

    use tauri::Manager;

    let Some(window) = app.get_webview_window("main") else {
        return false;
    };

    if window.is_devtools_open() {
        window.close_devtools();
        false
    } else {
        window.open_devtools();
        true
    }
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
            // Opt-in anonymous active-user ping (no-op unless configured and enabled).
            analytics::spawn_ping(app.handle().clone());
            // Idle Discord presence until a game launches (the game
            // presence replaces it, and exit restores it again).
            tauri::async_runtime::spawn(async {
                let on = state::State::global().settings.read().await.discord;
                if on {
                    discord::set_idle_presence().await;
                }
            });
            // Responsive UI zoom: scale the webview with the window size
            // (clamped in zoom_for_logical_size) so layouts stay readable
            // at the minimum window size and don't balloon when maximized.
            use tauri::Manager;
            if let Some(window) = app.get_webview_window("main") {
                let apply_zoom = |window: &tauri::WebviewWindow, width: u32, height: u32| {
                    let scale_factor = window.scale_factor().unwrap_or(1.0).max(0.01);
                    let _ = window.set_zoom(zoom_for_logical_size(
                        width as f64 / scale_factor,
                        height as f64 / scale_factor,
                    ));
                };
                // Clamp the initial window to the active monitor so smaller
                // screens never start with an oversized or clipped window.
                if let Ok(Some(monitor)) = window.current_monitor() {
                    let scale = monitor.scale_factor().max(0.01);
                    let mon_w = monitor.size().width as f64 / scale;
                    let mon_h = monitor.size().height as f64 / scale;
                    if let Ok(cur) = window.outer_size() {
                        let win_scale = window.scale_factor().unwrap_or(scale).max(0.01);
                        let cur_w = cur.width as f64 / win_scale;
                        let cur_h = cur.height as f64 / win_scale;
                        let fit_w = cur_w.min(mon_w);
                        let fit_h = cur_h.min(mon_h);
                        if fit_w < cur_w || fit_h < cur_h {
                            if mon_w < 1100.0 || mon_h < 650.0 {
                                let _ = window.set_min_size(Some(tauri::LogicalSize::new(
                                    1100.0_f64.min(mon_w),
                                    650.0_f64.min(mon_h),
                                )));
                            }
                            let _ = window.set_size(tauri::LogicalSize::new(fit_w, fit_h));
                            let _ = window.center();
                        }
                    }
                }
                if let Ok(size) = window.inner_size() {
                    apply_zoom(&window, size.width, size.height);
                }
                let event_window = window.clone();
                let last_zoom = std::sync::Arc::new(std::sync::Mutex::new(-1.0));
                window.on_window_event(move |event| {
                    if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                        crate::discord::clear_presence();
                        // Closing the window must actually terminate the
                        // launcher. Tauri can keep the process (and any
                        // in-flight install/download) alive after the last
                        // window is gone — which let a launch that was midway
                        // through the loader install spawn Minecraft minutes
                        // after the user thought the launcher was closed.
                        // The game is a separate process and is not killed.
                        event_window.app_handle().exit(0);
                    }
                    if let tauri::WindowEvent::Resized(size) = event {
                        let zoom = {
                            let scale_factor =
                                event_window.scale_factor().unwrap_or(1.0).max(0.01);
                            zoom_for_logical_size(
                                size.width as f64 / scale_factor,
                                size.height as f64 / scale_factor,
                            )
                        };
                        let mut last = last_zoom.lock().unwrap_or_else(|e| e.into_inner());
                        if (*last - zoom).abs() > f64::EPSILON {
                            *last = zoom;
                            drop(last);
                            let _ = event_window.set_zoom(zoom);
                        }
                    }
                });
            }
            // CI smoke test (--launch-smoke-test, launch-mc.yml): launch a
            // version, require the process to stay alive for 180s, exit 0/1.
            if launch_smoke_test_enabled() {
                let smoke_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let version = std::env::var("CREST_LAUNCH_TEST_VERSION")
                        .ok()
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty())
                        .unwrap_or_else(|| "1.21.5".to_string());
                    eprintln!("[smoke-test] launching {version} ...");
                    let test_loader = std::env::var("CREST_LAUNCH_TEST_LOADER")
                        .ok()
                        .filter(|s| !s.trim().is_empty());
                    let test_addon = std::env::var("CREST_LAUNCH_TEST_ADDON")
                        .ok()
                        .filter(|s| !s.trim().is_empty());
                    match crate::launch::launch_game_inner(
                        smoke_handle.clone(),
                        version.clone(),
                        test_loader,
                        test_addon,
                    )
                    .await
                    {
                        Ok(_) => {
                            for _ in 0..36 {
                                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                                match tokio::time::timeout(
                                    std::time::Duration::from_secs(5),
                                    crate::launch::is_game_running(),
                                )
                                .await
                                {
                                    Ok(true) => {}
                                    Ok(false) => {
                                        eprintln!("[smoke-test] FAIL: game exited early");
                                        smoke_exit(1);
                                    }
                                    Err(_) => {
                                        eprintln!("[smoke-test] FAIL: timed out checking game process");
                                        smoke_exit(1);
                                    }
                                }
                            }
                            eprintln!("[smoke-test] PASS: {version} stayed running for 180s");
                            let _ = crate::launch::kill_game().await;
                            smoke_exit(0);
                        }
                        Err(e) => {
                            eprintln!("[smoke-test] FAIL: {e}");
                            smoke_exit(1);
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // versions
            versions::list_versions,
            versions::install_version,
            versions::cancel_install,
            versions::installed_versions,
            versions::delete_instance,
            // launch
            launch::launch_game,
            launch::game_running,
            launch::kill_game,
            // mods
            mods::search::search_mods,
            mods::install::list_installed_mods,
            mods::install::install_mod,
            mods::install::uninstall_mod,
            mods::search::get_facets,
            mods::updates::mod_preflight,
            mods::install::install_missing_deps,
            mods::updates::apply_mod_updates,
            mods::install::install_project_file,
            mods::modpacks::install_modpack,
            // skins
            skins::search_skins,
            skins::profile_skin,
            skins::apply_skin,
            skins::upload_skin,
            skins::save_skin_preview,
            // accounts
            accounts::list_accounts,
            accounts::add_offline,
            accounts::rename_account,
            accounts::begin_microsoft,
            accounts::poll_microsoft,
            accounts::cancel_microsoft,
            accounts::delete_account,
            accounts::select_account,
            accounts::skin_face,
            accounts::skin_texture,
            // updater
            updater::check_for_update,
            updater::apply_update,
            mods::updates::ensure_performance_preset,
            mods::updates::ensure_essentials_preset,
            // servers
            servers::recent_servers,
            servers::add_recent_server,
            servers::ping_server,
            servers::browse_servers,
            // settings & misc
            analytics::analytics_configured,
            analytics::send_analytics_ping,
            badge::badge_configured,
            settings::get_startup_warnings,
            settings::get_settings,
            settings::set_settings,
            settings::reset_settings,
            settings::detect_java,
            settings::system_memory,
            settings::open_logs_folder,
            settings::open_folder,
            settings::open_terminal,
            settings::clear_cache,
            news::get_news,
            // devtools (F12; only active with --dev / tauri dev)
            toggle_devtools
        ])
        .run(tauri::generate_context!())
        .expect("error while running Crest Launcher");
}

#[cfg(test)]
mod tests {
    use super::{args_include_flag, zoom_for_logical_size};

    #[test]
    fn detects_dev_flag() {
        assert!(args_include_flag(["crest-launcher", "--dev"], "--dev"));
        assert!(args_include_flag(["crest-launcher", "--other", "--dev"], "--dev"));
        assert!(!args_include_flag(["crest-launcher"], "--dev"));
        assert!(!args_include_flag(["crest-launcher", "--devtools"], "--dev"));
        assert!(!args_include_flag(["crest-launcher", "--dev=1"], "--dev"));
        assert!(args_include_flag(
            ["crest-launcher", "--launch-smoke-test"],
            "--launch-smoke-test"
        ));
    }

    #[test]
    fn zoom_is_clamped_and_quantized() {
        assert_eq!(zoom_for_logical_size(1280.0, 800.0), 1.0);
        assert_eq!(zoom_for_logical_size(1180.0, 700.0), 0.9);
        assert_eq!(zoom_for_logical_size(3840.0, 2160.0), 1.0);
        assert_eq!(zoom_for_logical_size(1600.0, 1000.0), 1.0);
    }
}