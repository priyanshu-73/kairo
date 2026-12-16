//! User settings, saved as `settings.json` in the OS config folder:
//! - Linux: `~/.config/dev.kairo.desktop/settings.json`
//! - Windows: `%APPDATA%\dev.kairo.desktop\settings.json`
//!
//! API keys are **not** stored here. They live in the OS keyring (`kairo-keys`).

use std::path::{Path, PathBuf};

use kairo_providers::ProviderProfile;
use kairo_safety::Policy;
use serde::{Deserialize, Serialize};

/// Everything the user can change in the Settings window.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Saved provider profiles.
    pub profiles: Vec<ProviderProfile>,
    /// Id of the profile in use.
    pub active_profile: Option<String>,
    /// Shortcut that opens the command bar.
    pub hotkey: String,
    /// Shortcut that stops Kairo immediately, from anywhere.
    pub kill_switch: String,
    /// Talk to Kairo with your voice (M4).
    pub voice_enabled: bool,
    /// How fast the agent's pointer moves: 1.0 = normal, lower is slower and easier to follow.
    pub cursor_speed: f32,
    /// Seconds to wait for your OK on risky actions before cancelling them.
    pub confirm_timeout_secs: u32,
    /// Safety rules.
    pub policy: Policy,
    /// Send anonymous performance metrics. Off unless you turn it on.
    pub telemetry: bool,
    /// Read the buttons and labels of the window in front (accessibility
    /// tree), so the AI can pick "e3: Asha" instead of guessing pixels.
    /// On Linux this turns on the desktop's accessibility support.
    pub read_screen_elements: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            active_profile: None,
            hotkey: "ctrl+alt+k".into(),
            kill_switch: "ctrl+alt+escape".into(),
            voice_enabled: false,
            cursor_speed: 1.0,
            confirm_timeout_secs: 10,
            policy: Policy::default(),
            telemetry: false,
            read_screen_elements: true,
        }
    }
}

impl Settings {
    /// Path of the settings file inside `dir`.
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    /// Load from disk, or return defaults if there is no file yet.
    pub fn load(dir: &Path) -> std::io::Result<Self> {
        match std::fs::read(Self::path(dir)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("settings.json is invalid: {e}"),
                )
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Save atomically: write a temp file, then rename, so a crash can't leave a half-written file.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("settings.json.tmp");
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(tmp, Self::path(dir))
    }

    /// The profile currently in use.
    pub fn active(&self) -> Option<&ProviderProfile> {
        let id = self.active_profile.as_deref()?;
        self.profiles.iter().find(|p| p.id == id)
    }
}
