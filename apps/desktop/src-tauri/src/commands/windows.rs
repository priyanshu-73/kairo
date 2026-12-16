//! Window commands for the UI.

use tauri::AppHandle;

use crate::windows::badge;

/// Open or close the badge's type-in panel.
#[tauri::command]
pub fn badge_set_open(app: AppHandle, open: bool, focus: bool) {
    badge::set_open(&app, open, focus);
}

/// The page saw a window size that doesn't match the panel state: fix it.
#[tauri::command]
pub fn badge_sync(app: AppHandle) {
    badge::sync(&app);
}

/// A drag of the badge starts. `false` means the system must move it (Wayland).
#[tauri::command]
pub fn badge_drag_start(app: AppHandle) -> bool {
    badge::drag_start(&app)
}

/// Move the badge to follow the pointer.
#[tauri::command]
pub fn badge_drag_move(app: AppHandle) {
    badge::drag_move(&app);
}

/// Let clicks pass through the badge (while Kairo works) or not.
#[tauri::command]
pub fn badge_passthrough(app: AppHandle, on: bool) {
    badge::set_passthrough(&app, on);
}

/// Open Settings (gear button).
#[tauri::command]
pub fn open_settings(app: AppHandle) {
    crate::windows::settings::show(&app);
}
