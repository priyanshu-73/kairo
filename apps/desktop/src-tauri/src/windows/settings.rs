//! The Settings window: providers, API keys, hotkeys and safety rules.

use tauri::{AppHandle, Manager};

/// Window label from `tauri.conf.json`.
pub const LABEL: &str = "settings";

/// Show and focus Settings.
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
