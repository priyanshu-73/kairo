//! The **agent loop**: look → ask the AI → check safety → act → wait for the
//! screen to settle → look again, until the task is done.
//!
//! ```text
//!   observe ──▶ provider.step() ──▶ for each step in the batch:
//!     ▲                               scale model → screen pixels
//!     │                               safety gate: Allow / Confirm / Block
//!     │                               perform (interruptible by your mouse)
//!     └──── settle (wait until the screen stops changing) ◀──┘
//! ```
//!
//! Speed tricks used here:
//! - **Batches:** the model sends several steps per turn and they run locally
//!   with no round trip in between.
//! - **Adaptive settle:** after a batch, the loop polls the screen and moves on
//!   as soon as it stops changing, instead of sleeping a fixed time.
//! - **Small pictures:** frames are shrunk to the provider's preferred size on
//!   a background thread.
//!
//! Safety guarantees:
//! - every action passes the [`SafetyGate`] first; "Confirm" waits for the human;
//! - your mouse or keyboard interrupts acting immediately;
//! - the kill switch (`cancel`) stops everything, from any state;
//! - the [`Budget`] stops the session before it overspends.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{broadcast, mpsc, watch};

use crate::action::{Action, Overlay, Step};
use crate::budget::Budget;
use crate::frame::{ChangeDetector, Display, DisplayId, Frame};
use crate::geometry::Scaler;
use crate::ports::{
    element_at, A11yTree, AppLauncher, Confirmer, Element, FrameEncoder, GateDecision,
    HumanInputEvent, InputSink, ModelProvider, Observation, ProviderSession, SafetyGate,
    ScreenSource, StepOutcome, TaskContext,
};
use crate::session::{Event, Session, State};
use crate::{Error, Result};

/// Everything the agent plugs into.
#[derive(Clone)]
pub struct AgentDeps {
    /// Eyes.
    pub screen: Arc<dyn ScreenSource>,
    /// Shrinks frames for the model.
    pub encoder: Arc<dyn FrameEncoder>,
    /// Hands.
    pub input: Arc<dyn InputSink>,
    /// Button labels.
    pub a11y: Arc<dyn A11yTree>,
    /// "Is this safe?"
    pub gate: Arc<dyn SafetyGate>,
    /// "Are you sure?"
    pub confirmer: Arc<dyn Confirmer>,
    /// Opens installed apps by name.
    pub launcher: Arc<dyn AppLauncher>,
}

/// Knobs for one run.
#[derive(Debug, Clone)]
pub struct AgentConfig {
    /// Give up after this many model turns.
    pub max_turns: u32,
    /// Spending cap in micro-USD (`None` = no cap; not recommended).
    pub budget_micro_usd: Option<u64>,
    /// Which display to work on (`None` = the primary one).
    pub display: Option<DisplayId>,
    /// Pause between actions in a batch, so you can follow along.
    pub step_delay: Duration,
    /// Longest wait for the screen to settle after a batch.
    pub settle_max: Duration,
    /// How often to check whether the screen has settled.
    pub settle_poll: Duration,
    /// How long a confirmation waits for your answer.
    pub confirm_timeout: Duration,
    /// Human input right after the task starts doesn't count as a takeover
    /// (you may still be finishing the Enter key press or letting go of the mouse).
    pub input_grace: Duration,
    /// After the model repeats exactly the same steps this many times in a
    /// row, tell it to try something else.
    pub repeat_nudge: u32,
    /// ...and after this many, stop: it is stuck.
    pub repeat_stop: u32,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_turns: 40,
            budget_micro_usd: Some(2_000_000),
            display: None,
            step_delay: Duration::from_millis(60),
            settle_max: Duration::from_millis(1500),
            settle_poll: Duration::from_millis(120),
            confirm_timeout: Duration::from_secs(10),
            input_grace: Duration::from_millis(1500),
            repeat_nudge: 3,
            repeat_stop: 6,
        }
    }
}

/// Things the UI shows while the agent runs.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    /// The session moved to a new state.
    State(State),
    /// The model said something to the user.
    Message(String),
    /// About to perform this action (already safety-checked).
    Acting {
        /// e.g. "click at (120, 40)". Never contains typed text.
        description: String,
    },
    /// Draw this on the overlay (physical pixels).
    Overlay(Overlay),
    /// Running total spent this session.
    Spent {
        /// Micro-USD.
        micro_usd: u64,
    },
}

/// How a run ended without an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentOutcome {
    /// The model said the task is finished.
    Done {
        /// Its last message, if any.
        summary: Option<String>,
    },
    /// You took over the mouse or keyboard.
    Interrupted,
    /// The kill switch was pressed.
    Stopped,
}

/// Ways to stop a run from outside.
pub struct Controls {
    /// Set to `true` to stop (the kill switch).
    pub cancel: watch::Receiver<bool>,
    /// Real human input, from `kairo-input`'s watcher. `None` disables interruption.
    pub human: Option<broadcast::Receiver<HumanInputEvent>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Human,
    Killed,
}

/// Run one task to completion.
pub async fn run(
    task: &str,
    provider: &dyn ModelProvider,
    deps: &AgentDeps,
    cfg: &AgentConfig,
    controls: Controls,
    events: &mpsc::UnboundedSender<AgentEvent>,
) -> Result<AgentOutcome> {
    let mut r = Runner {
        deps,
        cfg,
        cancel_alive: true,
        grace_until: tokio::time::Instant::now() + cfg.input_grace,
        typed: false,
        controls,
        events,
        session: Session::default(),
    };
    match r.run_inner(task, provider).await {
        Ok(outcome) => Ok(outcome),
        Err(e) => {
            if r.session.state().is_active() {
                let _ = r.transition(Event::Error);
            }
            let _ = events.send(AgentEvent::Message(format!("Stopped: {e}")));
            Err(e)
        }
    }
}

struct Runner<'a> {
    deps: &'a AgentDeps,
    cfg: &'a AgentConfig,
    controls: Controls,
    cancel_alive: bool,
    /// Human input before this moment is ignored (grace period).
    grace_until: tokio::time::Instant,
    /// Kairo typed text and hasn't clicked or pressed Enter since (it may be unsent).
    typed: bool,
    events: &'a mpsc::UnboundedSender<AgentEvent>,
    session: Session,
}

/// What we know about the screen right now (physical pixels).
struct Sight {
    image: crate::ports::EncodedImage,
    elements: Vec<Element>,
    app: Option<String>,
}

enum Batch {
    /// The batch ran (perhaps partly). `back_to_planning` is true when a "no"
    /// from the user already moved the session back to Planning.
    Ran {
        outcomes: Vec<StepOutcome>,
        notes: Vec<String>,
        back_to_planning: bool,
    },
    Stopped(Stop),
}

impl<'a> Runner<'a> {
    fn emit(&self, e: AgentEvent) {
        let _ = self.events.send(e);
    }

    fn transition(&mut self, e: Event) -> Result<()> {
        let s = self.session.apply(e)?;
        self.emit(AgentEvent::State(s));
        Ok(())
    }

    fn stopped(&mut self, stop: Stop) -> Result<AgentOutcome> {
        match stop {
            Stop::Human => {
                self.transition(Event::UserInterrupted)?;
                Ok(AgentOutcome::Interrupted)
            }
            Stop::Killed => {
                self.transition(Event::KillSwitch)?;
                Ok(AgentOutcome::Stopped)
            }
        }
    }

    async fn run_inner(
        &mut self,
        task: &str,
        provider: &dyn ModelProvider,
    ) -> Result<AgentOutcome> {
        self.transition(Event::Command)?;

        let display = self.pick_display().await?;
        let scaler = Scaler::new(
            display.origin,
            display.size,
            provider.image_size(display.size),
        );
        let mut budget = Budget {
            limit_micro_usd: self.cfg.budget_micro_usd,
            spent_micro_usd: 0,
            usage: Default::default(),
        };
        let pricing = provider.info().pricing;

        let ctx = TaskContext {
            system: {
                let (sys, folders) = (
                    crate::platform::describe_system(),
                    crate::platform::describe_folders(),
                );
                if folders.is_empty() {
                    sys
                } else {
                    format!("{sys}. {folders}")
                }
            },
            apps: self.deps.launcher.apps().await.unwrap_or_default(),
        };
        let mut psession: Box<dyn ProviderSession> = provider.start(task, &ctx).await?;
        let mut sight = self.look(&display, &scaler, None).await?;
        let mut obs = self.observation(&sight, &scaler, Vec::new(), Vec::new());
        // Loop guard: the last batch of steps, and how many times in a row it came back.
        let mut last_steps: Option<Vec<Step>> = None;
        let mut repeats = 0u32;

        for _ in 0..self.cfg.max_turns {
            // ---- Planning: ask the model (interruptible only by the kill switch).
            let resp = {
                let step = psession.step(obs);
                tokio::select! {
                    r = step => r?,
                    s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, false, self.grace_until) => {
                        return self.stopped(s);
                    }
                }
            };
            let charged = budget.charge(resp.usage, &pricing);
            self.emit(AgentEvent::Spent {
                micro_usd: budget.spent_micro_usd,
            });
            charged?;

            let turn = resp.turn;
            if let Some(m) = turn.message.as_ref().filter(|m| !m.trim().is_empty()) {
                self.emit(AgentEvent::Message(m.clone()));
            }

            if turn.steps.is_empty() {
                if turn.finished {
                    self.transition(Event::Finished)?;
                    return Ok(AgentOutcome::Done {
                        summary: turn.message,
                    });
                }
                // Nothing to do and not finished: look again and nudge.
                sight = self.look(&display, &scaler, None).await?;
                obs = self.observation(
                    &sight,
                    &scaler,
                    Vec::new(),
                    vec![
                        "No actions were returned. Continue the task, or finish if it is complete."
                            .into(),
                    ],
                );
                continue;
            }

            // ---- Loop guard: the same steps again and again means it isn't working.
            if last_steps.as_ref() == Some(&turn.steps) {
                repeats += 1;
            } else {
                repeats = 1;
                last_steps = Some(turn.steps.clone());
            }
            if repeats >= self.cfg.repeat_stop.max(2) {
                let what = first_action(&turn.steps);
                return Err(Error::Other(format!(
                    "Kairo got stuck doing the same thing over and over ({what}), so it stopped. \
                     Try describing the task differently, or do this step yourself."
                )));
            }

            // ---- Acting.
            self.transition(Event::PlanReady)?;
            let batch = self
                .run_batch(
                    &turn.steps,
                    turn.warning.as_deref(),
                    &scaler,
                    &sight,
                    &display,
                )
                .await?;
            let (outcomes, notes, back_to_planning) = match batch {
                Batch::Ran {
                    outcomes,
                    notes,
                    back_to_planning,
                } => (outcomes, notes, back_to_planning),
                Batch::Stopped(s) => return self.stopped(s),
            };

            let all_done = outcomes.iter().all(|o| *o == StepOutcome::Done);
            let mut notes = notes;
            if turn.finished && all_done && !back_to_planning {
                // Don't take "done" on trust right after acting: the last
                // step (e.g. Ctrl+S) may have opened a dialog that still
                // needs an answer. Show the model the result first.
                notes.push(
                    "You said the task is complete, but you have not seen the result of your last \
                     actions yet. Check this new screenshot. If the task really is complete, reply \
                     with no actions and finished. If not (for example a dialog is still open or the \
                     file was not saved), continue."
                        .into(),
                );
            }
            if repeats >= self.cfg.repeat_nudge.max(2) {
                notes.push(format!(
                    "You have now done exactly the same thing {repeats} times in a row, and it is not \
                     working. Do not repeat it. Try a different way, for example keyboard shortcuts, \
                     typing a full path, or a different control."
                ));
            }
            if !back_to_planning {
                // ---- Observing: wait for the screen to settle, then look.
                self.transition(Event::BatchDone)?;
                let settled = match self.settle(&display).await? {
                    Ok(frame) => frame,
                    Err(s) => return self.stopped(s),
                };
                sight = self.look(&display, &scaler, Some(settled)).await?;
                self.transition(Event::Observed)?;
            } else {
                sight = self.look(&display, &scaler, None).await?;
            }
            obs = self.observation(&sight, &scaler, outcomes, notes);
        }

        Err(Error::Other(format!(
            "gave up after {} turns without finishing",
            self.cfg.max_turns
        )))
    }

    async fn pick_display(&self) -> Result<Display> {
        let displays = self.deps.screen.displays().await?;
        let chosen = match self.cfg.display {
            Some(id) => displays.iter().find(|d| d.id == id).cloned(),
            None => displays
                .iter()
                .find(|d| d.primary)
                .or_else(|| displays.first())
                .cloned(),
        };
        chosen.ok_or_else(|| Error::Platform("no display found".into()))
    }

    /// Capture (unless a frame is given), encode on a blocking thread, read the a11y tree.
    async fn look(
        &self,
        display: &Display,
        scaler: &Scaler,
        frame: Option<Frame>,
    ) -> Result<Sight> {
        let frame = match frame {
            Some(f) => f,
            None => self.deps.screen.capture(display.id).await?,
        };
        let encoder = self.deps.encoder.clone();
        let size = scaler.model;
        let encode = async move {
            tokio::task::spawn_blocking(move || encoder.encode(&frame, size))
                .await
                .map_err(|e| Error::Other(format!("encoder thread failed: {e}")))?
        };
        // Read the element list and the window title while the screenshot
        // encodes. Accessibility is a bonus: if it fails, use pixels only.
        let a11y = self.deps.a11y.clone();
        let read = async move {
            let (elements, app) = tokio::join!(a11y.snapshot(), a11y.focused_app());
            (elements.unwrap_or_default(), app.ok().flatten())
        };
        let (image, (elements, app)) = tokio::join!(encode, read);
        let image = image?;
        let bounds = crate::geometry::Rect::new(
            display.origin.x,
            display.origin.y,
            display.size.width,
            display.size.height,
        );
        let elements = elements
            .into_iter()
            .filter(|e| bounds.contains(e.rect.center()))
            .collect();
        Ok(Sight {
            image,
            elements,
            app,
        })
    }

    fn observation(
        &self,
        sight: &Sight,
        scaler: &Scaler,
        outcomes: Vec<StepOutcome>,
        mut notes: Vec<String>,
    ) -> Observation {
        if let Some(app) = &sight.app {
            notes.push(format!("The window in front is titled \"{app}\"."));
        }
        Observation {
            screenshot: Some(sight.image.clone()),
            elements: sight
                .elements
                .iter()
                .filter(|e| e.enabled)
                .map(|e| Element {
                    rect: scaler.rect_to_model(e.rect),
                    ..e.clone()
                })
                .collect(),
            outcomes,
            notes,
        }
    }

    /// Poll until two captures in a row look the same, or `settle_max` passes.
    async fn settle(&mut self, display: &Display) -> Result<std::result::Result<Frame, Stop>> {
        let mut detector = ChangeDetector::default();
        let deadline = tokio::time::Instant::now() + self.cfg.settle_max;
        let mut last = self.deps.screen.capture(display.id).await?;
        detector.changed(&last);
        while tokio::time::Instant::now() < deadline {
            if let Some(s) = self.poll_stop() {
                return Ok(Err(s));
            }
            tokio::time::sleep(self.cfg.settle_poll).await;
            let frame = self.deps.screen.capture(display.id).await?;
            let changed = detector.changed(&frame);
            last = frame;
            if !changed {
                break;
            }
        }
        Ok(Ok(last))
    }

    /// Non-blocking check for kill switch or human input.
    fn poll_stop(&mut self) -> Option<Stop> {
        if *self.controls.cancel.borrow() {
            return Some(Stop::Killed);
        }
        let in_grace = tokio::time::Instant::now() < self.grace_until;
        let closed = loop {
            let h = self.controls.human.as_mut()?;
            match h.try_recv() {
                Ok(HumanInputEvent::KillSwitch) => return Some(Stop::Killed),
                Ok(_) | Err(broadcast::error::TryRecvError::Lagged(_)) if in_grace => continue,
                Ok(_) | Err(broadcast::error::TryRecvError::Lagged(_)) => return Some(Stop::Human),
                Err(broadcast::error::TryRecvError::Empty) => return None,
                Err(broadcast::error::TryRecvError::Closed) => break true,
            }
        };
        if closed {
            self.controls.human = None;
        }
        None
    }

    async fn ask(&mut self, what: &str, why: &str) -> std::result::Result<bool, Stop> {
        let confirmer = self.deps.confirmer.clone();
        let timeout = self.cfg.confirm_timeout;
        // While waiting, your mouse is answering the question: only the kill switch stops us.
        tokio::select! {
            ok = confirmer.confirm(what, why, timeout) => Ok(ok),
            s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, true, self.grace_until) => Err(s),
        }
    }

    async fn run_batch(
        &mut self,
        steps: &[Step],
        warning: Option<&str>,
        scaler: &Scaler,
        sight: &Sight,
        display: &Display,
    ) -> Result<Batch> {
        let n = steps.len();
        let mut outcomes = vec![StepOutcome::Skipped; n];
        let mut notes = Vec::new();

        if let Some(w) = warning {
            self.transition(Event::NeedsConfirmation)?;
            match self.ask("the next steps", w).await {
                Err(s) => return Ok(Batch::Stopped(s)),
                Ok(true) => self.transition(Event::Confirmed)?,
                Ok(false) => {
                    self.transition(Event::Denied)?;
                    notes.push(format!("The user declined these steps ({w}). Choose another approach or ask the user."));
                    return Ok(Batch::Ran {
                        outcomes: vec![StepOutcome::Denied(w.to_string()); n],
                        notes,
                        back_to_planning: true,
                    });
                }
            }
        }

        let focused = sight.elements.iter().find(|e| e.focused);
        for (i, step) in steps.iter().enumerate() {
            if let Some(s) = self.poll_stop() {
                return Ok(Batch::Stopped(s));
            }
            // click_element: check the element is still what the AI saw.
            // A chat list that reordered must not turn "click Asha" into a
            // click on Aravind.
            let clicked = match step {
                Step::Action(Action::ClickElement { id }) => {
                    match self.deps.a11y.locate(id).await {
                        Ok(now) => Some((id.clone(), now)),
                        Err(e) => {
                            let why = e.to_string();
                            notes.push(format!(
                                "Element {id} was not clicked: {why}. Look at the new element list and choose again."
                            ));
                            outcomes[i] =
                                StepOutcome::Failed(format!("element {id} changed: {why}"));
                            break;
                        }
                    }
                }
                _ => None,
            };
            let step = match (&clicked, to_physical(step, scaler, &sight.elements)) {
                // It moved but is the same element: click where it is now.
                (Some((_, Some(now))), Ok(_)) => Step::Action(Action::Click {
                    at: Some(now.center()),
                    button: Default::default(),
                    count: 1,
                    modifiers: vec![],
                }),
                (_, Ok(s)) => s,
                (_, Err(msg)) => {
                    outcomes[i] = StepOutcome::Failed(msg);
                    break;
                }
            };
            let action = match step {
                Step::Overlay(o) => {
                    self.emit(AgentEvent::Overlay(o));
                    outcomes[i] = StepOutcome::Done;
                    continue;
                }
                Step::Action(a) => a,
            };

            // What is being clicked: the element itself for click_element,
            // else whatever is under the point.
            let by_id = clicked
                .as_ref()
                .and_then(|(id, _)| sight.elements.iter().find(|e| &e.id == id));
            let target = by_id.or_else(|| {
                action
                    .target_point()
                    .and_then(|p| element_at(&sight.elements, p))
            });
            // For open_app, the app being opened is what the app rules apply to.
            // Otherwise ask again: an earlier step may have switched windows.
            let live = match &action {
                Action::OpenApp { .. } => None,
                _ => self.deps.a11y.focused_app().await.ok().flatten(),
            };
            let app = match &action {
                Action::OpenApp { name } => Some(name.as_str()),
                _ => live.as_deref().or(sight.app.as_deref()),
            };
            match self
                .deps
                .gate
                .check(&action, target, focused, app, self.typed)
            {
                GateDecision::Allow => {}
                GateDecision::Block(why) => {
                    notes.push(format!(
                        "Blocked by the user's safety policy: {} ({why}).",
                        action.describe()
                    ));
                    outcomes[i] = StepOutcome::Blocked(why);
                    break;
                }
                GateDecision::Confirm(why) => {
                    self.transition(Event::NeedsConfirmation)?;
                    match self.ask(&action.describe(), &why).await {
                        Err(s) => return Ok(Batch::Stopped(s)),
                        Ok(true) => {
                            self.transition(Event::Confirmed)?;
                            // Clicking "Yes" isn't a takeover.
                            self.grace_until =
                                tokio::time::Instant::now() + Duration::from_millis(800);
                        }
                        Ok(false) => {
                            self.transition(Event::Denied)?;
                            notes.push(format!("The user declined: {}. Do not retry it; choose another approach or ask the user.", action.describe()));
                            outcomes[i] = StepOutcome::Denied(why);
                            return Ok(Batch::Ran {
                                outcomes,
                                notes,
                                back_to_planning: true,
                            });
                        }
                    }
                }
            }

            self.emit(AgentEvent::Acting {
                description: action.describe(),
            });
            let result = match &action {
                Action::OpenApp { name } => {
                    // New windows open on the monitor with the pointer: put it on the working display first.
                    let centre = crate::geometry::Point::new(
                        display.origin.x + display.size.width as i32 / 2,
                        display.origin.y + display.size.height as i32 / 2,
                    );
                    let _ = self.deps.input.perform(&Action::Move { to: centre }).await;
                    let launcher = self.deps.launcher.clone();
                    let opened = tokio::select! {
                        r = launcher.open(name) => r,
                        s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, false, self.grace_until) => return Ok(Batch::Stopped(s)),
                    };
                    match opened {
                        Ok(app) => {
                            notes.push(format!("Opened the app \"{app}\"."));
                            // Apps take a moment to show a window.
                            tokio::time::sleep(Duration::from_millis(700)).await;
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                }
                Action::Wait { ms } => {
                    let d = Duration::from_millis((*ms).min(30_000) as u64);
                    tokio::select! {
                        _ = tokio::time::sleep(d) => Ok(()),
                        s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, false, self.grace_until) => return Ok(Batch::Stopped(s)),
                    }
                }
                _ => {
                    let input = self.deps.input.clone();
                    tokio::select! {
                        r = input.perform(&action) => r,
                        s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, false, self.grace_until) => return Ok(Batch::Stopped(s)),
                    }
                }
            };
            if result.is_ok() {
                // Track text that may still be unsent (see the messaging rule in kairo-safety).
                match &action {
                    Action::Type { .. } => self.typed = true,
                    Action::Click { .. } | Action::ClickElement { .. } | Action::OpenApp { .. } => {
                        self.typed = false
                    }
                    Action::Key { combo } if combo.to_string() == "enter" => self.typed = false,
                    _ => {}
                }
            }
            match result {
                Ok(()) => outcomes[i] = StepOutcome::Done,
                Err(e) => {
                    outcomes[i] = StepOutcome::Failed(e.to_string());
                    break;
                }
            }
            if i + 1 < n && !self.cfg.step_delay.is_zero() {
                tokio::select! {
                    _ = tokio::time::sleep(self.cfg.step_delay) => {}
                    s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, false, self.grace_until) => return Ok(Batch::Stopped(s)),
                }
            }
        }
        Ok(Batch::Ran {
            outcomes,
            notes,
            back_to_planning: false,
        })
    }
}

/// Convert a model-space step to screen space, resolving `click_element`.
/// The first action in a batch, in words (never contains typed text).
fn first_action(steps: &[Step]) -> String {
    steps
        .iter()
        .find_map(|s| match s {
            Step::Action(a) => Some(a.describe()),
            _ => None,
        })
        .unwrap_or_else(|| "drawing on the screen".into())
}

fn to_physical(step: &Step, s: &Scaler, elements: &[Element]) -> std::result::Result<Step, String> {
    let p = |pt| s.to_physical(pt);
    Ok(match step {
        Step::Overlay(Overlay::Annotate {
            shape,
            rect,
            label,
            ttl_ms,
        }) => Step::Overlay(Overlay::Annotate {
            shape: *shape,
            rect: s.rect_to_physical(*rect),
            label: label.clone(),
            ttl_ms: *ttl_ms,
        }),
        Step::Overlay(o) => Step::Overlay(o.clone()),
        Step::Action(a) => Step::Action(match a {
            Action::Move { to } => Action::Move { to: p(*to) },
            Action::Click {
                at,
                button,
                count,
                modifiers,
            } => Action::Click {
                at: at.map(p),
                button: *button,
                count: *count,
                modifiers: modifiers.clone(),
            },
            Action::Drag {
                from,
                to,
                modifiers,
            } => Action::Drag {
                from: p(*from),
                to: p(*to),
                modifiers: modifiers.clone(),
            },
            Action::Scroll {
                at,
                dx,
                dy,
                modifiers,
            } => Action::Scroll {
                at: at.map(p),
                dx: *dx,
                dy: *dy,
                modifiers: modifiers.clone(),
            },
            Action::ClickElement { id } => {
                let el = elements
                    .iter()
                    .find(|e| &e.id == id)
                    .ok_or_else(|| format!("no element with id {id} on screen"))?;
                Action::Click {
                    at: Some(el.rect.center()),
                    button: Default::default(),
                    count: 1,
                    modifiers: vec![],
                }
            }
            other => other.clone(),
        }),
    })
}

/// Resolves when the kill switch is pressed or (unless `ignore_human`) the human
/// touches input after the grace deadline.
async fn wait_stop(
    cancel: &mut watch::Receiver<bool>,
    human: &mut Option<broadcast::Receiver<HumanInputEvent>>,
    cancel_alive: &mut bool,
    ignore_human: bool,
    grace_until: tokio::time::Instant,
) -> Stop {
    loop {
        if *cancel.borrow() {
            return Stop::Killed;
        }
        let human_on = !ignore_human && human.is_some();
        tokio::select! {
            r = cancel.changed(), if *cancel_alive => {
                if r.is_err() {
                    *cancel_alive = false; // sender gone: the kill switch can no longer fire
                }
            }
            ev = async { human.as_mut().expect("guarded").recv().await }, if human_on => match ev {
                Ok(HumanInputEvent::KillSwitch) => return Stop::Killed,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {
                    if tokio::time::Instant::now() >= grace_until {
                        return Stop::Human;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => *human = None,
            },
            else => std::future::pending::<()>().await,
        }
    }
}

#[cfg(test)]
mod tests;
