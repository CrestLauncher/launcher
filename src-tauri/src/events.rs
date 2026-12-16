//! Console / progress / toast events pushed to the frontend.
//!
//! The frontend listens on "console://line", "console://progress",
//! "console://state" and "console://toast".

use serde::Serialize;
use std::sync::atomic::{AtomicU8, Ordering};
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
/// "[PROGRESS] n" line into the console like the mockups show — but
/// throttled: download callbacks fire per 256 KiB chunk, and logging
/// every one floods the console with hundreds of repeated lines for
/// a 1% change. The event itself always fires (UI store stays live);
/// only the console mirror is rate-limited to >=5-point steps (and
/// the terminal 100). 255 = nothing logged yet this operation.
static LAST_PROGRESS_LOGGED: AtomicU8 = AtomicU8::new(255);

pub fn progress(app: &AppHandle, value: u8, note: &str) {
    let _ = app.emit(
        "console://progress",
        ProgressEvent {
            value,
            note: note.to_string(),
        },
    );
    let last = LAST_PROGRESS_LOGGED.load(Ordering::SeqCst);
    if value == 100 || last == 255 || value.abs_diff(last) >= 5 {
        log(app, ConsoleLineKind::Info, &format!("[PROGRESS] {value}"));
    }
    // 0 resets the tracker so the next operation starts clean.
    LAST_PROGRESS_LOGGED.store(if value == 0 { 255 } else { value }, Ordering::SeqCst);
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

/// Human-readable stage for the launch button's second line, e.g.
/// "Installing Minecraft 26.3…" or "Downloading Java 25…". Cleared by
/// the frontend whenever the launch state leaves "working".
pub fn status(app: &AppHandle, s: &str) {
    let _ = app.emit("console://status", s);
}

/// Self-updater progress: phase text + a 0..100 bar value, for the
/// launcher's own update dialog (download -> verify -> install).
pub fn update_progress(app: &AppHandle, phase: &str, value: u8) {
    let _ = app.emit(
        "update://progress",
        UpdateProgressEvent {
            phase: phase.to_string(),
            value,
        },
    );
}

#[derive(Serialize, Clone)]
struct UpdateProgressEvent {
    phase: String,
    value: u8,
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
