//! Session commands: run a task, answer a confirmation, stop everything.
//!
//! `submit_command` builds the agent from the active provider profile and
//! settings, runs it on a background task, and forwards its events to every
//! window. Eyes and hands come from `kairo-capture` / `kairo-input`; until
//! their M1 backends land, a run stops with a clear "arrives in M1" message.

use std::sync::Arc;
use std::time::Duration;

use kairo_core::agent::{self, AgentConfig, AgentDeps, AgentEvent, AgentOutcome, Controls};
use kairo_core::ports::HumanInputWatcher;
use kairo_core::session::State as SessionState;
use kairo_safety::PolicyGate;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{mpsc, watch};

use crate::confirm::{self, UiConfirmer};
use crate::error::{CmdError, CmdResult};
use crate::state::AppState;

/// Event name the UI listens to for state changes.
pub const STATE_EVENT: &str = "session://state";
/// Event: a message for the user (model text, results, errors).
pub const MESSAGE_EVENT: &str = "session://message";
/// Event: the action being performed right now.
pub const ACTING_EVENT: &str = "session://acting";
/// Event: something to draw on the overlay (physical pixels).
pub const OVERLAY_EVENT: &str = "session://overlay";
/// Event: money spent so far this session.
pub const SPENT_EVENT: &str = "session://spent";

/// Payload of [`STATE_EVENT`].
#[derive(Debug, Clone, Serialize)]
pub struct StatePayload {
    /// New state.
    pub state: SessionState,
    /// Optional message for the user.
    pub message: Option<String>,
}

async fn set_state(app: &AppHandle, s: SessionState, message: Option<String>) {
    *app.state::<AppState>().status.lock().await = s;
    let _ = app.emit(STATE_EVENT, StatePayload { state: s, message });
}

fn say(app: &AppHandle, text: impl Into<String>) {
    let _ = app.emit(MESSAGE_EVENT, text.into());
}

/// Current session state (for windows that open mid-session).
#[tauri::command]
pub async fn get_session_state(state: State<'_, AppState>) -> CmdResult<SessionState> {
    Ok(*state.status.lock().await)
}

/// Run a task described in words.
#[tauri::command]
pub async fn submit_command(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
) -> CmdResult<()> {
    let task = text.trim().to_string();
    if task.is_empty() {
        return Err(CmdError::Invalid("tell Kairo what to do".into()));
    }
    let settings = state.settings.lock().await.clone();
    let Some(profile) = settings.active().cloned() else {
        crate::windows::settings::show(&app);
        return Err(CmdError::Invalid(
            "choose an AI provider in Settings first".into(),
        ));
    };

    let mut run = state.run.lock().await;
    if run.is_some() {
        return Err(CmdError::Invalid(
            "Kairo is already working. Press stop first.".into(),
        ));
    }

    let key = state.keys.get(&profile.id)?;
    let speed = settings.cursor_speed.clamp(0.25, 3.0) as f64;
    let provider: Arc<dyn kairo_core::ports::ModelProvider> =
        Arc::from(kairo_providers::build(profile.clone(), key)?);
    if provider.info().pricing == Default::default() {
        say(&app, "Note: Kairo doesn't know this model's prices, so the spending limit can't be enforced.");
    }
    let deps = AgentDeps {
        screen: Arc::from(kairo_capture::default_source()?),
        encoder: Arc::new(kairo_capture::encode::PngEncoder),
        input: Arc::from(kairo_input::sink_with(kairo_input::InputOptions {
            move_duration: Duration::from_millis((110.0 / speed) as u64),
        })?),
        a11y: Arc::from(kairo_a11y::tree_with(kairo_a11y::A11yOptions {
            read_elements: settings.read_screen_elements,
        })),
        gate: Arc::new(PolicyGate(settings.policy.clone())),
        confirmer: Arc::new(UiConfirmer::new(app.clone())),
        launcher: Arc::new(kairo_apps::SystemLauncher),
    };
    let cfg = AgentConfig {
        budget_micro_usd: Some(profile.budget_micro_usd()),
        confirm_timeout: Duration::from_secs(settings.confirm_timeout_secs.clamp(3, 120) as u64),
        step_delay: Duration::from_millis((60.0 / speed) as u64),
        ..AgentConfig::default()
    };
    let (cancel_tx, cancel_rx) = watch::channel(false);
    *run = Some(cancel_tx);
    drop(run);
    let human = Some(state.human.subscribe());

    tracing::info!(provider = ?profile.kind, model = %profile.model, chars = task.chars().count(), "task started");

    tauri::async_runtime::spawn(async move {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let forward = {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(ev) = rx.recv().await {
                    match ev {
                        AgentEvent::State(s) => {
                            tracing::debug!(state = ?s, "session state");
                            set_state(&app, s, None).await
                        }
                        AgentEvent::Message(m) => {
                            // Log the length only: model text can contain the user's content.
                            tracing::info!(chars = m.chars().count(), "model message");
                            say(&app, m)
                        }
                        AgentEvent::Acting { description } => {
                            // Descriptions never contain typed text (see Action::describe).
                            tracing::info!(action = %description, "acting");
                            let _ = app.emit(ACTING_EVENT, description);
                        }
                        AgentEvent::Overlay(o) => {
                            let _ = app.emit(OVERLAY_EVENT, o);
                        }
                        AgentEvent::Spent { micro_usd } => {
                            let _ = app.emit(SPENT_EVENT, micro_usd);
                        }
                    }
                }
            })
        };

        let controls = Controls {
            cancel: cancel_rx,
            human,
        };
        let result = agent::run(&task, provider.as_ref(), &deps, &cfg, controls, &tx).await;
        drop(tx);
        let _ = forward.await;

        match result {
            Ok(AgentOutcome::Done { .. }) => tracing::info!("task done"),
            Ok(AgentOutcome::Interrupted) => {
                tracing::info!("task interrupted: human input");
                say(&app, "You took over, so Kairo stopped.")
            }
            Ok(AgentOutcome::Stopped) => {
                tracing::info!("task stopped: kill switch");
                say(&app, "Stopped.")
            }
            Err(e) => tracing::warn!(error = %e, "task failed"), // the agent already told the user
        }
        *app.state::<AppState>().run.lock().await = None;
        crate::windows::overlay::hide(&app);
    });
    Ok(())
}

/// Answer an "are you sure?" question.
#[tauri::command]
pub fn answer_confirm(app: AppHandle, id: u64, yes: bool) {
    confirm::answer(&app, id, yes);
}

/// The kill switch, from the UI.
#[tauri::command]
pub fn kill_switch(app: AppHandle) {
    stop_now(&app);
}

/// Stop everything right now. Used by the hotkey, the tray and the UI.
pub fn stop_now(app: &AppHandle) {
    confirm::decline_all(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let running = state
            .run
            .lock()
            .await
            .as_ref()
            .map(|tx| tx.send(true))
            .is_some();
        if !running {
            set_state(&app, SessionState::Idle, None).await;
            crate::windows::overlay::hide(&app);
        }
        tracing::info!(running, "kill switch");
    });
}
