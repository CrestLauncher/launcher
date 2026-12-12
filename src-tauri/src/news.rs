//! Launcher news + changelog.
//!
//! The Latest News panel ships the fork announcement from the mockups.
//! The Changelog panel is populated from GitHub releases of
//! CrestLauncher/launcher when reachable (fetched in the background at
//! startup, cached in memory, newest first, and pushed to the UI via
//! "news://updated" so the panel's Newer/Older pager can page through
//! them); offline or on any fetch/parse failure the built-in defaults stay.

use serde::Serialize;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;

const RELEASES_URL: &str =
    "https://api.github.com/repos/CrestLauncher/launcher/releases?per_page=10";

/// One news entry (also used for the changelog panel).
#[derive(Serialize, Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsEntry {
    pub date: String,
    pub title: String,
    pub body: Vec<String>,
}

/// Fetched GitHub releases (newest first), mapped to changelog entries.
fn release_cache() -> &'static RwLock<Vec<NewsEntry>> {
    static CACHE: OnceLock<RwLock<Vec<NewsEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(Vec::new()))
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

fn default_news() -> Vec<NewsEntry> {
    DEFAULT_NEWS
        .iter()
        .map(|(date, title, paras)| NewsEntry {
            date: (*date).into(),
            title: (*title).into(),
            body: paras.iter().map(|p| (*p).to_string()).collect(),
        })
        .collect()
}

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

/// Current payload for the frontend: default news + fetched changelogs
/// (newest first; falls back to the single built-in entry). `changelog`
/// mirrors the first entry for older consumers.
async fn payload() -> serde_json::Value {
    let fetched = release_cache().read().await.clone();
    let changelogs = if fetched.is_empty() {
        vec![changelog()]
    } else {
        fetched
    };
    let first = changelogs.first().cloned().unwrap_or_else(changelog);
    serde_json::json!({
        "news": default_news(),
        "changelog": first,
        "changelogs": changelogs,
    })
}

/// Background refresh: fetch the newest GitHub release and turn it into
/// the changelog entry. On success the UI is notified via
/// "news://updated" with the same payload `get_news` returns. Errors are
/// reported to the caller (startup ignores them; defaults stay).
pub async fn refresh(app: &AppHandle) -> Result<(), String> {
    let entries = fetch_changelogs().await?;
    *release_cache().write().await = entries;
    let _ = app.emit("news://updated", payload().await);
    Ok(())
}

/// Fetch + map every non-draft GitHub release (newest first, as returned
/// by the API). Falls back to the first entry if filtering empties the list.
async fn fetch_changelogs() -> Result<Vec<NewsEntry>, String> {
    let value = tokio::time::timeout(Duration::from_secs(10), crate::http::get_json(RELEASES_URL))
        .await
        .map_err(|_| format!("Timed out fetching {RELEASES_URL}"))??;
    let releases = value
        .as_array()
        .ok_or_else(|| "GitHub releases response was not a list".to_string())?;
    if releases.is_empty() {
        return Err("No GitHub releases found".to_string());
    }
    let mut entries: Vec<NewsEntry> = releases
        .iter()
        .filter(|r| r["draft"].as_bool() != Some(true))
        .map(release_to_entry)
        .collect();
    if entries.is_empty() {
        if let Some(first) = releases.first() {
            entries.push(release_to_entry(first));
        }
    }
    Ok(entries)
}

fn release_to_entry(release: &serde_json::Value) -> NewsEntry {
    let tag = release["tag_name"].as_str().unwrap_or("").trim().to_string();
    let name = release["name"].as_str().unwrap_or("").trim().to_string();
    let title = if !name.is_empty() {
        name
    } else if !tag.is_empty() {
        tag.clone()
    } else {
        "Changelog".to_string()
    };
    let published = release["published_at"]
        .as_str()
        .or_else(|| release["created_at"].as_str())
        .unwrap_or("");
    let body_md = release["body"].as_str().unwrap_or("");
    let html_url = release["html_url"].as_str().unwrap_or("").trim();

    let mut body: Vec<String> = body_md
        .lines()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty() && *line != "```")
        .take(40)
        .map(markdown_line_to_html)
        .filter(|line| !line.is_empty())
        .collect();
    if body.is_empty() {
        body.push("No changelog notes were provided for this release.".to_string());
    }
    if !html_url.is_empty() && !body_md.contains(html_url) {
        let escaped = escape_html(html_url);
        body.push(format!("<a href=\"{escaped}\">{escaped}</a>"));
    }

    NewsEntry {
        date: format_release_date(published),
        title,
        body,
    }
}

/// "2026-12-08T..." -> "DECEMBER 8 2026" (the mockup date style).
fn format_release_date(published: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September",
        "October", "November", "December",
    ];
    let date_part = published.get(..10).unwrap_or(published);
    let mut parts = date_part.split('-');
    let (year, month, day) = match (parts.next(), parts.next(), parts.next()) {
        (Some(y), Some(m), Some(d)) => (y, m, d),
        _ => return published.trim().to_uppercase(),
    };
    let month_idx: usize = match month.parse::<usize>() {
        Ok(n) if (1..=12).contains(&n) => n - 1,
        _ => return date_part.trim().to_uppercase(),
    };
    let day = day.trim_start_matches('0');
    let day = if day.is_empty() { "0" } else { day };
    format!("{} {} {}", MONTHS[month_idx], day, year).to_uppercase()
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Wrap bare http(s) URLs and `[text](url)` links in anchors. Input must
/// already be HTML-escaped (URLs then contain `&amp;`, valid in hrefs).
fn linkify_escaped(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while !rest.is_empty() {
        // Markdown link: [text](https://...)
        if let Some(after_bracket) = rest.strip_prefix('[') {
            if let Some(close) = after_bracket.find("](") {
                let text = &after_bracket[..close];
                let after = &after_bracket[close + 2..];
                if let Some(end) = after.find(')') {
                    let url = &after[..end];
                    if url.starts_with("https://") || url.starts_with("http://") {
                        out.push_str(&format!("<a href=\"{url}\">{text}</a>"));
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }
        // Bare URL.
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '<' || c == '"' || c == '\'' || c == ')')
                .unwrap_or(rest.len());
            let raw = &rest[..end];
            let url = raw.trim_end_matches(|c| ".,;:!?".contains(c));
            let trailing = &raw[url.len()..];
            out.push_str(&format!("<a href=\"{url}\">{url}</a>{trailing}"));
            rest = &rest[end..];
            continue;
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

/// `**bold**` -> `<b>bold</b>` on already-escaped/linkified text.
fn bold_escaped(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("**") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("**") {
            Some(end) => {
                out.push_str("<b>");
                out.push_str(&after[..end]);
                out.push_str("</b>");
                rest = &after[end + 2..];
            }
            None => {
                out.push_str("**");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// One GitHub release-body line -> one changelog `<li>` HTML snippet.
/// Headings become bold, list markers are stripped (the UI draws bullets),
/// inline code ticks are dropped, raw HTML is escaped, and links/URLs
/// become anchors.
fn markdown_line_to_html(line: &str) -> String {
    let mut text = line.trim();
    let heading = text.starts_with('#');
    if heading {
        text = text.trim_start_matches('#').trim();
    }
    if let Some(rest) = text
        .strip_prefix("- ")
        .or_else(|| text.strip_prefix("* "))
        .or_else(|| text.strip_prefix("+ "))
    {
        text = rest.trim();
    } else {
        // Numbered list: "1. ..." / "1) ..."
        let digits = text.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            let rest = &text[digits..];
            if let Some(stripped) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
                text = stripped.trim();
            }
        }
    }
    let text = text.replace('`', "");
    let html = bold_escaped(&linkify_escaped(&escape_html(&text)));
    if heading {
        format!("<b>{html}</b>")
    } else {
        html
    }
}

/// News + changelog for the home page. Returns the cached fetched
/// changelog when available, otherwise the built-in defaults (the
/// background `refresh` pushes an update when the fetch lands).
#[tauri::command]
pub async fn get_news(_app: AppHandle) -> Result<serde_json::Value, String> {
    Ok(payload().await)
}

#[cfg(test)]
mod tests {
    use super::{format_release_date, markdown_line_to_html};

    #[test]
    fn release_date_format() {
        assert_eq!(format_release_date("2026-12-08T17:00:00Z"), "DECEMBER 8 2026");
        assert_eq!(format_release_date("2026-04-25T00:00:00Z"), "APRIL 25 2026");
        assert_eq!(format_release_date(""), "");
    }

    #[test]
    fn markdown_lines_become_safe_html() {
        assert_eq!(markdown_line_to_html("- Added **things**"), "Added <b>things</b>");
        assert_eq!(
            markdown_line_to_html("## What's new"),
            "<b>What's new</b>"
        );
        assert_eq!(
            markdown_line_to_html("See [docs](https://example.com/a?x=1&y=2) now"),
            "See <a href=\"https://example.com/a?x=1&amp;y=2\">docs</a> now"
        );
        assert_eq!(
            markdown_line_to_html("Visit https://example.com/x."),
            "Visit <a href=\"https://example.com/x\">https://example.com/x</a>."
        );
        assert_eq!(
            markdown_line_to_html("<script>alert(1)</script>"),
            "&lt;script&gt;alert(1)&lt;/script&gt;"
        );
        assert_eq!(markdown_line_to_html("1. First `item`"), "First item");
    }
}
