//! Windows: Start Menu shortcuts plus built-in apps that have no shortcut.

use std::path::{Path, PathBuf};
use std::process::Command;

use kairo_core::{Error, Result};

use crate::{App, Launch};

/// Built-ins that are always there but often have no Start Menu `.lnk`.
const BUILT_INS: &[(&str, &str)] = &[
    ("Notepad", "notepad.exe"),
    ("Calculator", "calc.exe"),
    ("Paint", "mspaint.exe"),
    ("Command Prompt", "cmd.exe"),
    ("PowerShell", "powershell.exe"),
    ("File Explorer", "explorer.exe"),
    ("Task Manager", "taskmgr.exe"),
    ("Settings", "ms-settings:"),
    ("Snipping Tool", "ms-screenclip:"),
];

fn walk(dir: &Path, out: &mut Vec<App>, depth: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() && depth < 4 {
            walk(&p, out, depth + 1);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            let name = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let lower = name.to_lowercase();
            if lower.contains("uninstall") || lower.contains("readme") || lower.contains("help") {
                continue;
            }
            out.push(App {
                name,
                generic: None,
                keywords: vec![],
                launch: Launch::Shell(p.to_string_lossy().into_owned()),
            });
        }
    }
}

/// Start Menu apps (all users + current user) and built-ins.
pub fn installed() -> Vec<App> {
    let mut apps = Vec::new();
    for var in ["ProgramData", "APPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            walk(
                &PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"),
                &mut apps,
                0,
            );
        }
    }
    for (name, target) in BUILT_INS {
        if !apps.iter().any(|a| a.name.eq_ignore_ascii_case(name)) {
            apps.push(App {
                name: (*name).into(),
                generic: None,
                keywords: vec![],
                launch: Launch::Shell((*target).into()),
            });
        }
    }
    apps
}

/// Open with the shell's `start`, like double-clicking it.
pub fn launch(app: &App) -> Result<()> {
    let Launch::Shell(target) = &app.launch else {
        return Err(Error::Unsupported("not a Windows app".into()));
    };
    Command::new("cmd")
        .args(["/C", "start", "", target])
        .spawn()
        .map(|_| ())
        .map_err(|e| Error::Platform(format!("could not open {}: {e}", app.name)))
}
