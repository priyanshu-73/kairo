//! "Open Teams" when Teams is already open: bring its window to the front
//! instead of starting it again. Starting it again opens one more window or
//! tab each time for web apps (Teams, Outlook installed from the browser).
//!
//! X11 only. A window belongs to an app when its `WM_CLASS` (the name the
//! window gives the desktop) matches the app's `StartupWMClass`, or, for
//! ordinary apps, its program name. Titles are never used (a browser tab
//! titled "Teams" is not Teams), and a browser web app (`--app-id=…`) without
//! a `StartupWMClass` never matches the browser itself.

use std::path::Path;

/// What a window of this app calls itself, read from its `.desktop` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowClass(Vec<String>);

impl WindowClass {
    /// Read the `[Desktop Entry]` group. `id` is the file name without `.desktop`.
    pub fn from_desktop(text: &str, id: &str) -> Self {
        let mut in_entry = false;
        let (mut wm_class, mut exec) = (None, None);
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_entry = line == "[Desktop Entry]";
                continue;
            }
            if !in_entry {
                continue;
            }
            if let Some(v) = line.strip_prefix("StartupWMClass=") {
                wm_class = Some(v.trim().to_string());
            } else if let Some(v) = line.strip_prefix("Exec=") {
                exec = Some(v.trim().to_string());
            }
        }
        let mut names = Vec::new();
        if let Some(c) = wm_class.filter(|c| !c.is_empty()) {
            names.push(c);
        } else if let Some(exec) = exec {
            // A browser web app runs the browser: its program name would
            // match every browser window. Without StartupWMClass, launch it.
            let web_app = exec.contains("--app-id=") || exec.contains("--app=");
            if !web_app {
                if let Some(prog) = program(&exec) {
                    names.push(prog);
                }
                names.push(id.to_string());
            }
        }
        names.retain(|n| !n.is_empty());
        for n in names.iter_mut() {
            *n = n.to_lowercase();
        }
        Self(names)
    }

    /// Does a window with this `WM_CLASS` (instance, class) belong to the app?
    pub fn matches(&self, instance: &str, class: &str) -> bool {
        let (i, c) = (instance.to_lowercase(), class.to_lowercase());
        self.0.iter().any(|n| *n == i || *n == c)
    }

    /// Nothing to match by: always launch.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The program an `Exec=` line runs, without its folder or `env VAR=…` in front.
fn program(exec: &str) -> Option<String> {
    let mut words = exec.split_whitespace().peekable();
    if words.peek() == Some(&"env") {
        words.next();
    }
    let prog = words.find(|w| !w.contains('='))?;
    let prog = prog.trim_matches('"');
    Path::new(prog)
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
}

/// Bring a window of this app to the front. `true` if there was one.
/// Errors (no X server, Wayland) count as "none": the caller launches.
pub fn focus_existing(class: &WindowClass) -> bool {
    if class.is_empty() || std::env::var_os("DISPLAY").is_none() {
        return false;
    }
    x11::focus(class).unwrap_or(false)
}

mod x11 {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window};

    use super::WindowClass;

    pub fn focus(class: &WindowClass) -> Result<bool, Box<dyn std::error::Error>> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atom = |name: &str| -> Result<u32, Box<dyn std::error::Error>> {
            Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        let client_list = atom("_NET_CLIENT_LIST_STACKING")?;
        let active = atom("_NET_ACTIVE_WINDOW")?;

        let windows: Vec<Window> = conn
            .get_property(false, root, client_list, AtomEnum::WINDOW, 0, u32::MAX)?
            .reply()?
            .value32()
            .map(|v| v.collect())
            .unwrap_or_default();
        // Top of the stack first: the window you used last.
        for &w in windows.iter().rev() {
            let reply = conn
                .get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 1024)?
                .reply()?;
            let mut parts = reply
                .value
                .split(|b| *b == 0)
                .map(|p| String::from_utf8_lossy(p).into_owned());
            let instance = parts.next().unwrap_or_default();
            let wm_class = parts.next().unwrap_or_default();
            if !class.matches(&instance, &wm_class) {
                continue;
            }
            // Ask the window manager to switch to it (and its workspace),
            // like clicking it in the taskbar (source 2 = a pager).
            let ev = ClientMessageEvent::new(32, w, active, [2u32, 0, 0, 0, 0]);
            conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                ev,
            )?;
            conn.flush()?;
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_apps_match_their_own_window_never_the_browser() {
        let teams = "[Desktop Entry]\nName=Microsoft Teams (PWA)\nExec=/opt/google/chrome/google-chrome --profile-directory=Default --app-id=cifhbcnohmdccbgoicgdjpfamggdegmo\nStartupWMClass=crx_cifhbcnohmdccbgoicgdjpfamggdegmo\n";
        let c = WindowClass::from_desktop(teams, "chrome-cifh-Default");
        assert!(c.matches("crx_cifhbcnohmdccbgoicgdjpfamggdegmo", "Google-chrome"));
        assert!(!c.matches("google-chrome", "Google-chrome"));

        // No StartupWMClass: never match, just launch.
        let bare =
            "[Desktop Entry]\nName=Outlook\nExec=chromium --app=https://outlook.office.com\n";
        assert!(WindowClass::from_desktop(bare, "outlook").is_empty());
    }

    #[test]
    fn ordinary_apps_match_by_program_or_id() {
        let editor = "[Desktop Entry]\nName=Text Editor\nExec=env GTK_DEBUG=0 /usr/bin/gnome-text-editor %U\n[Desktop Action new-window]\nExec=gnome-text-editor --new-window\n";
        let c = WindowClass::from_desktop(editor, "org.gnome.TextEditor");
        assert!(c.matches("gnome-text-editor", "Gnome-text-editor"));
        assert!(c.matches("org.gnome.TextEditor", "org.gnome.TextEditor"));
        assert!(!c.matches("gedit", "Gedit"));
    }
}
