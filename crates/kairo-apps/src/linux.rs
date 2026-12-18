//! Linux: XDG `.desktop` files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use kairo_core::{Error, Result};

use crate::{App, Launch};

/// Where `.desktop` files live, highest priority first (XDG Base Directory spec).
fn app_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    let data_dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let mut dirs = vec![data_home.join("applications")];
    dirs.extend(
        data_dirs
            .split(':')
            .filter(|d| !d.is_empty())
            .map(|d| Path::new(d).join("applications")),
    );
    dirs.push(home.join(".local/share/flatpak/exports/share/applications"));
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs.push(PathBuf::from("/var/lib/snapd/desktop/applications"));
    let mut seen = HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

fn desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .map(|d| d.to_ascii_lowercase())
        .filter(|d| !d.is_empty())
        .collect()
}

/// Parse the `[Desktop Entry]` group. `None` for hidden or non-application entries.
pub fn parse(
    text: &str,
    current_desktops: &[String],
) -> Option<(String, Option<String>, Vec<String>)> {
    let mut in_entry = false;
    let (mut name, mut generic, mut keywords) = (None, None, Vec::new());
    let (mut kind, mut hidden) = (None, false);
    let (mut only, mut not) = (None::<Vec<String>>, Vec::new());
    let list = |v: &str| {
        v.split(';')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
    };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "Name" => name = Some(v.trim().to_string()),
            "GenericName" => generic = Some(v.trim().to_string()),
            "Keywords" => {
                keywords = v
                    .split(';')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            "Type" => kind = Some(v.trim().to_string()),
            "NoDisplay" | "Hidden" => hidden |= v.trim().eq_ignore_ascii_case("true"),
            "OnlyShowIn" => only = Some(list(v)),
            "NotShowIn" => not = list(v),
            _ => {}
        }
    }
    if hidden || kind.as_deref() != Some("Application") {
        return None;
    }
    if let Some(only) = only {
        if !only.iter().any(|d| current_desktops.contains(d)) {
            return None;
        }
    }
    if not.iter().any(|d| current_desktops.contains(d)) {
        return None;
    }
    Some((name?, generic, keywords))
}

fn walk(dir: &Path, base: &Path, out: &mut Vec<(PathBuf, String)>, depth: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() && depth < 2 {
            walk(&p, base, out, depth + 1);
        } else if p.extension().is_some_and(|x| x == "desktop") {
            // Desktop-file id: path relative to the applications dir, with '/' → '-'.
            let id = p
                .strip_prefix(base)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('/', "-");
            out.push((p, id));
        }
    }
}

/// All visible applications.
pub fn installed() -> Vec<App> {
    let current = desktops();
    let mut seen_ids = HashSet::new();
    let mut apps = Vec::new();
    for dir in app_dirs() {
        let mut files = Vec::new();
        walk(&dir, &dir, &mut files, 0);
        for (path, id) in files {
            if !seen_ids.insert(id.clone()) {
                continue; // a higher-priority dir already defined this id (or hid it)
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some((name, generic, keywords)) = parse(&text, &current) {
                apps.push(App {
                    name,
                    generic,
                    keywords,
                    launch: Launch::DesktopFile(path, id),
                });
            }
        }
    }
    apps
}

fn spawn(cmd: &str, args: &[&str]) -> std::io::Result<()> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reap the launcher process when it exits, so it doesn't linger as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The desktop-file id of the default web browser ("google-chrome.desktop").
pub fn default_browser_id() -> Option<String> {
    let ask = |cmd: &str, args: &[&str]| {
        Command::new(cmd)
            .args(args)
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| s.ends_with(".desktop"))
    };
    ask("xdg-settings", &["get", "default-web-browser"])
        .or_else(|| ask("xdg-mime", &["query", "default", "x-scheme-handler/https"]))
}

/// Switch to the app if it already has a window, else launch it through the
/// desktop's own launcher (honours DBus activation, Flatpak, Snap…).
pub fn launch(app: &App) -> Result<()> {
    let Launch::DesktopFile(path, id) = &app.launch else {
        return Err(Error::Unsupported("not a desktop-file app".into()));
    };
    // Already open: bring it to the front instead of opening another
    // window (web apps open one more tab or window on every launch).
    let short_id = id.trim_end_matches(".desktop");
    if let Ok(text) = std::fs::read_to_string(path) {
        let class = crate::focus::WindowClass::from_desktop(&text, short_id);
        if crate::focus::focus_existing(&class) {
            return Ok(());
        }
    }
    let path = path.to_string_lossy();
    if spawn("gio", &["launch", &path]).is_ok() {
        return Ok(());
    }
    let id = id.trim_end_matches(".desktop");
    spawn("gtk-launch", &[id])
        .map_err(|e| Error::Platform(format!("could not open {}: {e}", app.name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_visible_apps_and_skips_hidden_ones() {
        let gedit = "[Desktop Entry]\nName=Text Editor\nGenericName=Text Editor\nKeywords=text;editor;plain;\nType=Application\nExec=gnome-text-editor %U\n[Desktop Action new-window]\nName=New Window\n";
        let (name, generic, kw) = parse(gedit, &["gnome".into()]).unwrap();
        assert_eq!(
            (name.as_str(), generic.as_deref()),
            ("Text Editor", Some("Text Editor"))
        );
        assert_eq!(kw, vec!["text", "editor", "plain"]);

        assert!(parse(
            "[Desktop Entry]\nName=Helper\nType=Application\nNoDisplay=true\n",
            &[]
        )
        .is_none());
        assert!(parse("[Desktop Entry]\nName=Link\nType=Link\n", &[]).is_none());
        let kde_only = "[Desktop Entry]\nName=KDE Thing\nType=Application\nOnlyShowIn=KDE;\n";
        assert!(parse(kde_only, &["gnome".into()]).is_none());
        assert!(parse(kde_only, &["kde".into()]).is_some());
    }
}
