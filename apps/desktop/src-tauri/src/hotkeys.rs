//! Global hotkeys that work even when Kairo isn't focused:
//! one opens the badge's type-in panel, the other is the kill switch.
//!
//! Note for Wayland: some compositors (GNOME) don't let apps grab global
//! shortcuts directly. There the user binds a system shortcut to run
//! `kairo --toggle` instead (documented in docs/WAYLAND.md, implemented in M1).

use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::state::AppState;
use crate::windows;

/// The plugin with our handler attached. Add it to the Tauri builder.
pub fn plugin() -> tauri::plugin::TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            let app = app.clone();
            let pressed = *shortcut;
            tauri::async_runtime::spawn(async move { on_pressed(app, pressed).await });
        })
        .build()
}

async fn on_pressed(app: AppHandle, pressed: Shortcut) {
    let (hotkey, kill) = {
        let state = app.state::<AppState>();
        let s = state.settings.lock().await;
        (s.hotkey.clone(), s.kill_switch.clone())
    };
    if hotkey.parse::<Shortcut>().is_ok_and(|s| s == pressed) {
        windows::badge::toggle(&app);
    } else if kill.parse::<Shortcut>().is_ok_and(|s| s == pressed) {
        crate::commands::session::stop_now(&app);
    }
}

/// Register both shortcuts. A shortcut that is already taken by another app
/// is not fatal (the tray menu still works); the names of the shortcuts that
/// failed are returned so the UI can tell the user.
pub fn register(app: &AppHandle, hotkey: &str, kill_switch: &str) -> tauri::Result<Vec<String>> {
    let mut failed = Vec::new();
    let gs = app.global_shortcut();
    for (name, keys) in [("open Kairo", hotkey), ("kill switch", kill_switch)] {
        let shortcut: Shortcut = keys.parse().map_err(|e| {
            tauri::Error::Io(std::io::Error::other(format!(
                "bad {name} shortcut {keys:?}: {e}"
            )))
        })?;
        if let Err(e) = gs.register(shortcut) {
            tracing::warn!(%keys, error = %e, "could not register the {name} shortcut");
            failed.push(format!("{name} ({keys})"));
        }
    }
    Ok(failed)
}
