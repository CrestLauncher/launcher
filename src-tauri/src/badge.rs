//! Registers the launching account for the LIVERY badge.

use crate::events::{self, ConsoleLineKind};
use crate::http;
use serde_json::{json, Value};
use tauri::AppHandle;

/// Set by the CREST_REGISTER_URL repository variable at build time.
const REGISTER_URL: Option<&str> = option_env!("CREST_REGISTER_URL");
const JOIN_URL: &str = "https://sessionserver.mojang.com/session/minecraft/join";

/// True when the build was configured with a CREST_REGISTER_URL endpoint.
pub fn is_configured() -> bool {
    REGISTER_URL.map(str::trim).is_some_and(|u| !u.is_empty())
}

#[tauri::command]
pub fn badge_configured() -> bool {
    is_configured()
}

/// Runs in the background so it never delays or blocks a launch.
pub fn spawn_register(app: AppHandle, name: String, uuid: String, token: Option<String>) {
    let Some(url) = REGISTER_URL.map(str::trim).filter(|u| !u.is_empty()) else {
        return;
    };
    tokio::spawn(async move {
        if let Err(e) = register(url, &name, &uuid, token.as_deref()).await {
            events::log(&app, ConsoleLineKind::Warn, &format!("[Crest Launcher] Badge registration failed: {e}"));
        }
    });
}

async fn register(url: &str, name: &str, uuid: &str, token: Option<&str>) -> Result<(), String> {
    let body: Value = match token {
        // Premium: prove ownership to Mojang. The token is only sent to Mojang.
        Some(token) => {
            let server_id = uuid::Uuid::new_v4().simple().to_string();
            let joined = http::client()
                .post(JOIN_URL)
                .json(&json!({
                    "accessToken": token,
                    "selectedProfile": uuid.replace('-', ""),
                    "serverId": server_id,
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !joined.status().is_success() {
                return Err(format!("Mojang join returned HTTP {}", joined.status()));
            }
            json!({ "username": name, "serverId": server_id })
        }
        None => json!({ "username": name, "offline": true }),
    };
    let resp = http::client().post(url).json(&body).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    Ok(())
}
