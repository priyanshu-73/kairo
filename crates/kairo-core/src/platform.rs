//! Which desktop are we on? Platform crates use this to pick the right
//! backend (X11 vs. Wayland portals vs. Windows).
//!
//! This only reads environment variables, so it stays OS-agnostic and testable.

use serde::{Deserialize, Serialize};

/// The kind of graphical session Kairo is running in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayServer {
    /// Microsoft Windows.
    Windows,
    /// Linux/BSD with the older X11 system. Direct capture and input are allowed.
    X11,
    /// Linux with Wayland. Capture and input must go through xdg-desktop-portal.
    Wayland,
    /// No graphical session found (SSH, CI…).
    Headless,
}

impl DisplayServer {
    /// Detect from the real process environment.
    pub fn detect() -> Self {
        Self::detect_with(|k| std::env::var(k).ok())
    }

    /// Detect using a custom variable lookup (for tests).
    pub fn detect_with(get: impl Fn(&str) -> Option<String>) -> Self {
        if cfg!(windows) {
            return DisplayServer::Windows;
        }
        let set = |k: &str| get(k).is_some_and(|v| !v.is_empty());
        let session_type = get("XDG_SESSION_TYPE")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if session_type == "wayland" || set("WAYLAND_DISPLAY") {
            DisplayServer::Wayland
        } else if session_type == "x11" || set("DISPLAY") {
            DisplayServer::X11
        } else {
            DisplayServer::Headless
        }
    }
}

/// A short description of this computer for the model, e.g. "Ubuntu 24.04 (GNOME, X11)".
pub fn describe_system() -> String {
    let server = DisplayServer::detect();
    if cfg!(windows) {
        return "Windows".into();
    }
    let distro = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                l.strip_prefix("PRETTY_NAME=")
                    .map(|v| v.trim_matches('"').to_string())
            })
        })
        .unwrap_or_else(|| "Linux".into());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .ok()
        .map(|d| d.split(':').next_back().unwrap_or(&d).to_string())
        .filter(|d| !d.is_empty());
    let server = match server {
        DisplayServer::Wayland => "Wayland",
        DisplayServer::X11 => "X11",
        _ => "no display",
    };
    match desktop {
        Some(d) => format!("{distro} ({d}, {server})"),
        None => format!("{distro} ({server})"),
    }
}

/// Where the user's home and Downloads folders are, for the model, e.g.
/// "Home folder: /home/asha. Downloads folder: /home/asha/Downloads".
/// Lets it type a full path into a Save dialog instead of clicking through folders.
pub fn describe_folders() -> String {
    let home = if cfg!(windows) {
        std::env::var("USERPROFILE").ok()
    } else {
        std::env::var("HOME").ok()
    };
    let Some(home) = home.filter(|h| !h.is_empty()) else {
        return String::new();
    };
    let sep = if cfg!(windows) { '\\' } else { '/' };
    let downloads = std::fs::read_to_string(format!("{home}/.config/user-dirs.dirs"))
        .ok()
        .and_then(|s| downloads_from_user_dirs(&s, &home))
        .unwrap_or_else(|| format!("{home}{sep}Downloads"));
    format!("Home folder: {home}. Downloads folder: {downloads}")
}

/// Read `XDG_DOWNLOAD_DIR` from `~/.config/user-dirs.dirs` (it can be
/// translated, e.g. "Téléchargements").
fn downloads_from_user_dirs(file: &str, home: &str) -> Option<String> {
    file.lines().find_map(|l| {
        let v = l.trim().strip_prefix("XDG_DOWNLOAD_DIR=")?;
        let v = v.trim().trim_matches('"').replace("$HOME", home);
        (!v.is_empty()).then_some(v)
    })
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn wayland_wins_over_xwayland_display() {
        // Wayland sessions usually also set DISPLAY (for XWayland apps).
        let e = env(&[("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")]);
        assert_eq!(DisplayServer::detect_with(e), DisplayServer::Wayland);
    }

    #[test]
    fn x11_and_headless() {
        assert_eq!(
            DisplayServer::detect_with(env(&[("DISPLAY", ":0")])),
            DisplayServer::X11
        );
        assert_eq!(
            DisplayServer::detect_with(env(&[])),
            DisplayServer::Headless
        );
    }

    #[test]
    fn reads_the_downloads_folder_from_user_dirs() {
        let file = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n";
        assert_eq!(
            downloads_from_user_dirs(file, "/home/asha").as_deref(),
            Some("/home/asha/Téléchargements")
        );
        assert_eq!(downloads_from_user_dirs("", "/home/asha"), None);
    }
}
