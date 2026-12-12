//! Console / progress / toast events pushed to the frontend.
//!
//! The frontend listens on "console://line", "console://progress",
//! "console://state" and "console://toast".

use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Serialize, Clone, Debug)]
pub enum ConsoleLineKind {
    #[serde(rename = "info")]
    Info,
    #[serde(rename = "ok")]
    Ok,
    #[serde(rename = "warn")]
    Warn,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "game")]
    Game,
}

/// Append a line to the in-app console.
pub fn log(app: &AppHandle, kind: ConsoleLineKind, message: &str) {
    let _ = app.emit(
        "console://line",
        LineEvent {
            kind: kind.clone(),
            message: message.to_string(),
            ts: chrono::Local::now().format("%H:%M:%S").to_string(),
        },
    );
    // Also mirror into the log file for debugging.
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(crate::paths::logs_dir(app).join("launcher.log"))
    {
        use std::io::Write;
        let _ = writeln!(
            f,
            "{} {:?} {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            kind,
            message
        );
    }
}

#[derive(Serialize, Clone)]
struct LineEvent {
    kind: ConsoleLineKind,
    message: String,
    ts: String,
}

/// Emit a 0..100 progress for the current operation. Also mirrors a
/// "[PROGRESS] n" line into the console like the mockups show.
pub fn progress(app: &AppHandle, value: u8, note: &str) {
    let _ = app.emit(
        "console://progress",
        ProgressEvent {
            value,
            note: note.to_string(),
        },
    );
    log(app, ConsoleLineKind::Info, &format!("[PROGRESS] {value}"));
}

#[derive(Serialize, Clone)]
struct ProgressEvent {
    value: u8,
    note: String,
}

/// The overall launch state: "ready" | "working" | "running" | "error".
pub fn state(app: &AppHandle, s: &str) {
    let _ = app.emit("console://state", s);
}

/// Small user-facing notification. The frontend listens for "console://toast"
/// (App.svelte); currently unused server-side but part of the event API.
#[allow(dead_code)]
pub fn toast(app: &AppHandle, message: &str, kind: &str) {
    let _ = app.emit(
        "console://toast",
        ToastEvent {
            message: message.to_string(),
            kind: kind.to_string(),
        },
    );
}

#[derive(Serialize, Clone)]
#[allow(dead_code)] // payload of events::toast; kept with the emit API above
struct ToastEvent {
    message: String,
    kind: String, // info | ok | error
}
