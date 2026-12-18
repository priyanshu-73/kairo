//! Commands for the first-run setup window (rules in `onboarding.rs`).
//!
//! Setup progress and the consent are written **only** here, never by
//! `save_settings`, so a window saving an older copy of the settings can't
//! undo them.

use kairo_core::platform::DisplayServer;
use kairo_keys::ApiKey;
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::error::{CmdError, CmdResult};
use crate::onboarding;
use crate::state::AppState;

/// What the setup window needs to draw itself.
#[derive(Debug, Clone, Serialize)]
pub struct OnboardingInfo {
    /// Setup was finished once.
    pub onboarded: bool,
    /// The page to resume on, if setup was left half-way.
    pub step: Option<String>,
    /// Who would receive data with the current settings.
    pub recipients: Vec<String>,
    /// Of those, who the user hasn't agreed to yet.
    pub unaccepted: Vec<String>,
    /// The "what is sent" text, word for word.
    pub disclosure: String,
    /// "x11", "wayland", "windows" or "headless".
    pub display: String,
}

fn display_name() -> &'static str {
    match DisplayServer::detect() {
        DisplayServer::Windows => "windows",
        DisplayServer::X11 => "x11",
        DisplayServer::Wayland => "wayland",
        DisplayServer::Headless => "headless",
    }
}

/// Current setup state.
#[tauri::command]
pub async fn onboarding_info(state: State<'_, AppState>) -> CmdResult<OnboardingInfo> {
    let s = state.settings.lock().await;
    Ok(OnboardingInfo {
        onboarded: s.onboarded,
        step: s.onboarding_step.clone(),
        recipients: onboarding::recipients(&s),
        unaccepted: onboarding::unaccepted(&s),
        disclosure: onboarding::disclosure(&s),
        display: display_name().into(),
    })
}

/// Remember the page, so a restart lands back on it.
#[tauri::command]
pub async fn set_onboarding_step(state: State<'_, AppState>, step: String) -> CmdResult<()> {
    let mut s = state.settings.lock().await;
    if s.onboarded {
        return Ok(()); // "Run setup again" never needs resuming
    }
    s.onboarding_step = Some(step);
    s.save(&state.config_dir)?;
    Ok(())
}

/// "I understand": agree to send to everyone who would receive data now.
/// Returns the consent as saved.
#[tauri::command]
pub async fn accept_consent(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    let mut s = state.settings.lock().await;
    for r in onboarding::recipients(&s) {
        if !s.consent.contains(&r) {
            s.consent.push(r);
        }
    }
    s.save(&state.config_dir)?;
    Ok(s.consent.clone())
}

/// "Done": setup is finished. Refused while someone would receive data
/// without the user's yes.
#[tauri::command]
pub async fn finish_onboarding(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    {
        let mut s = state.settings.lock().await;
        let missing = onboarding::unaccepted(&s);
        if !missing.is_empty() {
            return Err(CmdError::Invalid(format!(
                "Agree to what is sent to {} first.",
                onboarding::list(&missing)
            )));
        }
        s.onboarded = true;
        s.onboarding_step = None;
        s.save(&state.config_dir)?;
    }
    crate::windows::onboarding::hide(&app);
    crate::windows::badge::set_open(&app, true, true);
    crate::voice::warm_up(&app);
    Ok(())
}

/// "Run setup again" (Settings, tray): open setup from the first page.
#[tauri::command]
pub async fn open_onboarding(app: AppHandle) {
    crate::windows::onboarding::show(&app);
}

/// How a pasted key was received.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The provider accepted it; it is saved.
    Valid,
    /// The provider refused it; it is NOT saved.
    Refused,
    /// No answer we can trust (offline, server error); not saved, the user decides.
    Unreachable,
}

/// Result of "Check and save".
#[derive(Debug, Clone, Serialize)]
pub struct KeyCheck {
    pub verdict: Verdict,
    /// One sentence for the user.
    pub message: String,
    /// Models the key can use (when valid).
    pub models: Vec<String>,
}

/// Check a pasted key with the provider (one free request that lists its
/// models: no screenshot, nothing billed), and save it to the keyring only
/// if the provider accepts it. The profile must already be saved.
#[tauri::command]
pub async fn check_and_save_key(
    state: State<'_, AppState>,
    profile_id: String,
    key: String,
) -> CmdResult<KeyCheck> {
    let key = ApiKey::new(key.trim().to_string());
    if key.expose().is_empty() {
        return Err(CmdError::Invalid("paste a key first".into()));
    }
    let profile = {
        let s = state.settings.lock().await;
        s.profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(|| CmdError::Invalid(format!("no profile {profile_id:?}")))?
    };
    Ok(
        match kairo_providers::list_models(&profile, Some(key.clone())).await {
            Ok(models) => {
                state.keys.set(&profile_id, &key)?;
                KeyCheck {
                    verdict: Verdict::Valid,
                    message: format!(
                        "Key checked and saved in your system keyring. {} models available.",
                        models.len()
                    ),
                    models,
                }
            }
            Err(e) if kairo_providers::key_rejected(&e) => KeyCheck {
                verdict: Verdict::Refused,
                message: format!(
                    "{} refused this key. Check it and paste it again.",
                    profile.name
                ),
                models: Vec::new(),
            },
            Err(e) => KeyCheck {
                verdict: Verdict::Unreachable,
                message: format!("Could not check the key: {e}. Save it anyway, or try again."),
                models: Vec::new(),
            },
        },
    )
}

/// The speech-to-text models a profile's server has. Cloud voice may use
/// only these. Empty: this provider can't turn speech into text.
#[tauri::command]
pub async fn cloud_speech_models(
    state: State<'_, AppState>,
    profile_id: String,
) -> CmdResult<Vec<String>> {
    let profile = {
        let s = state.settings.lock().await;
        s.profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(|| CmdError::Invalid(format!("no profile {profile_id:?}")))?
    };
    let key = state.keys.get(&profile_id)?;
    if profile.kind.needs_key() && key.is_none() {
        return Err(CmdError::Invalid(format!(
            "\"{}\" has no API key yet: add it first.",
            profile.name
        )));
    }
    Ok(kairo_providers::transcribe::speech_models(&profile, key).await?)
}

/// One permission row: `ok` is `None` when it can't be known without asking.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub ok: Option<bool>,
    /// What it means, or how to fix it.
    pub note: String,
}

impl Check {
    fn yes(note: impl Into<String>) -> Self {
        Self {
            ok: Some(true),
            note: note.into(),
        }
    }
    fn no(note: impl Into<String>) -> Self {
        Self {
            ok: Some(false),
            note: note.into(),
        }
    }
    fn unknown(note: impl Into<String>) -> Self {
        Self {
            ok: None,
            note: note.into(),
        }
    }
}

/// What Kairo may do on this computer.
#[derive(Debug, Clone, Serialize)]
pub struct SetupChecks {
    pub display: String,
    /// See the screen.
    pub screen: Check,
    /// Move the mouse and type.
    pub control: Check,
    /// Hear you.
    pub microphone: Check,
    /// Read the buttons and labels of the window in front.
    pub elements: Check,
}

/// Check what Kairo may do here. Nothing is sent anywhere: a test picture
/// and a moment of microphone stay in memory and are dropped at once.
/// `screen`: also take a test picture on Wayland, where the desktop asks
/// first (elsewhere it is always taken).
#[tauri::command]
pub async fn check_setup(state: State<'_, AppState>, screen: bool) -> CmdResult<SetupChecks> {
    let display = DisplayServer::detect();
    let read_elements = state.settings.lock().await.read_screen_elements;

    let screen = if display == DisplayServer::Wayland && !screen {
        Check::unknown("Your desktop asks once whether Kairo may see the screen. Press Check to see that question.")
    } else {
        match test_picture().await {
            Ok(()) => Check::yes("Kairo can see your screen."),
            Err(e) => Check::no(format!("Kairo can't see the screen: {e}")),
        }
    };

    let control = match display {
        DisplayServer::Wayland => Check::unknown(
            "Your desktop asks the first time Kairo acts (Remote Desktop). Choose Allow, and tick Remember.",
        ),
        _ => match kairo_input::default_sink() {
            Ok(_) => Check::yes(if cfg!(windows) {
                "Kairo can move the mouse and type. Apps running as administrator can't be controlled."
            } else {
                "Kairo can move the mouse and type."
            }),
            Err(e) => Check::no(format!("Kairo can't control the mouse and keyboard: {e}")),
        },
    };

    let microphone = match tauri::async_runtime::spawn_blocking(kairo_audio::mic::Mic::open).await {
        Ok(Ok(mic)) => Check::yes(format!("Kairo can hear you ({}).", mic.device)),
        Ok(Err(e)) => Check::no(if cfg!(windows) {
            format!("{e}. Turn on Settings > Privacy & security > Microphone > Let desktop apps access your microphone.")
        } else {
            format!("{e}. Plug in a microphone, or pick one in your sound settings.")
        }),
        Err(e) => Check::no(e.to_string()),
    };

    let elements = if display == DisplayServer::Wayland && read_elements {
        Check::yes("On. On Wayland, Kairo presses buttons of Wayland-native apps by name; apps that were already open may need a restart to share them.")
    } else if read_elements {
        Check::yes("On. Apps that were already open may need a restart to share their buttons.")
    } else {
        Check::no("Off. Kairo then guesses from pixels and picks the wrong chat more often.")
    };

    Ok(SetupChecks {
        display: display_name().into(),
        screen,
        control,
        microphone,
        elements,
    })
}

/// Take one picture of the first screen and drop it.
async fn test_picture() -> kairo_core::Result<()> {
    let source = kairo_capture::default_source()?;
    let displays = source.displays().await?;
    let first = displays
        .first()
        .ok_or_else(|| kairo_core::Error::Platform("no screen found".into()))?;
    source.capture(first.id).await.map(drop)
}

/// "Play a test reply": say one line with the computer's own voice.
#[tauri::command]
pub fn play_test_reply() {
    kairo_audio::speech::speak("Hi, I'm Kairo. Tell me what to do, and watch it happen.");
}
