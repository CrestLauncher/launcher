//! Launcher news + changelog.
//!
//! The Latest News panel is populated from the repository's news.json
//! (fetched in the background at startup like the changelog, newest
//! first; editable on GitHub without an app update). The Changelog
//! panel is populated from the repository's CHANGELOG.md (fetched the
//! same way, cached in memory, newest version first, and pushed to
//! the UI via "news://updated" so the panels' Newer/Older pagers can
//! page through the entries); offline or on any fetch/parse failure
//! the built-in defaults stay.

use serde::Serialize;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;

const CHANGELOG_URL: &str =
    "https://raw.githubusercontent.com/CrestLauncher/launcher/main/CHANGELOG.md";
const NEWS_URL: &str =
    "https://raw.githubusercontent.com/CrestLauncher/launcher/main/news.json";

/// One news entry (also used for the changelog panel).
#[derive(Serialize, Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsEntry {
    pub date: String,
    pub title: String,
    pub body: Vec<String>,
}

/// Fetched CHANGELOG.md versions (newest first), mapped to entries.
fn changelog_cache() -> &'static RwLock<Vec<NewsEntry>> {
    static CACHE: OnceLock<RwLock<Vec<NewsEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(Vec::new()))
}

/// Fetched news.json entries (newest first).
fn news_cache() -> &'static RwLock<Vec<NewsEntry>> {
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

/// Current payload for the frontend: fetched news (or the built-in
/// default) + fetched changelogs (newest first; falls back to the
/// single built-in entry). `changelog` mirrors the first entry for
/// older consumers.
async fn payload() -> serde_json::Value {
    let fetched = changelog_cache().read().await.clone();
    let changelogs = if fetched.is_empty() {
        vec![changelog()]
    } else {
        fetched
    };
    let fetched_news = news_cache().read().await.clone();
    let news = if fetched_news.is_empty() {
        default_news()
    } else {
        fetched_news
    };
    let first = changelogs.first().cloned().unwrap_or_else(changelog);
    serde_json::json!({
        "news": news,
        "changelog": first,
        "changelogs": changelogs,
    })
}

/// Background refresh: fetch CHANGELOG.md and turn its version sections
/// into changelog entries. On success the UI is notified via
/// "news://updated" with the same payload `get_news` returns. Errors are
/// reported to the caller (startup ignores them; defaults stay).
pub async fn refresh(app: &AppHandle) -> Result<(), String> {
    let (changelogs, news) = tokio::join!(fetch_changelogs(), fetch_news());
    if let Ok(entries) = changelogs {
        *changelog_cache().write().await = entries;
    }
    if let Ok(entries) = news {
        *news_cache().write().await = entries;
    }
    let _ = app.emit("news://updated", payload().await);
    Ok(())
}

/// Fetch CHANGELOG.md from the repository and parse every version section.
async fn fetch_changelogs() -> Result<Vec<NewsEntry>, String> {
    let text = tokio::time::timeout(
        Duration::from_secs(10),
        crate::http::get_text(CHANGELOG_URL),
    )
    .await
    .map_err(|_| format!("Timed out fetching {CHANGELOG_URL}"))??;
    let mut entries = parse_changelog_markdown(&text);
    if entries.is_empty() {
        return Err(format!("No changelog sections found in {CHANGELOG_URL}"));
    }
    entries.truncate(20);
    Ok(entries)
}

/// Fetch news.json from the repository. Format: a JSON array (newest
/// first) of {"date": "2026-12-16", "title": "...", "body": ["..."]}.
/// Bodies are plain paragraphs (the UI linkifies URLs).
async fn fetch_news() -> Result<Vec<NewsEntry>, String> {
    let v = tokio::time::timeout(
        Duration::from_secs(10),
        crate::http::get_json(NEWS_URL),
    )
    .await
    .map_err(|_| format!("Timed out fetching {NEWS_URL}"))??;
    let mut entries = parse_news_json(&v);
    if entries.is_empty() {
        return Err(format!("No usable news entries in {NEWS_URL}"));
    }
    entries.truncate(20);
    Ok(entries)
}

/// Parse news.json into entries, dropping malformed ones (missing
/// title or empty body). Dates are reformatted to the mockup style.
fn parse_news_json(v: &serde_json::Value) -> Vec<NewsEntry> {
    let mut out = Vec::new();
    if let Some(arr) = v.as_array() {
        for e in arr {
            let title = e["title"].as_str().unwrap_or_default().trim();
            if title.is_empty() {
                continue;
            }
            let body: Vec<String> = e["body"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|p| p.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            if body.is_empty() {
                continue;
            }
            let date = e["date"].as_str().unwrap_or_default();
            out.push(NewsEntry {
                date: format_release_date(date),
                title: title.to_string(),
                body,
            });
        }
    }
    out
}

/// `## [1.0.0-beta.1] - 2026-12-14` -> (`1.0.0-beta.1`, `2026-12-14`).
fn parse_section_heading(heading: &str) -> (String, String) {
    let heading = heading.trim();
    if let Some(inner) = heading.strip_prefix('[') {
        if let Some(close) = inner.find(']') {
            let version = inner[..close].trim().to_string();
            let rest = inner[close + 1..].trim();
            let date = rest.strip_prefix('-').map(str::trim).unwrap_or(rest);
            return (version, date.to_string());
        }
    }
    match heading.split_once(" - ") {
        Some((version, date)) => (version.trim().to_string(), date.trim().to_string()),
        None => (heading.to_string(), String::new()),
    }
}

fn is_list_item(line: &str) -> bool {
    let line = line.trim_start();
    if line.starts_with("- ") || line.starts_with("* ") || line.starts_with("+ ") {
        return true;
    }
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    digits > 0
        && (line[digits..].starts_with(". ") || line[digits..].starts_with(") "))
}

/// Parse the version sections of CHANGELOG.md. Bullets become the entry
/// body (continuation lines are joined to the previous bullet); file-level
/// prose above the first `## ` heading is ignored.
fn parse_changelog_markdown(text: &str) -> Vec<NewsEntry> {
    fn flush(
        entries: &mut Vec<NewsEntry>,
        version: &mut String,
        date: &mut String,
        body: &mut Vec<String>,
    ) {
        let version = std::mem::take(version);
        let date = std::mem::take(date);
        let body = std::mem::take(body);
        // Sections with no date (e.g. [Unreleased]) are not shown
        // in the launcher changelog.
        if version.is_empty() || date.is_empty() || body.is_empty() {
            return;
        }
        entries.push(NewsEntry {
            date: if date.is_empty() {
                String::new()
            } else {
                format_release_date(&date)
            },
            title: format!("Crest Launcher {version}"),
            body,
        });
    }

    let mut entries: Vec<NewsEntry> = Vec::new();
    let mut version = String::new();
    let mut date = String::new();
    let mut body: Vec<String> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(heading) = trimmed.strip_prefix("## ") {
            flush(&mut entries, &mut version, &mut date, &mut body);
            let (next_version, next_date) = parse_section_heading(heading);
            version = next_version;
            date = next_date;
            continue;
        }
        if version.is_empty()
            || trimmed.is_empty()
            || trimmed == "---"
            || trimmed.starts_with("```")
        {
            continue;
        }
        if is_list_item(line) || trimmed.starts_with("### ") {
            body.push(markdown_line_to_html(trimmed));
        } else if line.starts_with(' ') || line.starts_with('\t') {
            // Indented continuation of the previous bullet (the changelog
            // wraps long bullets onto the next line).
            let extra = markdown_line_to_html(trimmed);
            match body.last_mut() {
                Some(last) if !extra.is_empty() => {
                    last.push(' ');
                    last.push_str(&extra);
                }
                Some(_) => {}
                None => body.push(extra),
            }
        } else {
            body.push(markdown_line_to_html(trimmed));
        }
    }
    flush(&mut entries, &mut version, &mut date, &mut body);
    entries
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

/// One CHANGELOG.md line -> one changelog `<li>` HTML snippet.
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
    use super::{
        format_release_date, markdown_line_to_html, parse_changelog_markdown, parse_news_json,
    };

    #[test]
    fn news_json_becomes_entries() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"date":"2026-12-16","title":"Alpha.11 is out","body":["First para."]},{"date":"2026-04-25","title":"Crest is back!","body":["Old para."]},{"title":"","body":["no title"]},{"date":"2026-01-01","title":"Empty","body":[]}]"#,
        )
        .unwrap();
        let out = parse_news_json(&v);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].title, "Alpha.11 is out");
        assert_eq!(out[0].date, "DECEMBER 16 2026");
        assert_eq!(out[0].body, vec!["First para.".to_string()]);
        assert_eq!(out[1].date, "APRIL 25 2026");
    }

    #[test]
    fn changelog_markdown_becomes_entries() {
        let md = "# Changelog\n\nAll notable changes are documented here.\n\n\
                  ## [1.0.0-beta.1] - 2026-12-14\n\n\
                  - Fixed **things**\n\
                  - A wrapped bullet\n  continued on the next line\n\n\
                  ### Notes\n\n\
                  ## [1.0.0-beta] - 2026-12-13\n\n\
                  - First release\n";
        let entries = parse_changelog_markdown(md);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].date, "DECEMBER 14 2026");
        assert_eq!(entries[0].title, "Crest Launcher 1.0.0-beta.1");
        assert_eq!(
            entries[0].body,
            vec![
                "Fixed <b>things</b>",
                "A wrapped bullet continued on the next line",
                "<b>Notes</b>"
            ]
        );
        assert_eq!(entries[1].title, "Crest Launcher 1.0.0-beta");
    }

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
