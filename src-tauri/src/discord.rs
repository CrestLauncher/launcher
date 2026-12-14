//! Discord Rich Presence (optional; settings.discord).
//!
//! Uses the `discord-rich-presence` IPC client over Discord's local
//! named pipe. The application ID is intentionally left empty: with
//! no ID configured every function here is a no-op. Set
//! `DISCORD_APP_ID` to your Discord application's ID (and upload
//! assets in the Discord developer portal) to enable the feature.
//! Any connection failure (Discord not running, IPC unavailable) is
//! swallowed silently so launching is never delayed or blocked.

use discord_rich_presence::activity::{Activity, Assets, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use std::sync::Mutex;

pub const DISCORD_APP_ID: &str = "1582042377877721220";

static CLIENT: Mutex<Option<DiscordIpcClient>> = Mutex::new(None);

fn enabled() -> bool {
    !DISCORD_APP_ID.is_empty()
}

/// Clear the current presence and disconnect. Blocking (brief IPC
/// IO) — call from synchronous contexts or via `clear_presence_async`.
pub fn clear_presence() {
    if !enabled() {
        return;
    }
    let taken = CLIENT.lock().map(|mut g| g.take()).unwrap_or(None);
    if let Some(mut client) = taken {
        let _ = client.clear_activity();
        // Dropping the client closes the IPC pipe.
    }
}

pub async fn clear_presence_async() {
    let _ = tokio::task::spawn_blocking(clear_presence).await;
}

static APP_START: std::sync::OnceLock<i64> = std::sync::OnceLock::new();

fn app_start_unix() -> i64 {
    *APP_START.get_or_init(|| chrono::Utc::now().timestamp())
}

/// Idle presence shown while no game is running ("In launcher").
pub async fn set_idle_presence() {
    set_game_presence("Crest Launcher", "In launcher", app_start_unix()).await;
}

/// After a game exits: back to idle presence (or clear entirely
/// when the setting has been turned off in the meantime).
pub async fn restore_idle_presence() {
    let on = crate::state::State::global()
        .settings
        .read()
        .await
        .discord;
    if on {
        set_idle_presence().await;
    } else {
        clear_presence_async().await;
    }
}

fn set_presence_blocking(details: &str, state: &str, started_unix: i64) {
    if !enabled() {
        return;
    }
    let Ok(mut guard) = CLIENT.lock() else {
        return;
    };
    if guard.is_none() {
        let mut client = match DiscordIpcClient::new(DISCORD_APP_ID) {
            Ok(c) => c,
            Err(_) => return,
        };
        if client.connect().is_err() {
            return; // Discord not running: fail silently.
        }
        *guard = Some(client);
    }
    // Art assets uploaded in the Discord developer portal:
    // crest_logo (large cover) + minecraft (small overlay icon).
    let assets = Assets::new()
        .large_image("crest_logo")
        .large_text("Crest Launcher")
        .small_image("minecraft")
        .small_text(state);
    let activity = Activity::new()
        .details(details)
        .state(state)
        .assets(assets)
        .timestamps(Timestamps::new().start(started_unix));
    if let Some(client) = guard.as_mut() {
        let _ = client.set_activity(activity);
    }
}

/// Show "Minecraft <version>" with the loader/profile as state and
/// elapsed time from `started_unix`. Never blocks the caller on IPC
/// connection attempts beyond a quick spawn_blocking hop.
pub async fn set_game_presence(details: &str, state: &str, started_unix: i64) {
    if !enabled() {
        return;
    }
    let details = details.to_string();
    let state = state.to_string();
    let _ = tokio::task::spawn_blocking(move || {
        set_presence_blocking(&details, &state, started_unix)
    })
    .await;
}
