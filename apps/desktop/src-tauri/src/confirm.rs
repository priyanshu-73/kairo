//! "Are you sure?" in the UI: the agent's [`Confirmer`] port.
//!
//! The question appears in the badge's panel (and, from M3, as an overlay
//! countdown). No answer before the timeout counts as **no**.
//!
//! While voice is on you can also answer by saying "yes" or "no" (see
//! `voice::act_on`). Nothing is read aloud.

use std::sync::atomic::Ordering;
use std::time::Duration;

use async_trait::async_trait;
use kairo_core::ports::Confirmer;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

use crate::state::AppState;

/// Event the UI listens to for questions.
pub const CONFIRM_EVENT: &str = "session://confirm";
/// Event telling the UI a question was answered or timed out.
pub const CONFIRM_DONE_EVENT: &str = "session://confirm-done";

/// Payload of [`CONFIRM_EVENT`].
#[derive(Debug, Clone, Serialize)]
pub struct ConfirmPayload {
    /// Answer with `answer_confirm(id, yes)`.
    pub id: u64,
    /// What Kairo is about to do.
    pub what: String,
    /// Why it's asking.
    pub why: String,
    /// How long the UI should count down.
    pub timeout_ms: u64,
    /// Voice is on: you can say "yes" or "no".
    pub by_voice: bool,
}

/// Questions you can answer by voice get at least this long.
const VOICE_TIMEOUT: Duration = Duration::from_secs(20);

/// Asks through the desktop UI.
pub struct UiConfirmer {
    app: AppHandle,
}

impl UiConfirmer {
    /// Create for this app.
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

#[async_trait]
impl Confirmer for UiConfirmer {
    async fn confirm(&self, what: &str, why: &str, timeout: Duration) -> bool {
        let state = self.app.state::<AppState>();
        let id = state.next_confirm.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        state.confirms.lock().expect("confirm map").insert(id, tx);

        // Voice on (live listening, or hold-to-talk set up): you can answer
        // "yes" or "no" out loud. The question is only shown, never spoken.
        let by_voice =
            crate::voice::is_listening(&self.app) || state.settings.lock().await.voice_enabled;
        let timeout = if by_voice {
            timeout.max(VOICE_TIMEOUT)
        } else {
            timeout
        };
        crate::windows::badge::set_open(&self.app, true, true);
        let _ = self.app.emit(
            CONFIRM_EVENT,
            ConfirmPayload {
                id,
                what: what.into(),
                why: why.into(),
                timeout_ms: timeout.as_millis() as u64,
                by_voice,
            },
        );
        let yes = matches!(tokio::time::timeout(timeout, rx).await, Ok(Ok(true)));
        state.confirms.lock().expect("confirm map").remove(&id);
        let _ = self.app.emit(CONFIRM_DONE_EVENT, id);
        yes
    }
}

/// Answer an open question. Unknown or expired ids are ignored.
pub fn answer(app: &AppHandle, id: u64, yes: bool) {
    let state = app.state::<AppState>();
    let tx = state.confirms.lock().expect("confirm map").remove(&id);
    if let Some(tx) = tx {
        let _ = tx.send(yes);
    }
}

/// Is Kairo waiting for a yes or no?
pub fn is_open(app: &AppHandle) -> bool {
    !app.state::<AppState>()
        .confirms
        .lock()
        .expect("confirm map")
        .is_empty()
}

/// Answer every open question (normally just one) with a spoken yes or no.
pub fn answer_all(app: &AppHandle, yes: bool) {
    let state = app.state::<AppState>();
    let open: Vec<_> = state
        .confirms
        .lock()
        .expect("confirm map")
        .drain()
        .collect();
    for (_, tx) in open {
        let _ = tx.send(yes);
    }
}

/// Say "no" to every open question (used by the kill switch).
pub fn decline_all(app: &AppHandle) {
    answer_all(app, false);
}
