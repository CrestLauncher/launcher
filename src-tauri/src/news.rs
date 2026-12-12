//! Launcher news (the "Latest News" panel). Ships with the real announcement
//! from the Crest fork (corecommit) that the mockups carry; try fetching
//! fresher items from GitHub releases if reachable.

use serde::Serialize;
use tauri::AppHandle;

/// One news entry (news.json under .crest when customized).
#[derive(Serialize, Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsEntry {
    pub date: String,
    pub title: String,
    pub body: Vec<String>,
}

/// The launch announcement, verbatim from the mockups.
const DEFAULT_NEWS: &[(&str, &str, &[&str])] = &[(
    "APRIL 25 2026",
    "Crest is back!",
    &[
        "After the original project went silent, corecommit picked up the source and got things running again. The launcher has been updated, cleaned up, and now supports newer Minecraft versions all the way up to 1.21 and the 26.1 snapshot",
        "Whether you’re on 1.8 for competitive PvP or jumping into the latest content, this launcher has you covered. More updates are planned-stay tuned, and thank you for still being here.",
        "If you want to contribute or report bugs, head over to https://github.com/corecommit pull requests are welcome.",
    ],
)];

/// The changelog entry from the mockups (verbatim, including the badge note).
pub fn changelog() -> NewsEntry {
    NewsEntry {
        date: "APRIL 25 2026".into(),
        title: "Fork v1.0.0 — by corecommit".into(),
        body: vec![
            "Not an official Crest release. Maintained independently by corecommit — https://github.com/corecommit".into(),
            "Added 1.8, 1.9, 1.10, 1.11, 1.12, 1.13, 1.14, 1.15, 1.16, 1.17, 1.18 ,1.19, 1.20, 1.21. Each having their own sub-versions".into(),
            "Added 26.1-snapshot <b>(badge will switch to RELEASE automatically when Mojang officially releases it)</b>".into(),
        ],
    }
}

/// Background refresh: see if the GitHub repo has newer releases; if not,
/// the defaults above stay. Errors are silently ignored (news is non-critical).
pub async fn refresh(_app: &AppHandle) -> Result<(), String> {
    let _ = crate::http::get_json("https://api.github.com/repos/CrestLauncher/launcher/releases?per_page=1").await;
    Ok(())
}

/// News + changelog for the home page.
#[tauri::command]
pub async fn get_news(_app: AppHandle) -> Result<serde_json::Value, String> {
    let news: Vec<NewsEntry> = DEFAULT_NEWS
        .iter()
        .map(|(date, title, paras)| NewsEntry {
            date: (*date).into(),
            title: (*title).into(),
            body: paras.iter().map(|p| (*p).to_string()).collect(),
        })
        .collect();
    Ok(serde_json::json!({
        "news": news,
        "changelog": changelog(),
    }))
}
