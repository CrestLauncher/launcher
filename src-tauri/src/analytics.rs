//! Tiny opt-in anonymous usage heartbeat.
//!
//! Only sends a random install UUID v4 to `CREST_ANALYTICS_URL/ping` after the
//! user explicitly opts in. Never sends usernames, Minecraft UUIDs, or tokens.

use crate::http;
use crate::state;
use serde_json::{json, Value};
use tauri::AppHandle;

/// Set by the CREST_ANALYTICS_URL repository variable at build time.
const ANALYTICS_URL: Option<&str> = option_env!("CREST_ANALYTICS_URL");

/// True when the build was configured with a CREST_ANALYTICS_URL endpoint.
pub fn is_configured() -> bool {
    ANALYTICS_URL.map(str::trim).is_some_and(|u| !u.is_empty())
}

#[tauri::command]
pub fn analytics_configured() -> bool {
    is_configured()
}

fn ping_url(base: &str) -> String {
    format!("{}/ping", base.trim().trim_end_matches('/'))
}

fn build_payload(id: &str) -> Value {
    json!({ "id": id })
}

/// Send one anonymous heartbeat in the background if configured and opted in.
pub fn spawn_ping(app: AppHandle) {
    let Some(base) = ANALYTICS_URL.map(str::trim).filter(|u| !u.is_empty()) else {
        return;
    };
    let url = ping_url(base);
    tokio::spawn(async move {
        let id = {
            let st = state::State::global();
            let mut s = st.settings.write().await;
            if !s.analytics {
                return;
            }
            if s.analytics_id.trim().is_empty() {
                s.analytics_id = uuid::Uuid::new_v4().to_string();
                let _ = state::save_settings(&app, &s).await;
            }
            s.analytics_id.clone()
        };
        let _ = http::client()
            .post(&url)
            .json(&build_payload(&id))
            .send()
            .await;
    });
}

#[tauri::command]
pub async fn send_analytics_ping(app: AppHandle) {
    spawn_ping(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_contains_only_random_id() {
        let id = uuid::Uuid::new_v4().to_string();
        let p = build_payload(&id);
        let obj = p.as_object().unwrap();
        assert_eq!(obj.len(), 1);
        assert_eq!(obj.get("id").and_then(|v| v.as_str()), Some(id.as_str()));
    }

    #[test]
    fn ping_url_strips_trailing_slash() {
        assert_eq!(
            ping_url("https://crest.example.workers.dev/"),
            "https://crest.example.workers.dev/ping"
        );
        assert_eq!(
            ping_url("https://crest.example.workers.dev"),
            "https://crest.example.workers.dev/ping"
        );
    }
}
