//! Global hotkeys that work even when Kairo isn't focused:
//! one opens the badge's type-in panel (or, with voice on, hold it to talk),
//! the other is the kill switch.
//!
//! On Wayland apps can't grab keys. There Kairo asks the desktop through the
//! GlobalShortcuts portal ([`start_portal`]: KDE, Hyprland, GNOME 48+), which
//! reports releases too, so hold-to-talk works. Where the desktop has no such
//! portal, the user binds system shortcuts to `kairo-desktop --toggle` and
//! `--stop` instead (see docs/WAYLAND.md).

use std::sync::atomic::{AtomicBool, Ordering};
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
    let (hotkey, kill) = {
        let state = app.state::<AppState>();
        let s = state.settings.lock().await;
        (s.hotkey.clone(), s.kill_switch.clone())
    };
    if hotkey.parse::<Shortcut>().is_ok_and(|s| s == pressed) {
        on_open_key(app, key == ShortcutState::Pressed, at).await;
    } else if key == ShortcutState::Pressed && kill.parse::<Shortcut>().is_ok_and(|s| s == pressed)
    {
        crate::commands::session::stop_now(app);
    }
}

/// The "open Kairo" shortcut went down (`down`) or up.
async fn on_open_key(app: &AppHandle, down: bool, at: Instant) {
    let voice = app.state::<AppState>().settings.lock().await.voice_enabled;
    match (voice, down) {
        // Voice on: hold to talk, tap to type.
        (true, true) => crate::voice::press(app, at).await,
        (true, false) => crate::voice::release(app, at),
        (false, true) => {
            crate::voice::press_while_off(at);
            windows::badge::toggle(app);
        }
        (false, false) => crate::voice::release_while_off(app, at),
    }
}

/// True once the desktop's GlobalShortcuts portal owns Kairo's shortcuts.
/// Kairo then doesn't also grab them itself, or a press would count twice.
static PORTAL_OWNS_KEYS: AtomicBool = AtomicBool::new(false);

/// The app id Kairo registers with portals. It names the hidden
/// `dev.kairo.desktop.desktop` file the Linux package installs.
#[cfg(target_os = "linux")]
const APP_ID: &str = "dev.kairo.desktop";

/// On Wayland, ask the desktop for Kairo's two shortcuts through the
/// GlobalShortcuts portal. The desktop shows a dialog the first time (and
/// may suggest other keys). Without the portal nothing changes: the
/// `--toggle` and `--stop` commands still work. Call it before any other
/// portal use (see [`kairo_portal::shortcuts::bind`]).
#[cfg(target_os = "linux")]
pub fn start_portal(app: &AppHandle, hotkey: &str, kill_switch: &str) {
    use kairo_core::platform::DisplayServer;
    use kairo_portal::shortcuts::{bind, ShortcutEvent, ShortcutRequest};

    if DisplayServer::detect() != DisplayServer::Wayland {
        return;
    }
    let wanted = [
        ShortcutRequest {
            id: "open".into(),
            description: "Open Kairo (hold to talk when voice is on)".into(),
            keys: hotkey.into(),
        },
        ShortcutRequest {
            id: "stop".into(),
            description: "Stop Kairo".into(),
            keys: kill_switch.into(),
        },
    ];
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut events = match bind(APP_ID, &wanted).await {
            Ok(rx) => rx,
            Err(e) => {
                tracing::info!(
                    error = %e,
                    "no desktop shortcuts: bind kairo-desktop --toggle and --stop instead (docs/WAYLAND.md)"
                );
                return;
            }
        };
        PORTAL_OWNS_KEYS.store(true, Ordering::Relaxed);
        let _ = app.global_shortcut().unregister_all();
        tracing::info!("global shortcuts come from the desktop: hold-to-talk works");
        while let Some(event) = events.recv().await {
            let at = Instant::now();
            match event {
                ShortcutEvent::Pressed(id) if id == "open" => on_open_key(&app, true, at).await,
                ShortcutEvent::Released(id) if id == "open" => on_open_key(&app, false, at).await,
                ShortcutEvent::Pressed(id) if id == "stop" => {
                    crate::commands::session::stop_now(&app)
                }
                _ => {}
            }
        }
    });
}

/// Register both shortcuts. One that can't be read or is already taken by
/// another app is never fatal (the tray menu still works); the names of the
/// shortcuts that failed are returned so the UI can tell the user.
pub fn register(app: &AppHandle, hotkey: &str, kill_switch: &str) -> Vec<String> {
    let mut failed = Vec::new();
    if PORTAL_OWNS_KEYS.load(Ordering::Relaxed) {
        // The desktop handles the keys; change them in its settings.
        return failed;
    }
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
