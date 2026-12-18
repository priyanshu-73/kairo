//! # kairo-apps
//!
//! Opens installed apps **by name**, the fast and reliable way, instead of
//! having the AI hunt for icons:
//!
//! - **Linux:** reads `.desktop` files from the standard places (system,
//!   user, Snap, Flatpak) and launches with `gio launch` / `gtk-launch`.
//! - **Windows:** reads Start Menu shortcuts plus a few built-ins (Notepad,
//!   Calculator, Settings…) and launches with `start`.
//!
//! Names people use are mapped to what's installed: "notepad" opens the
//! system text editor on Linux, "word" opens LibreOffice Writer, and so on.

mod resolve;
pub use resolve::{resolve, suggest};

#[cfg(target_os = "linux")]
mod focus;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use async_trait::async_trait;
use kairo_core::ports::AppLauncher;
use kairo_core::{Error, Result};

/// How to start an app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// A Linux `.desktop` file (path, desktop-file id).
    DesktopFile(std::path::PathBuf, String),
    /// A Windows shortcut or shell target, opened with `start`.
    Shell(String),
}

/// One installed app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// Display name ("Text Editor").
    pub name: String,
    /// Generic name ("Text Editor" for gedit), if any.
    pub generic: Option<String>,
    /// Search keywords from the app itself.
    pub keywords: Vec<String>,
    /// How to start it.
    pub launch: Launch,
}

/// Every installed app this platform knows about, sorted by name, without duplicates.
pub fn installed() -> Vec<App> {
    #[cfg(target_os = "linux")]
    let mut apps = linux::installed();
    #[cfg(windows)]
    let mut apps = windows::installed();
    #[cfg(not(any(target_os = "linux", windows)))]
    let mut apps: Vec<App> = Vec::new();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    apps
}

/// Start an app (returns once it has been launched, not when it has finished).
pub fn launch(app: &App) -> Result<()> {
    #[cfg(target_os = "linux")]
    return linux::launch(app);
    #[cfg(windows)]
    return windows::launch(app);
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = app;
        Err(Error::Unsupported("opening apps on this platform".into()))
    }
}

/// The user's default web browser among the installed apps (Linux: what
/// `xdg-settings` reports; elsewhere unknown).
pub fn default_browser(apps: &[App]) -> Option<&App> {
    #[cfg(target_os = "linux")]
    {
        let id = linux::default_browser_id()?;
        apps.iter().find(|a| {
            matches!(&a.launch, Launch::DesktopFile(_, d)
                if d.trim_end_matches(".desktop") == id.trim_end_matches(".desktop"))
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = apps;
        None
    }
}

/// The [`AppLauncher`] port for the agent loop.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemLauncher;

#[async_trait]
impl AppLauncher for SystemLauncher {
    async fn apps(&self) -> Result<Vec<String>> {
        tokio::task::spawn_blocking(|| installed().into_iter().map(|a| a.name).collect())
            .await
            .map_err(|e| Error::Other(e.to_string()))
    }

    async fn default_browser(&self) -> Option<String> {
        tokio::task::spawn_blocking(|| default_browser(&installed()).map(|a| a.name.clone()))
            .await
            .ok()
            .flatten()
    }

    async fn open(&self, name: &str) -> Result<String> {
        let name = name.to_string();
        tokio::task::spawn_blocking(move || {
            let apps = installed();
            // "browser", "the web": the one the user chose as default.
            let found = if resolve::means_a_browser(&name) {
                default_browser(&apps).or_else(|| resolve(&apps, &name))
            } else {
                resolve(&apps, &name)
            };
            match found {
                Some(app) => {
                    launch(app)?;
                    Ok(app.name.clone())
                }
                None => {
                    let ideas = suggest(&apps, &name, 6);
                    Err(Error::Platform(if ideas.is_empty() {
                        format!("no installed app matches \"{name}\"")
                    } else {
                        format!(
                            "no installed app matches \"{name}\". Similar apps: {}",
                            ideas.join(", ")
                        )
                    }))
                }
            }
        })
        .await
        .map_err(|e| Error::Other(e.to_string()))?
    }
}
