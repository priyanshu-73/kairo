//! Global hotkeys that work even when Kairo isn't focused:
//! one opens the badge's type-in panel (or, with voice on, hold it to talk),
//! the other is the kill switch.
//!
//! Note for Wayland: some compositors (GNOME) don't let apps grab global
//! shortcuts directly. There the user binds a system shortcut to run
//! `kairo-desktop --toggle` instead (see docs/WAYLAND.md).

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

/// Register both shortcuts. One that can't be read or is already taken by
/// another app is never fatal (the tray menu still works); the names of the
/// shortcuts that failed are returned so the UI can tell the user.
pub fn register(app: &AppHandle, hotkey: &str, kill_switch: &str) -> Vec<String> {
    let mut failed = Vec::new();
    for (name, keys) in [("open Kairo", hotkey), ("kill switch", kill_switch)] {
        let done =
            parse(keys).and_then(|s| app.global_shortcut().register(s).map_err(|e| e.to_string()));
        if let Err(e) = done {
            tracing::warn!(%keys, error = %e, "could not register the {name} shortcut");
            failed.push(format!("{name} ({keys})"));
        }
    }
    failed
}

/// Read a shortcut such as "alt+space". It needs Ctrl, Alt, Shift or Super
/// (or an F-key): a bare letter would be taken away from every other app.
fn parse(keys: &str) -> Result<Shortcut, String> {
    let s: Shortcut = keys.trim().parse().map_err(|_| {
        format!("Kairo can't read the shortcut \"{keys}\". Write it like alt+space or ctrl+alt+k.")
    })?;
    let last = keys.rsplit('+').next().unwrap_or_default().trim();
    let f_key = last
        .strip_prefix(['f', 'F'])
        .is_some_and(|n| n.parse::<u8>().is_ok());
    if s.mods.is_empty() && !f_key {
        return Err(format!(
            "The shortcut \"{keys}\" needs Ctrl, Alt, Shift or Super, for example alt+space."
        ));
    }
    Ok(s)
}

/// Check both shortcuts before they are saved.
pub fn check(hotkey: &str, kill_switch: &str) -> Result<(), String> {
    if parse(hotkey)? == parse(kill_switch)? {
        return Err("Opening and stopping Kairo need two different shortcuts.".into());
    }
    Ok(())
}

/// Use new shortcuts right away. If another app already has one, the old
/// ones come back.
pub fn change(app: &AppHandle, old: (&str, &str), new: (&str, &str)) -> Result<(), String> {
    check(new.0, new.1)?;
    let _ = app.global_shortcut().unregister_all();
    let failed = register(app, new.0, new.1);
    if failed.is_empty() {
        return Ok(());
    }
    let _ = app.global_shortcut().unregister_all();
    register(app, old.0, old.1);
    Err(format!(
        "Another app already uses the shortcut for: {}. Pick a different one.",
        failed.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::check;

    #[test]
    fn only_usable_shortcuts_are_saved() {
        assert!(check("alt+space", "ctrl+alt+escape").is_ok());
        assert!(check("F8", "ctrl+alt+escape").is_ok());
        for bad in ["", "alt+", "alt+spac", "k", "space"] {
            assert!(check(bad, "ctrl+alt+escape").is_err(), "{bad:?}");
        }
        assert!(check("alt+space", "alt+space").is_err());
    }
}
