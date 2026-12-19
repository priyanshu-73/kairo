//! User settings, saved as `settings.json` in the OS config folder:
//! - Linux: `~/.config/dev.kairo.desktop/settings.json`
//! - Windows: `%APPDATA%\dev.kairo.desktop\settings.json`
//!
//! API keys are **not** stored here. They live in the OS keyring (`kairo-keys`).

use std::path::{Path, PathBuf};

use kairo_providers::ProviderProfile;
use kairo_safety::Policy;
use serde::{Deserialize, Serialize};

/// The languages Kairo listens for unless you choose others.
pub const DEFAULT_LANGUAGES: &str = "en, hi";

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
    /// Talk to Kairo (see `voice_mode`).
    pub voice_enabled: bool,
    /// "hold" (default): hold the shortcut while you talk. "live": tap the
    /// open shortcut once, then just talk, sentence after sentence, until you
    /// tap it again (it hears everyone in the room).
    pub voice_mode: String,
    /// "local": speech to text on this computer (Whisper, downloaded once).
    /// "provider": a provider's speech-to-text API (`voice_profile`).
    pub voice_engine: String,
    /// Which local Whisper model: "base", "small" or "turbo".
    pub voice_local_model: String,
    /// No longer used: Kairo doesn't read anything aloud. Kept so old
    /// settings files still load.
    pub speak_replies: bool,
    /// Take background noise (fans, traffic, keyboards) out of the microphone.
    pub noise_reduction: bool,
    /// Live listening ignores voices much quieter than yours (people
    /// further away, a video, a call on speaker).
    pub voice_near_only: bool,
    /// Hold to talk became the default (live listening picks up the whole
    /// room). Missing in older settings files: they move to hold to talk
    /// once, and a later choice of Live is kept.
    #[serde(default)]
    pub hold_to_talk_default: bool,
    /// Remember the last 30 minutes of tasks (in memory only, never saved),
    /// so follow-ups like "send the same to Priya" work.
    pub session_memory: bool,
    /// Profile whose server turns speech into text (OpenAI or OpenAI-compatible).
    /// `None`: the active profile if it can, else the first one that can.
    pub voice_profile: Option<String>,
    /// Speech-to-text model; empty means the provider's usual one.
    pub voice_model: String,
    /// Languages you speak, as two-letter codes ("en", or "en, hi"). Empty
    /// means [`DEFAULT_LANGUAGES`]; "auto" means any language.
    pub voice_language: String,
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
    /// First-run setup is finished (see `onboarding.rs`). Set only by
    /// `finish_onboarding`; `save_settings` keeps the stored value.
    pub onboarded: bool,
    /// The setup page to come back to after a restart (`"agent"`, `"share"`…).
    pub onboarding_step: Option<String>,
    /// Companies the user agreed may receive screenshots, text or voice
    /// ("Anthropic", "OpenAI", "the server at 10.0.0.5"). Nothing is sent to
    /// anyone missing from this list. Set only by `accept_consent`.
    pub consent: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            active_profile: None,
            hotkey: "alt+space".into(),
            kill_switch: "ctrl+alt+escape".into(),
            voice_enabled: false,
            voice_mode: "hold".into(),
            voice_engine: "local".into(),
            voice_local_model: "small".into(),
            speak_replies: false,
            noise_reduction: true,
            voice_near_only: true,
            hold_to_talk_default: true,
            session_memory: true,
            voice_profile: None,
            voice_model: String::new(),
            voice_language: DEFAULT_LANGUAGES.into(),
            cursor_speed: 1.0,
            confirm_timeout_secs: 10,
            policy: Policy::default(),
            telemetry: false,
            read_screen_elements: true,
            onboarded: false,
            onboarding_step: None,
            consent: Vec::new(),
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
            Ok(bytes) => match serde_json::from_slice::<Self>(&bytes) {
                Ok(mut s) => {
                    if !s.hold_to_talk_default {
                        s.voice_mode = "hold".into();
                        s.hold_to_talk_default = true;
                    }
                    // Older files: empty used to mean "any language".
                    s.voice_language = s.spoken_languages().to_string();
                    Ok(s)
                }
                // A damaged file must not keep Kairo from opening: set it
                // aside and start with setup again (keys are in the keyring).
                Err(e) => {
                    let aside = dir.join("settings.json.broken");
                    tracing::warn!(error = %e, "settings.json can't be read: kept as settings.json.broken");
                    std::fs::rename(Self::path(dir), aside)?;
                    Ok(Self::default())
                }
            },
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

    /// The languages you speak, as written in Settings, or the default ones.
    pub fn spoken_languages(&self) -> &str {
        match self.voice_language.trim() {
            "" => DEFAULT_LANGUAGES,
            chosen => chosen,
        }
    }

    /// The profile currently in use.
    pub fn active(&self) -> Option<&ProviderProfile> {
        let id = self.active_profile.as_deref()?;
        self.profiles.iter().find(|p| p.id == id)
    }

    /// The profile that turns speech into text when voice uses the cloud:
    /// the one picked in Settings, else the active one if it can, else the
    /// first that can. `None` when no profile can.
    pub fn voice_profile(&self) -> Option<&ProviderProfile> {
        use kairo_providers::transcribe::can_transcribe;
        let chosen = self
            .voice_profile
            .as_ref()
            .and_then(|id| self.profiles.iter().find(|p| &p.id == id));
        chosen
            .or_else(|| self.active().filter(|p| can_transcribe(p.kind)))
            .or_else(|| self.profiles.iter().find(|p| can_transcribe(p.kind)))
            .filter(|p| can_transcribe(p.kind))
    }

    /// Keep the fields only Kairo itself writes (setup progress and consent)
    /// from `current`: a window saving an older copy must not undo them.
    pub fn keep_owned(mut self, current: &Settings) -> Self {
        self.onboarded = current.onboarded;
        self.onboarding_step = current.onboarding_step.clone();
        self.consent = current.consent.clone();
        self
    }
}

#[cfg(test)]
mod hold_to_talk_tests {
    use super::*;

    #[test]
    fn english_and_hindi_unless_you_choose() {
        let dir = std::env::temp_dir().join(format!("kairo-languages-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Settings::default().voice_language, "en, hi");
        for (saved, want) in [("", "en, hi"), ("en", "en"), ("auto", "auto")] {
            let json = format!(r#"{{"voice_language":"{saved}"}}"#);
            std::fs::write(Settings::path(&dir), json).unwrap();
            assert_eq!(Settings::load(&dir).unwrap().voice_language, want);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_kairo_still_opens() {
        let dir = std::env::temp_dir().join(format!("kairo-broken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(Settings::path(&dir), "{\"hotkey\": \"alt+sp").unwrap();
        assert!(!Settings::load(&dir).unwrap().onboarded);
        assert!(dir.join("settings.json.broken").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn older_settings_move_to_hold_to_talk_once() {
        let dir = std::env::temp_dir().join(format!("kairo-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // An older file: live listening, no marker.
        std::fs::write(Settings::path(&dir), r#"{"voice_mode":"live"}"#).unwrap();
        let s = Settings::load(&dir).unwrap();
        assert_eq!(s.voice_mode, "hold");
        // Choosing Live afterwards is kept.
        let mut s = s;
        s.voice_mode = "live".into();
        s.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir).unwrap().voice_mode, "live");
        assert_eq!(Settings::default().voice_mode, "hold");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
