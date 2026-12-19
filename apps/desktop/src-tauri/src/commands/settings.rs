//! Settings and API-key commands.

use kairo_keys::ApiKey;
use tauri::{AppHandle, State};

use crate::error::{CmdError, CmdResult};
use crate::settings::Settings;
use crate::state::AppState;

/// Current settings.
#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> CmdResult<Settings> {
    Ok(state.settings.lock().await.clone())
}

/// Replace and save settings. New shortcuts work at once.
#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> CmdResult<()> {
    if let Some(id) = &settings.active_profile {
        if !settings.profiles.iter().any(|p| &p.id == id) {
            return Err(CmdError::Invalid(format!(
                "active profile {id:?} does not exist"
            )));
        }
    }
    let mut current = state.settings.lock().await;
    let settings = settings.keep_owned(&current);
    let old = (current.hotkey.as_str(), current.kill_switch.as_str());
    let new = (settings.hotkey.as_str(), settings.kill_switch.as_str());
    if old != new {
        crate::hotkeys::change(&app, old, new).map_err(CmdError::Invalid)?;
    }
    settings.save(&state.config_dir)?;
    *current = settings;
    Ok(())
}

/// Save an API key for a profile in the OS keyring.
#[tauri::command]
pub async fn set_api_key(
    state: State<'_, AppState>,
    profile_id: String,
    key: String,
) -> CmdResult<()> {
    let key = ApiKey::new(key);
    if key.expose().is_empty() {
        return Err(CmdError::Invalid("the key is empty".into()));
    }
    state.keys.set(&profile_id, &key)?;
    Ok(())
}

/// Remove a profile's API key from the keyring.
#[tauri::command]
pub async fn delete_api_key(state: State<'_, AppState>, profile_id: String) -> CmdResult<()> {
    Ok(state.keys.delete(&profile_id)?)
}

/// Is a key saved? Returns only a hint like "…a1b2", never the key itself.
#[tauri::command]
pub async fn has_api_key(
    state: State<'_, AppState>,
    profile_id: String,
) -> CmdResult<Option<String>> {
    Ok(state.keys.get(&profile_id)?.map(|k| k.hint()))
}

/// Result of "Test connection".
#[derive(Debug, Clone, serde::Serialize)]
pub struct TestResult {
    /// Models the key can use.
    pub models: Vec<String>,
    /// A problem with the chosen model (e.g. it can't see images), if any.
    pub warning: Option<String>,
}

/// Check a profile works, list its models, and check the chosen model (e.g. can it see images?).
#[tauri::command]
pub async fn test_connection(
    state: State<'_, AppState>,
    profile_id: String,
) -> CmdResult<TestResult> {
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
        return Err(CmdError::Invalid("save an API key first".into()));
    }
    let models = kairo_providers::list_models(&profile, key.clone()).await?;
    let warning = if profile.model.is_empty() {
        None
    } else {
        match kairo_providers::build(profile, key) {
            Ok(p) => p.ping().await.err().map(|e| e.to_string()),
            Err(e) => Some(e.to_string()),
        }
    };
    Ok(TestResult { models, warning })
}

/// Short label for the active provider, e.g. "Qwen3-VL-32B-Instruct · 10.10.110.24".
#[tauri::command]
pub async fn get_active_model(state: State<'_, AppState>) -> CmdResult<Option<String>> {
    let s = state.settings.lock().await;
    Ok(s.active().map(|p| {
        let model = p.model.rsplit('/').next().unwrap_or(&p.model);
        let model = if model.is_empty() {
            "no model chosen"
        } else {
            model
        };
        let host = p
            .base_url()
            .split("://")
            .nth(1)
            .and_then(|h| h.split(['/', ':']).next())
            .unwrap_or_default()
            .to_string();
        match p.kind {
            kairo_providers::ProviderKind::Anthropic => format!("{model} · Anthropic"),
            kairo_providers::ProviderKind::OpenAi => format!("{model} · OpenAI"),
            _ => format!("{model} · {host}"),
        }
    }))
}
