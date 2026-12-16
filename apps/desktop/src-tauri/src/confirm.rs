//! "Are you sure?" in the UI: the agent's [`Confirmer`] port.
//!
//! The question appears in the badge's panel (and, from M3, as an overlay
//! countdown). No answer before the timeout counts as **no**.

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
}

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

        crate::windows::badge::set_open(&self.app, true, true);
        let _ = self.app.emit(
            CONFIRM_EVENT,
            ConfirmPayload {
                id,
                what: what.into(),
                why: why.into(),
                timeout_ms: timeout.as_millis() as u64,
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

/// Say "no" to every open question (used by the kill switch).
pub fn decline_all(app: &AppHandle) {
    let state = app.state::<AppState>();
    let open: Vec<_> = state
        .confirms
        .lock()
        .expect("confirm map")
        .drain()
        .collect();
    for (_, tx) in open {
        let _ = tx.send(false);
    }
}
