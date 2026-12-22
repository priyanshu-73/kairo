//! Session commands: run a task, answer a confirmation, stop everything.
//!
//! `submit_command` builds the agent from the active provider profile and
//! settings, runs it on a background task, and forwards its events to every
//! window. Eyes and hands come from `kairo-capture` / `kairo-input`.

use std::sync::atomic::{AtomicBool, Ordering};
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
/// Event: where Kairo's ghost pointer is heading (physical pixels).
pub const POINTER_EVENT: &str = "session://pointer";
/// Event: money spent so far this session.
pub const SPENT_EVENT: &str = "session://spent";
/// Empty places on the screen, where the overlay writes answers (desktop pixels).
pub const SPACE_EVENT: &str = "session://space";
/// Event: how many commands wait for the running task to finish.
pub const QUEUE_EVENT: &str = "session://queue";

/// The longest line of waiting commands; older ones are dropped beyond it.
const MAX_QUEUED: usize = 10;

fn queue_len(app: &AppHandle) -> usize {
    app.state::<AppState>().queue.lock().expect("queue").len()
}

fn emit_queue(app: &AppHandle) {
    let _ = app.emit(QUEUE_EVENT, queue_len(app));
}

/// Forget every waiting command. Returns how many there were.
pub fn clear_queue(app: &AppHandle) -> usize {
    let n = std::mem::take(&mut *app.state::<AppState>().queue.lock().expect("queue")).len();
    emit_queue(app);
    n
}

/// The task ended: start the next waiting command, if any.
fn start_next(app: &AppHandle) {
    let next = app
        .state::<AppState>()
        .queue
        .lock()
        .expect("queue")
        .pop_front();
    emit_queue(app);
    let Some(next) = next else { return };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        if let Err(e) = submit_command(app.clone(), state, next).await {
            say(&app, e.to_string());
            // Don't let one bad command strand the rest.
            start_next(&app);
        }
    });
}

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

/// Does a final reply talk *about* the command (it wasn't a task, it was
/// unclear) instead of answering it? Weaker models write these even when told
/// to stay quiet; you only want answers to your questions.
fn is_talk_about_the_task(reply: &str) -> bool {
    const SIGNS: &[&str] = &[
        "actionable",
        "the task",
        "the user",
        "no further instruction",
        "no specific task",
        "no clear task",
        "not a task",
        "not a request",
        "does not specify",
        "doesn't specify",
        "does not correspond",
        "is incomplete",
        "translates to",
    ];
    let r = reply.to_lowercase();
    SIGNS.iter().any(|s| r.contains(s))
}

fn say(app: &AppHandle, text: impl Into<String>) {
    let _ = app.emit(MESSAGE_EVENT, text.into());
}

/// How many commands wait their turn.
#[tauri::command]
pub fn queued_count(app: AppHandle) -> usize {
    queue_len(&app)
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

    // Nothing is sent before setup, nor to a company the user hasn't agreed to.
    if let Some(who) = crate::onboarding::not_agreed(&settings) {
        crate::windows::onboarding::show_consent(&app);
        return Err(CmdError::Invalid(if settings.onboarded {
            format!("Kairo would now send your screen to {who}. Agree to that in setup first (it just opened).")
        } else {
            "Finish setup first: it just opened, and takes about a minute.".into()
        }));
    }

    let mut run = state.run.lock().await;
    if run.is_some() {
        // Busy: line it up. It starts as soon as the running task ends.
        let waiting = {
            let mut q = state.queue.lock().expect("queue");
            if q.len() >= MAX_QUEUED {
                q.pop_front();
            }
            q.push_back(task);
            q.len()
        };
        drop(run);
        tracing::info!(waiting, "command queued");
        emit_queue(&app);
        say(
            &app,
            if waiting == 1 {
                "Got it: I'll do that next.".to_string()
            } else {
                format!("Got it: that's number {waiting} in line.")
            },
        );
        return Ok(());
    }

    let key = state.keys.get(&profile.id)?;
    let speed = settings.cursor_speed.clamp(0.25, 3.0) as f64;
    let provider: Arc<dyn kairo_core::ports::ModelProvider> =
        Arc::from(kairo_providers::build(profile.clone(), key)?);
    if provider.info().pricing == Default::default() {
        // Once per model while Kairo runs: repeating it on every task only
        // covers the screen.
        static TOLD: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
        if !told.contains(&profile.model) {
            told.push(profile.model.clone());
            say(&app, "Note: Kairo doesn't know this model's prices, so the spending limit can't be enforced.");
        }
    }
    let deps = AgentDeps {
        screen: Arc::from(kairo_capture::default_source()?),
        encoder: Arc::new(kairo_capture::encode::AutoEncoder::default()),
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
    *state.task.lock().expect("task") = Some(task.clone());
    let human = Some(state.human.subscribe());

    tracing::info!(provider = ?profile.kind, model = %profile.model, chars = task.chars().count(), "task started");
    // Fold the panel first, or Kairo could click or type into its own text box.
    crate::windows::badge::fold(&app);
    crate::windows::overlay::show(&app);

    // What happened in the last 30 minutes goes along, so follow-ups
    // ("send the same to Priya") make sense. In memory only (see `memory`).
    let remember = settings.session_memory;
    let asked = if remember {
        state.memory.with_context(&task)
    } else {
        // Turned off: forget what was remembered, too.
        state.memory.forget();
        task.clone()
    };

    tauri::async_runtime::spawn(async move {
        let (tx, mut rx) = mpsc::unbounded_channel();
        // The AI's last words, for the memory (not shown while working).
        let last_note = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
        let forward = {
            let app = app.clone();
            let last_note = last_note.clone();
            tauri::async_runtime::spawn(async move {
                // Notes while working are not shown: Kairo just does the
                // task. Only the final answer is (see `Done` below).
                while let Some(ev) = rx.recv().await {
                    match ev {
                        AgentEvent::State(s) => {
                            tracing::debug!(state = ?s, "session state");
                            set_state(&app, s, None).await
                        }
                        AgentEvent::Message(m) => {
                            // Log the length only: model text can contain the user's content.
                            tracing::info!(chars = m.chars().count(), "model message");
                            *last_note.lock().expect("note") = Some(m);
                        }
                        AgentEvent::Acting { description } => {
                            // Descriptions never contain typed text (see Action::describe).
                            tracing::info!(action = %description, "acting");
                            let _ = app.emit(ACTING_EVENT, description);
                        }
                        AgentEvent::Overlay(o) => {
                            let _ = app.emit(OVERLAY_EVENT, o);
                        }
                        AgentEvent::Pointer(p) => {
                            let _ = app.emit(POINTER_EVENT, p);
                        }
                        AgentEvent::FreeSpace(areas) => {
                            let _ = app.emit(SPACE_EVENT, areas);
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
        // On its own task: if something inside crashes, Kairo must not stay
        // "busy" for ever.
        let result = tauri::async_runtime::spawn(async move {
            agent::run(&asked, provider.as_ref(), &deps, &cfg, controls, &tx).await
        })
        .await;
        let _ = forward.await;
        let result = match result {
            Ok(r) => r,
            Err(e) => {
                tracing::error!(error = %e, "the task crashed");
                set_state(&app, SessionState::Failed, None).await;
                Err(kairo_core::Error::Other(
                    "something went wrong inside Kairo. Please try again.".into(),
                ))
            }
        };

        if remember {
            let note = last_note.lock().expect("note").take();
            let (outcome, note) = match &result {
                Ok(AgentOutcome::Done { summary }) => {
                    ("done".to_string(), summary.clone().or(note))
                }
                Ok(AgentOutcome::Interrupted) => (
                    "NOT finished (stopped when the user took over)".into(),
                    note,
                ),
                Ok(AgentOutcome::Stopped) => {
                    ("NOT finished (stopped with the kill switch)".into(), note)
                }
                Err(e) => (format!("NOT finished (failed: {e})"), note),
            };
            app.state::<AppState>()
                .memory
                .remember(&task, &outcome, note.as_deref());
        }

        // Stopping, or taking over the mouse, also drops what was waiting:
        // you are in charge again.
        let go_on = match result {
            Ok(AgentOutcome::Done { summary }) => {
                tracing::info!("task done");
                // The answer, when there is one (a question was asked, or why
                // it couldn't be done). A plain task ends without words.
                if let Some(m) = summary.filter(|m| !m.trim().is_empty()) {
                    if is_talk_about_the_task(&m) {
                        // "The task is incomplete…", "The term X means…":
                        // the model talking to itself, not an answer for you.
                        tracing::info!(chars = m.chars().count(), "reply hidden: not an answer");
                    } else {
                        tracing::info!(chars = m.chars().count(), "answer shown");
                        say(&app, m);
                    }
                }
                true
            }
            Ok(AgentOutcome::Interrupted) => {
                tracing::info!("task interrupted: human input");
                let dropped = clear_queue(&app);
                say(
                    &app,
                    match dropped {
                        0 => "You took over, so Kairo stopped.".to_string(),
                        n => format!(
                            "You took over, so Kairo stopped (and dropped {n} waiting command{}).",
                            if n == 1 { "" } else { "s" }
                        ),
                    },
                );
                false
            }
            Ok(AgentOutcome::Stopped) if STEERING.swap(false, Ordering::SeqCst) => {
                // You said more while it worked: `steer` starts it again
                // with your new words. Nothing to announce.
                tracing::info!("task stopped: changed by voice");
                false
            }
            Ok(AgentOutcome::Stopped) => {
                tracing::info!("task stopped: kill switch");
                clear_queue(&app);
                crate::windows::overlay::hide(&app);
                say(&app, "Stopped.");
                false
            }
            Err(e) => {
                tracing::warn!(error = %e, "task failed");
                // The badge opens its panel to show this.
                say(&app, format!("Stopped: {e}"));
                true
            }
        };
        *app.state::<AppState>().run.lock().await = None;
        if go_on {
            start_next(&app);
        }
        // The overlay hides itself once its last drawing or bubble fades,
        // so "show me where…" answers stay on screen after the task ends.
    });
    Ok(())
}

/// Answer an "are you sure?" question.
#[tauri::command]
pub fn answer_confirm(app: AppHandle, id: u64, yes: bool) {
    confirm::answer(&app, id, yes);
}

/// Microphone button: start (or stop) listening.
#[tauri::command]
pub async fn voice_start(app: AppHandle) -> CmdResult<()> {
    crate::voice::mic_button(&app)
        .await
        .map_err(CmdError::Invalid)
}

/// Stop the running task (if any) without touching voice, wait until it
/// has really stopped, and return what it was asked. Used when you talk
/// while Kairo works.
/// Set while [`steer`] stops a task to restart it with more words.
static STEERING: AtomicBool = AtomicBool::new(false);

/// A spoken command. When a task is running, it isn't put in line: it
/// changes the running task ("open YouTube" … "search for Raj Shamani"),
/// which starts again with both, from where the screen is now.
pub async fn steer(app: &AppHandle, text: String) -> CmdResult<()> {
    let busy = app.state::<AppState>().run.lock().await.is_some();
    if !busy {
        return submit_command(app.clone(), app.state::<AppState>(), text).await;
    }
    STEERING.store(true, Ordering::SeqCst);
    let before = interrupt(app).await;
    STEERING.store(false, Ordering::SeqCst);
    let task = match before.filter(|b| !b.trim().is_empty()) {
        Some(b) => {
            tracing::info!("task changed by voice");
            format!("{b}\nThen the user added: {text}")
        }
        None => text,
    };
    submit_command(app.clone(), app.state::<AppState>(), task).await
}

pub async fn interrupt(app: &AppHandle) -> Option<String> {
    let state = app.state::<AppState>();
    let running = state
        .run
        .lock()
        .await
        .as_ref()
        .map(|tx| tx.send(true))
        .is_some();
    if !running {
        return None;
    }
    confirm::decline_all(app);
    // The agent checks for a stop between steps; give it up to 5 s.
    for _ in 0..50 {
        if state.run.lock().await.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let task = state.task.lock().expect("task").clone();
    task
}

/// The speech models for voice on this computer, and which are downloaded.
#[tauri::command]
pub fn speech_models(app: AppHandle) -> Vec<crate::speech_model::ModelStatus> {
    crate::speech_model::status(&app)
}

/// Download a speech model (progress arrives as `voice://model-progress`).
#[tauri::command]
pub async fn download_speech_model(app: AppHandle, id: String) -> CmdResult<()> {
    crate::speech_model::download(&app, &id)
        .await
        .map_err(CmdError::Invalid)
}

/// Stop listening now and run what was said so far.
#[tauri::command]
pub fn voice_stop(app: AppHandle) {
    crate::voice::finish(&app);
}

/// Stop listening and throw the recording away.
#[tauri::command]
pub fn voice_cancel(app: AppHandle) {
    crate::voice::cancel(&app);
}

/// The kill switch, from the UI.
#[tauri::command]
pub fn kill_switch(app: AppHandle) {
    stop_now(&app);
}

/// Stop everything right now. Used by the hotkey, the tray and the UI.
pub fn stop_now(app: &AppHandle) {
    crate::voice::cancel(app);
    clear_queue(app);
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

#[cfg(test)]
mod tests {
    use super::is_talk_about_the_task;

    #[test]
    fn only_real_answers_are_shown() {
        assert!(is_talk_about_the_task(
            "The task \"It was a\" is incomplete and does not specify an actionable request."
        ));
        assert!(is_talk_about_the_task(
            "The term \"aji\" is Hindi and translates to \"Hey\" in English."
        ));
        assert!(!is_talk_about_the_task(
            "The video has 1M+ views, as shown in the thumbnail."
        ));
        assert!(!is_talk_about_the_task("1M+ views"));
        assert!(!is_talk_about_the_task("Tuesday at 3 pm"));
        assert!(!is_talk_about_the_task("I couldn't find a Save button."));
    }
}
