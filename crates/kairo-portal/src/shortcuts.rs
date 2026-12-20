//! Global shortcuts on Wayland, through the GlobalShortcuts portal.
//!
//! Wayland doesn't let apps grab keys for themselves. Instead an app asks the
//! desktop to bind shortcuts for it, and the desktop tells the app when one is
//! pressed **and released**. That's what makes hold-to-talk possible on
//! Wayland. KDE, Hyprland and GNOME 48 or newer offer this portal. The desktop
//! shows a dialog the first time, where you can also pick other keys.

/// A shortcut to ask the desktop for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutRequest {
    /// Kairo's own name for it ("open", "stop").
    pub id: String,
    /// What it does, shown in the desktop's dialog and settings.
    pub description: String,
    /// Kairo's setting, such as "alt+space". The desktop may pick other keys.
    pub keys: String,
}

/// A bound shortcut went down or came up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutEvent {
    /// The shortcut with this id was pressed.
    Pressed(String),
    /// The shortcut with this id was released.
    Released(String),
}

/// Kairo's shortcut text ("ctrl+alt+escape") in the form the portal
/// expects ("CTRL+ALT+Escape"), from the XDG "shortcuts" specification.
/// `None` when it can't be written that way.
pub fn xdg_trigger(keys: &str) -> Option<String> {
    let parts: Vec<&str> = keys
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let (key, mods) = parts.split_last()?;
    let mut out = Vec::new();
    for m in mods {
        out.push(match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmdorctrl" | "commandorcontrol" => "CTRL",
            "alt" | "option" => "ALT",
            "shift" => "SHIFT",
            "super" | "meta" | "cmd" | "command" | "logo" | "win" => "LOGO",
            _ => return None,
        });
    }
    let lower = key.to_ascii_lowercase();
    let key = match lower.as_str() {
        "space" => "space".to_string(),
        "escape" | "esc" => "Escape".to_string(),
        "enter" | "return" => "Return".to_string(),
        "tab" => "Tab".to_string(),
        "backspace" => "BackSpace".to_string(),
        "delete" => "Delete".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" => "Page_Up".to_string(),
        "pagedown" => "Page_Down".to_string(),
        "up" | "arrowup" => "Up".to_string(),
        "down" | "arrowdown" => "Down".to_string(),
        "left" | "arrowleft" => "Left".to_string(),
        "right" | "arrowright" => "Right".to_string(),
        k if k.len() > 1 && k.starts_with('f') && k[1..].parse::<u8>().is_ok() => k.to_uppercase(),
        k if k.chars().count() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => {
            k.to_string()
        }
        _ => return None,
    };
    out.push(&key);
    Some(out.join("+"))
}

#[cfg(target_os = "linux")]
pub use linux::bind;

#[cfg(target_os = "linux")]
mod linux {
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt;
    use kairo_core::{Error, Result};
    use tokio::sync::mpsc;

    use super::{xdg_trigger, ShortcutEvent, ShortcutRequest};

    /// Register Kairo with the portal under `app_id` (needed by GNOME for apps
    /// that aren't Flatpaks; it must be the name of an installed `.desktop`
    /// file), ask the desktop for `shortcuts`, and report their presses and
    /// releases. `Unsupported` when the desktop has no GlobalShortcuts portal.
    ///
    /// Call this before any other portal use: the registration only counts
    /// when it is Kairo's first portal call.
    pub async fn bind(
        app_id: &str,
        shortcuts: &[ShortcutRequest],
    ) -> Result<mpsc::UnboundedReceiver<ShortcutEvent>> {
        if let Ok(id) = ashpd::AppID::try_from(app_id) {
            // Older portals (before 1.19) don't have the registry; KDE and
            // Hyprland work without it.
            if let Err(e) = ashpd::register_host_app(id).await {
                tracing::info!(error = %e, "could not register with the portal");
            }
        }
        let portal = GlobalShortcuts::new().await.map_err(|e| match e {
            ashpd::Error::PortalNotFound(_) => {
                Error::Unsupported("this desktop has no global-shortcuts portal".into())
            }
            e => Error::Platform(format!("global shortcuts: {e}")),
        })?;
        let err = |e: ashpd::Error| Error::Platform(format!("global shortcuts: {e}"));
        let session = portal
            .create_session(Default::default())
            .await
            .map_err(err)?;
        let wanted: Vec<NewShortcut> = shortcuts
            .iter()
            .map(|s| {
                let trigger = xdg_trigger(&s.keys);
                NewShortcut::new(s.id.clone(), s.description.clone())
                    .preferred_trigger(trigger.as_deref())
            })
            .collect();
        let bound = portal
            .bind_shortcuts(&session, &wanted, None, Default::default())
            .await
            .map_err(err)?
            .response()
            .map_err(|e| Error::Platform(format!("global shortcuts were not allowed ({e})")))?;
        for s in bound.shortcuts() {
            tracing::info!(
                id = s.id(),
                keys = s.trigger_description(),
                "global shortcut bound"
            );
        }
        let mut pressed = portal.receive_activated().await.map_err(err)?;
        let mut released = portal.receive_deactivated().await.map_err(err)?;
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            // Keep the session open as long as Kairo listens.
            let _session = session;
            let _portal = portal;
            loop {
                let event = tokio::select! {
                    Some(a) = pressed.next() => ShortcutEvent::Pressed(a.shortcut_id().to_string()),
                    Some(d) = released.next() => ShortcutEvent::Released(d.shortcut_id().to_string()),
                    else => break,
                };
                if tx.send(event).is_err() {
                    break;
                }
            }
        });
        Ok(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::xdg_trigger;

    #[test]
    fn kairo_keys_become_portal_triggers() {
        assert_eq!(xdg_trigger("alt+space").as_deref(), Some("ALT+space"));
        assert_eq!(
            xdg_trigger("ctrl+alt+escape").as_deref(),
            Some("CTRL+ALT+Escape")
        );
        assert_eq!(xdg_trigger("super+k").as_deref(), Some("LOGO+k"));
        assert_eq!(xdg_trigger("Shift+F12").as_deref(), Some("SHIFT+F12"));
        assert_eq!(xdg_trigger("ctrl+shift+K").as_deref(), Some("CTRL+SHIFT+k"));
    }

    #[test]
    fn unreadable_keys_give_no_trigger() {
        assert_eq!(xdg_trigger(""), None);
        assert_eq!(xdg_trigger("hyper+space"), None);
        assert_eq!(xdg_trigger("ctrl+€"), None);
    }
}
