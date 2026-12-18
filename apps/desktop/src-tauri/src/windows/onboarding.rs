//! The first-run setup window (see `onboarding.rs` for its rules).

use tauri::{AppHandle, Emitter, Manager};

/// Window label from `tauri.conf.json`.
pub const LABEL: &str = "onboarding";

/// Event: go to this setup page (`"agent"`, `"share"`…) when the window shows.
pub const GOTO_EVENT: &str = "onboarding://goto";

/// Show and focus setup, where it was left (the page reloads its settings on focus).
pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        if !w.is_visible().unwrap_or(false) {
            super::center_on_primary(&w);
        }
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Show setup on the "what is sent, and to whom" page: Kairo would now send
/// something to a company the user hasn't agreed to (or setup isn't done).
pub fn show_consent(app: &AppHandle) {
    show(app);
    let _ = app.emit_to(LABEL, GOTO_EVENT, Some("share"));
}

/// Close setup (it stays loaded, hidden).
pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}
