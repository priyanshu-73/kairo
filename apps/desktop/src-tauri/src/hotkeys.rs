//! Global hotkeys that work even when Kairo isn't focused:
//! one opens the badge's type-in panel (or, with voice on, hold it to talk),
//! the other is the kill switch.
//!
//! Note for Wayland: some compositors (GNOME) don't let apps grab global
//! shortcuts directly. There the user binds a system shortcut to run
//! `kairo --toggle` instead (documented in docs/WAYLAND.md, implemented in M1).

use std::time::Instant;

use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tokio::sync::mpsc;

use crate::state::AppState;
use crate::windows;

/// The plugin with our handler attached. Add it to the Tauri builder.
///
/// Key events go through one queue and are handled in order, so a quick
/// press-and-release (a tap) is never seen as release-then-press.
pub fn plugin() -> tauri::plugin::TauriPlugin<Wry> {
    let (tx, mut rx) = mpsc::unbounded_channel::<(AppHandle, Shortcut, ShortcutState, Instant)>();
    tauri::async_runtime::spawn(async move {
        while let Some((app, shortcut, state, at)) = rx.recv().await {
            on_key(&app, shortcut, state, at).await;
        }
    });
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(move |app, shortcut, event| {
            let _ = tx.send((app.clone(), *shortcut, event.state(), Instant::now()));
        })
        .build()
}

async fn on_key(app: &AppHandle, pressed: Shortcut, key: ShortcutState, at: Instant) {
    let (hotkey, kill, voice) = {
        let state = app.state::<AppState>();
        let s = state.settings.lock().await;
        (s.hotkey.clone(), s.kill_switch.clone(), s.voice_enabled)
    };
    if hotkey.parse::<Shortcut>().is_ok_and(|s| s == pressed) {
        match (voice, key) {
            // Voice on: hold to talk, tap to type.
            (true, ShortcutState::Pressed) => crate::voice::press(app, at).await,
            (true, ShortcutState::Released) => crate::voice::release(app, at),
            (false, ShortcutState::Pressed) => {
                crate::voice::press_while_off(at);
                windows::badge::toggle(app);
            }
            (false, ShortcutState::Released) => crate::voice::release_while_off(app, at),
        }
    } else if key == ShortcutState::Pressed && kill.parse::<Shortcut>().is_ok_and(|s| s == pressed)
    {
        crate::commands::session::stop_now(app);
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
