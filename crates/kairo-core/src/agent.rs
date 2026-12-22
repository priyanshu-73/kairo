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

use crate::action::{Action, Modifier, Overlay, Shape, Step};
use crate::budget::Budget;
use crate::frame::{ChangeDetector, Display, DisplayId, Frame};
use crate::geometry::{Point, Rect, Scaler};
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
    /// Longest wait for an app that was just opened to show its window.
    pub app_window_max: Duration,
    /// After Enter (a search, a link, a form): longest wait for the page to
    /// start changing before the settle check.
    pub enter_change_max: Duration,
    /// How long a confirmation waits for your answer.
    pub confirm_timeout: Duration,
    /// Human input right after the task starts doesn't count as a takeover
    /// (you may still be finishing the Enter key press or letting go of the mouse).
    pub input_grace: Duration,
    /// After the model has done exactly the same steps this many times in
    /// one task (back to back or in a cycle), tell it to try something else.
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
            app_window_max: Duration::from_secs(4),
            enter_change_max: Duration::from_millis(1500),
            confirm_timeout: Duration::from_secs(10),
            input_grace: Duration::from_millis(1500),
            repeat_nudge: 2,
            repeat_stop: 3,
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
    /// Kairo's ghost pointer is heading here (physical pixels), before the
    /// safety check, so an "are you sure?" countdown shows where it would act.
    Pointer(Point),
    /// Empty, plain places on the screen Kairo just looked at (desktop
    /// physical pixels, biggest first), where the overlay can write answers
    /// without covering anything. See [`crate::space`].
    FreeSpace(Vec<Rect>),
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
        typed_len: 0,
        in_search: None,
        searched: false,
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
    /// How many letters that unsent text has (a name in a search box is short).
    typed_len: usize,
    /// Is the field Kairo last clicked into a search box? `None` until it clicks.
    /// Text typed into a search box is never a message, so it doesn't arm the
    /// "this may send" confirmation.
    in_search: Option<bool>,
    /// The last thing Kairo typed went into a search box and nothing has
    /// picked a result yet. The next click or Enter picks one, and focus then
    /// moves somewhere unknown (often a chat's message box).
    searched: bool,
    events: &'a mpsc::UnboundedSender<AgentEvent>,
    session: Session,
}

/// What we know about the screen right now (physical pixels).
struct Sight {
    image: crate::ports::EncodedImage,
    elements: Vec<Element>,
    app: Option<String>,
    /// The mouse pointer, when it is on this display (physical pixels).
    pointer: Option<Point>,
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
            default_browser: self.deps.launcher.default_browser().await,
        };
        let mut psession: Box<dyn ProviderSession> = provider.start(task, &ctx).await?;
        let looking = std::time::Instant::now();
        let mut sight = self.look(&display, &scaler, None).await?;
        tracing::info!(
            look_ms = looking.elapsed().as_millis() as u64,
            elements = sight.elements.len(),
            image_kb = sight.image.bytes.len() / 1024,
            "first look"
        );
        let mut obs = self.observation(&sight, &scaler, Vec::new(), Vec::new());
        // Loop guard: the last batch of steps, and how many times in a row it came back.
        // Every batch tried in this task and how often: a cycle (search,
        // click a result, search again…) repeats too, just not back to back.
        let mut tried: Vec<(Vec<Step>, u32)> = Vec::new();
        // Replies in a row with nothing to do, and the last thing it said.
        let mut empty_turns = 0u32;
        let mut last_message: Option<String> = None;

        for turn_no in 1..=self.cfg.max_turns {
            // ---- Planning: ask the model (interruptible only by the kill switch).
            let asked = std::time::Instant::now();
            let resp = {
                let step = psession.step(obs);
                tokio::select! {
                    r = step => r?,
                    s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, false, self.grace_until) => {
                        return self.stopped(s);
                    }
                }
            };
            // How long each part took, so "why is it slow?" has an answer in
            // the log. Numbers only: never what is on the screen or typed.
            tracing::info!(
                turn = turn_no,
                model_ms = asked.elapsed().as_millis() as u64,
                input_tokens = resp.usage.input_tokens,
                output_tokens = resp.usage.output_tokens,
                steps = resp.turn.steps.len(),
                "model replied"
            );
            let charged = budget.charge(resp.usage, &pricing);
            self.emit(AgentEvent::Spent {
                micro_usd: budget.spent_micro_usd,
            });
            charged?;

            let turn = resp.turn;
            if let Some(m) = turn.message.as_ref().filter(|m| !m.trim().is_empty()) {
                self.emit(AgentEvent::Message(m.clone()));
            }

            if let Some(m) = turn.message.as_ref().filter(|m| !m.trim().is_empty()) {
                last_message = Some(m.clone());
            }
            if turn.steps.is_empty() {
                if turn.finished {
                    self.transition(Event::Finished)?;
                    return Ok(AgentOutcome::Done {
                        summary: turn.message,
                    });
                }
                // Nothing to do, again. With something said (an answer, or a
                // question for you), that is the end of it; with nothing at
                // all, it is stuck. Never ask forever (it once asked 34 times).
                empty_turns += 1;
                if empty_turns >= 2 && last_message.is_some() {
                    tracing::info!(empty_turns, "finished: replies without steps");
                    self.transition(Event::Finished)?;
                    return Ok(AgentOutcome::Done {
                        summary: last_message,
                    });
                }
                if empty_turns >= 3 {
                    return Err(Error::Other(
                        "The AI kept replying without doing anything, so Kairo stopped. \
                         Try saying the task differently, or pick a stronger model in Settings."
                            .into(),
                    ));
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

            empty_turns = 0;

            // ---- Loop guard: the same steps again and again means it isn't working.
            // Scrolling and waiting repeat on purpose (down a long page,
            // for a slow download), so they never count.
            let repeats = if only_scroll_or_wait(&turn.steps) {
                0
            } else if let Some(seen) = tried.iter_mut().find(|(t, _)| same_attempt(t, &turn.steps))
            {
                seen.1 += 1;
                seen.1
            } else {
                tried.push((turn.steps.clone(), 1));
                1
            };
            if repeats > 0 && repeats >= self.cfg.repeat_stop.max(2) {
                let what = first_action(&turn.steps);
                return Err(Error::Other(format!(
                    "Kairo got stuck doing the same thing over and over ({what}), so it stopped. \
                     Try describing the task differently, or do this step yourself."
                )));
            }

            // ---- Acting.
            self.transition(Event::PlanReady)?;
            let acted = std::time::Instant::now();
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
            // Only drawings and words (an answer, "this is the Save button"):
            // nothing on the screen changed, so there is nothing to check.
            // Finish now instead of paying for another look and model turn.
            let only_overlay = turn.steps.iter().all(|s| matches!(s, Step::Overlay(_)));
            if turn.finished && all_done && !back_to_planning && only_overlay {
                self.transition(Event::Finished)?;
                return Ok(AgentOutcome::Done {
                    summary: turn.message,
                });
            }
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
            if repeats > 0 && repeats >= self.cfg.repeat_nudge.max(2) {
                notes.push(format!(
                    "You have now done exactly the same thing {repeats} times in this task, and it is not \
                     working (going round in a circle counts too, e.g. search, click a result, search \
                     again). Do not repeat it. Try a different way, for example the keyboard (down then \
                     enter to pick a search result), typing a full path, or a different control. If you \
                     can't, stop and tell the user in one sentence."
                ));
            }
            if !back_to_planning {
                // ---- Observing: wait for the screen to settle, then look.
                self.transition(Event::BatchDone)?;
                let act_ms = acted.elapsed().as_millis() as u64;
                let settling = std::time::Instant::now();
                // After Enter a page loads: for a moment it looks the same,
                // and the settle check would call it done (a search was typed
                // again and again, 150 ms after each Enter). Wait for the
                // change to start first.
                if ends_with_enter(&turn.steps) {
                    if let Ok(now) = self.deps.screen.capture(display.id).await {
                        let max = self.cfg.enter_change_max;
                        match self.wait_for_change(&display, &now, max, 0.01).await? {
                            Err(s) => return self.stopped(s),
                            Ok(ms) => {
                                tracing::info!(changed_ms = ms, "waited for the page after enter")
                            }
                        }
                    }
                }
                let settled = match self.settle(&display).await? {
                    Ok(frame) => frame,
                    Err(s) => return self.stopped(s),
                };
                let settle_ms = settling.elapsed().as_millis() as u64;
                let looking = std::time::Instant::now();
                sight = self.look(&display, &scaler, Some(settled)).await?;
                tracing::info!(
                    turn = turn_no,
                    act_ms,
                    settle_ms,
                    look_ms = looking.elapsed().as_millis() as u64,
                    elements = sight.elements.len(),
                    image_kb = sight.image.bytes.len() / 1024,
                    "looked again"
                );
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
        // Find empty places for the overlay's answers on the same picture,
        // on the same worker thread, while it is still in memory.
        let encode = async move {
            tokio::task::spawn_blocking(move || {
                let free = crate::space::free_areas(&frame, &crate::space::SpaceOptions::default());
                encoder.encode(&frame, size).map(|img| (img, free))
            })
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
        let (image, free) = image?;
        self.emit(AgentEvent::FreeSpace(
            free.into_iter()
                .map(|r| {
                    Rect::new(
                        r.x + display.origin.x,
                        r.y + display.origin.y,
                        r.width,
                        r.height,
                    )
                })
                .collect(),
        ));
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
        let pointer = self
            .deps
            .input
            .pointer()
            .await
            .filter(|p| bounds.contains(*p));
        Ok(Sight {
            image,
            elements,
            app,
            pointer,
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
            // After a click, this is where it landed.
            pointer: sight.pointer.map(|p| scaler.to_model(p)),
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

    /// After opening an app: wait until a big part of the screen changes (its
    /// window appeared, or an open one came to the front), or `app_window_max`
    /// passes. The settle check alone can't tell: before the window shows,
    /// the screen is still and looks "settled".
    async fn wait_for_window(
        &mut self,
        display: &Display,
        before: Option<Frame>,
    ) -> Result<Option<Stop>> {
        let Some(before) = before else {
            tokio::time::sleep(Duration::from_millis(700)).await;
            return Ok(None);
        };
        // A window, not the dock's launch animation or the pointer.
        let max = self.cfg.app_window_max;
        match self.wait_for_change(display, &before, max, 0.05).await? {
            Err(s) => return Ok(Some(s)),
            Ok(Some(ms)) => tracing::info!(ms, "app window showed"),
            Ok(None) => tracing::info!("no new window seen after opening the app"),
        }
        Ok(None)
    }

    /// Wait until at least `fraction` of the screen differs from `before`, or
    /// `max` passes. `Ok(Some(ms))` when it changed, `Ok(None)` when not.
    async fn wait_for_change(
        &mut self,
        display: &Display,
        before: &Frame,
        max: Duration,
        fraction: f32,
    ) -> Result<std::result::Result<Option<u64>, Stop>> {
        let mut detector = ChangeDetector::default();
        detector.min_changed_fraction = fraction;
        detector.changed(before);
        let started = tokio::time::Instant::now();
        let deadline = started + max;
        while tokio::time::Instant::now() < deadline {
            if let Some(s) = self.poll_stop() {
                return Ok(Err(s));
            }
            let pause = self.cfg.settle_poll.max(Duration::from_millis(100));
            tokio::time::sleep(pause.min(max)).await;
            let frame = self.deps.screen.capture(display.id).await?;
            if detector.changed(&frame) {
                return Ok(Ok(Some(started.elapsed().as_millis() as u64)));
            }
        }
        Ok(Ok(None))
    }

    /// In the browser in front: put the cursor in the address bar (Ctrl+L,
    /// which every browser has, rather than guessing where the bar is), type
    /// the address and press Enter, so you see it happen.
    async fn go_to(&mut self, url: &str) -> Result<std::result::Result<(), Stop>> {
        let combo = |c: &str| crate::action::KeyCombo::parse(c).expect("a valid combo");
        let steps = [
            Action::Key {
                combo: combo("ctrl+l"),
            },
            Action::Type {
                text: url.to_string(),
            },
            Action::Key {
                combo: combo("enter"),
            },
        ];
        for step in steps {
            if let Some(s) = self.poll_stop() {
                return Ok(Err(s));
            }
            self.emit(AgentEvent::Acting {
                description: step.describe(),
            });
            self.deps.input.perform(&step).await?;
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        Ok(Ok(()))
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
                Ok(e) => {
                    tracing::info!(input = ?e, "you took over");
                    return Some(Stop::Human);
                }
                Err(broadcast::error::TryRecvError::Lagged(n)) => {
                    tracing::info!(missed = n, "you took over (many inputs)");
                    return Some(Stop::Human);
                }
                Err(broadcast::error::TryRecvError::Empty) => return None,
                Err(broadcast::error::TryRecvError::Closed) => break true,
            }
        };
        if closed {
            self.controls.human = None;
        }
        None
    }

    /// Could this action send what Kairo typed (the messaging rule)?
    /// Enter can always send. A click sends only on a Send button: when the
    /// button's name is known the label rule asks instead, and when it isn't,
    /// only after a real message, not a name typed into a search box.
    fn may_send(&self, action: &Action, target: Option<&Element>) -> bool {
        // A line break that is typed (not pasted) is an Enter press.
        if let Action::Type { text } = action {
            return has_line_break(text)
                && self.in_search != Some(true)
                && !(self.deps.input.can_paste() && text.chars().count() >= PASTE_FROM);
        }
        if !self.typed {
            return false;
        }
        match action {
            Action::Click { .. } | Action::ClickElement { .. } => {
                // A nameless icon button tells us no more than nothing.
                target.is_none_or(|t| t.name.trim().is_empty()) && self.typed_len >= MESSAGE_LEN
            }
            _ => true,
        }
    }

    async fn ask(&mut self, what: &str, why: &str) -> std::result::Result<bool, Stop> {
        let confirmer = self.deps.confirmer.clone();
        let timeout = self.cfg.confirm_timeout;
        // The action in words only (never typed text), and how long it took.
        tracing::info!(action = %what, "asking before acting");
        let asked = std::time::Instant::now();
        // While waiting, your mouse is answering the question: only the kill switch stops us.
        let answer = tokio::select! {
            ok = confirmer.confirm(what, why, timeout) => Ok(ok),
            s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, true, self.grace_until) => Err(s),
        };
        tracing::info!(
            yes = matches!(answer, Ok(true)),
            waited_ms = asked.elapsed().as_millis() as u64,
            "answered"
        );
        answer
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

        // Which field has the keyboard. The list is from before this batch,
        // so a click or a Tab can make it out of date.
        let mut focused = sight.elements.iter().find(|e| e.focused).cloned();
        let mut focus_known = true;
        let password_near = sight.elements.iter().any(|e| e.sensitive);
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

            if let Some(p) = action.target_point() {
                self.emit(AgentEvent::Pointer(p));
            }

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
            if matches!(action, Action::Type { .. }) {
                match self.deps.a11y.password_focused().await {
                    Some(true) => {
                        let mut f = focused.take().unwrap_or_else(unknown_field);
                        f.sensitive = true;
                        focused = Some(f);
                    }
                    Some(false) => {
                        if let Some(f) = &mut focused {
                            f.sensitive = false;
                        }
                    }
                    // Can't tell, and there is a password field here: look
                    // again before typing anything.
                    None if !focus_known && password_near => {
                        notes.push(
                            "Nothing was typed: there is a password field here and Kairo wasn't sure \
                             which field has the keyboard. Look at the new screenshot and element \
                             list, then type into the right field in a new turn. Never type passwords."
                                .into(),
                        );
                        outcomes[i] = StepOutcome::Failed("not sure which field has focus".into());
                        break;
                    }
                    None => {}
                }
            }
            match self.deps.gate.check(
                &action,
                target,
                focused.as_ref(),
                app,
                self.may_send(&action, target),
            ) {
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
                    // New windows open on the monitor with the pointer. Only when
                    // it is on another monitor is it moved (to the middle of this
                    // one); otherwise it stays where it is. Unknown (Wayland):
                    // move it, as the window must open where Kairo looks.
                    let bounds = Rect::new(
                        display.origin.x,
                        display.origin.y,
                        display.size.width,
                        display.size.height,
                    );
                    let here = self.deps.input.pointer().await;
                    if !here.is_some_and(|p| bounds.contains(p)) {
                        let _ = self
                            .deps
                            .input
                            .perform(&Action::Move {
                                to: bounds.center(),
                            })
                            .await;
                    }
                    let before = self.deps.screen.capture(display.id).await.ok();
                    // A website: open the browser, then type the address in its
                    // address bar like a person would (see `go_to`).
                    let url = crate::action::web_address(name);
                    let target = if url.is_some() { "browser" } else { name.as_str() };
                    let launcher = self.deps.launcher.clone();
                    let opened = tokio::select! {
                        r = launcher.open(target) => r,
                        s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, false, self.grace_until) => return Ok(Batch::Stopped(s)),
                    };
                    match opened {
                        Ok(app) => {
                            // Apps take a moment (Chrome 1-3 s) to show a window. Looking
                            // too soon shows no window, and the model opens the app again.
                            if let Some(s) = self.wait_for_window(display, before).await? {
                                return Ok(Batch::Stopped(s));
                            }
                            match &url {
                                Some(url) => {
                                    notes.push(format!(
                                        "Opened {url} in {app} (typed into its address bar). \
                                         Don't open it again: if the page is still loading, wait."
                                    ));
                                    match self.go_to(url).await {
                                        Ok(Ok(())) => Ok(()),
                                        Ok(Err(s)) => return Ok(Batch::Stopped(s)),
                                        Err(e) => Err(e),
                                    }
                                }
                                None => {
                                    notes.push(format!(
                                        "Opened the app \"{app}\". Don't open it again: if its window \
                                         isn't showing yet, it is still starting, so wait."
                                    ));
                                    Ok(())
                                }
                            }
                        }
                        Err(e) => Err(e),
                    }
                }
                Action::ClickElement { id } => match self.deps.a11y.activate(id).await {
                    Ok(true) => {
                        // The app reacts on its own time, as after a click.
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        Ok(())
                    }
                    Ok(false) => Err(crate::Error::Unsupported(format!(
                        "element {id} can't be pressed here; click its position on the screenshot instead"
                    ))),
                    Err(e) => Err(e),
                },
                Action::Wait { ms } => {
                    let d = Duration::from_millis(wait_ms(steps, i, *ms) as u64);
                    tokio::select! {
                        _ = tokio::time::sleep(d) => Ok(()),
                        s = wait_stop(&mut self.controls.cancel, &mut self.controls.human, &mut self.cancel_alive, false, self.grace_until) => return Ok(Batch::Stopped(s)),
                    }
                }
                // Long text is pasted, not typed: about 12 s faster for an
                // email, and it lands whole. Terminals don't paste with
                // Ctrl+V, so text there is still typed.
                Action::Type { text }
                    if text.chars().count() >= PASTE_FROM && !app.is_some_and(looks_like_terminal) =>
                {
                    let input = self.deps.input.clone();
                    let pasted = async {
                        match input.paste(text).await {
                            Ok(true) => Ok(()),
                            // The safety check expected a paste. Typing the
                            // line breaks would press Enter instead.
                            Ok(false) if input.can_paste() && has_line_break(text) => {
                                Err(Error::Platform(
                                    "the clipboard was busy, so nothing was typed; try again".into(),
                                ))
                            }
                            Ok(false) => input.perform(&action).await,
                            Err(e) => Err(e),
                        }
                    };
                    tokio::select! {
                        r = pasted => r,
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
                match &action {
                    Action::Click { .. } | Action::ClickElement { .. } => {
                        // Clicking a field focuses it. Anything else (a label,
                        // an unnamed spot) may have moved focus anywhere.
                        focus_known = target.is_some_and(|t| t.sensitive || t.role == "text field");
                        focused = target.filter(|_| focus_known).cloned();
                    }
                    Action::Key { combo } if moves_focus(&combo.to_string()) => {
                        focus_known = false;
                        focused = None;
                    }
                    Action::OpenApp { .. } => {
                        focus_known = false;
                        focused = None;
                    }
                    _ => {}
                }
                // Track text that may still be unsent (see the messaging rule in kairo-safety).
                match &action {
                    Action::Type { text } => {
                        // Unknown field: treat it as a message box (the safe side).
                        let search = self.in_search.unwrap_or(false);
                        self.typed_len =
                            if self.typed { self.typed_len } else { 0 } + text.chars().count();
                        self.typed = !search;
                        self.searched = search;
                    }
                    Action::Click { .. } | Action::ClickElement { .. } => {
                        self.typed = false;
                        // Right after a search, a click picks a result: where
                        // typing goes next is unknown. Otherwise judge the field.
                        self.in_search = if self.searched {
                            None
                        } else {
                            Some(target.is_some_and(is_search_field))
                        };
                        self.searched = false;
                    }
                    Action::OpenApp { .. } => {
                        self.typed = false;
                        self.in_search = None;
                        self.searched = false;
                    }
                    Action::Key { combo } => {
                        let c = combo.to_string();
                        if c == "enter" {
                            self.typed = false;
                        }
                        // Up/Down right after typing moves through suggestions
                        // (a person, a search result): that text was a search,
                        // so the Enter that picks one doesn't send anything.
                        // Only short text: a long message stays "may send".
                        if matches!(c.as_str(), "up" | "down") && self.typed_len < MESSAGE_LEN {
                            self.typed = false;
                        }
                        // Arrow keys move through search results; anything
                        // else (Enter, Escape, Tab, shortcuts) may move focus.
                        if !matches!(c.as_str(), "up" | "down" | "left" | "right") {
                            self.in_search = None;
                            self.searched = false;
                        }
                        // The address bar or a find/search box: what is typed
                        // next is a web address or a search, not a message.
                        if matches!(
                            c.as_str(),
                            "ctrl+l" | "alt+d" | "f6" | "ctrl+k" | "ctrl+f" | "ctrl+e"
                        ) {
                            self.in_search = Some(true);
                        }
                    }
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

/// The same attempt again: the same steps, or the same start (click the same
/// place and type the same text) with only a different ending.
fn same_attempt(last: &[Step], now: &[Step]) -> bool {
    if last == now {
        return true;
    }
    // The same keys and clicks with waits, an Escape or a few extra steps
    // mixed in ("super+up, super+right…" then "escape, super+up, super+right…").
    let acts = |s: &[Step]| -> Vec<Step> {
        s.iter()
            .filter(|x| !matches!(x, Step::Action(Action::Wait { .. })))
            .filter(|x| !matches!(x, Step::Action(Action::Key { combo }) if combo.to_string() == "escape"))
            .cloned()
            .collect()
    };
    let (a, b) = (acts(last), acts(now));
    let (short, long) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    if short.len() >= 3 && is_subsequence(short, long) {
        return true;
    }
    let start = |s: &[Step]| s.iter().take(2).cloned().collect::<Vec<_>>();
    now.len() >= 2
        && last.len() >= 2
        && start(last) == start(now)
        && now
            .iter()
            .take(2)
            .any(|s| matches!(s, Step::Action(Action::Type { .. })))
}

/// Are all of `short`'s steps in `long`, in the same order?
fn is_subsequence(short: &[Step], long: &[Step]) -> bool {
    let mut it = long.iter();
    short.iter().all(|s| it.any(|l| l == s))
}

/// How long a wait step really waits. Kairo already waits for the screen to
/// settle after every batch, so a wait at the end of a batch is skipped and
/// one between steps is kept short (models ask for 2-5 s after every click:
/// a third of a task's time). A batch that only waits (a page loading) gets
/// up to 3 s.
fn wait_ms(steps: &[Step], i: usize, asked: u32) -> u32 {
    let is_wait = |s: &Step| matches!(s, Step::Action(Action::Wait { .. }));
    if steps.iter().all(is_wait) {
        asked.min(3_000)
    } else if steps[i + 1..].iter().all(is_wait) {
        0
    } else {
        // After a plain key (arrows, Tab, Super+Left) or typing nothing loads:
        // a short pause is enough. After a click, Enter, opening an app or a
        // Ctrl/Alt shortcut (a new window, a dialog) something may appear.
        let before = steps[..i].iter().rev().find(|s| !is_wait(s));
        let light = match before {
            Some(Step::Action(Action::Type { .. })) => true,
            Some(Step::Action(Action::Key { combo })) => {
                combo.key != "enter"
                    && !combo
                        .modifiers
                        .iter()
                        .any(|m| matches!(m, Modifier::Ctrl | Modifier::Alt))
            }
            _ => false,
        };
        asked.min(if light { 300 } else { 1_000 })
    }
}

/// Is Enter the last thing the batch did (waits don't count)?
fn ends_with_enter(steps: &[Step]) -> bool {
    steps
        .iter()
        .rev()
        .find(|s| !matches!(s, Step::Action(Action::Wait { .. })))
        .is_some_and(
            |s| matches!(s, Step::Action(Action::Key { combo }) if combo.to_string() == "enter"),
        )
}

/// Only scrolls and waits: fine to repeat, so the loop guard ignores it.
fn only_scroll_or_wait(steps: &[Step]) -> bool {
    steps
        .iter()
        .all(|s| matches!(s, Step::Action(Action::Scroll { .. } | Action::Wait { .. })))
}

/// Unsent text at least this long is treated as a message, not a search.
const MESSAGE_LEN: usize = 20;

/// Does this text press Enter when it is typed key by key?
fn has_line_break(text: &str) -> bool {
    text.contains(['\n', '\r'])
}

/// Can this key move the keyboard to another field? Moving the cursor and
/// editing can't; anything else (Tab, Enter, shortcuts) might.
fn moves_focus(combo: &str) -> bool {
    !matches!(
        combo,
        "up" | "down"
            | "left"
            | "right"
            | "home"
            | "end"
            | "backspace"
            | "delete"
            | "ctrl+a"
            | "ctrl+c"
            | "ctrl+v"
            | "ctrl+z"
    )
}

/// Stands for a focused field that isn't in the element list.
fn unknown_field() -> Element {
    Element {
        id: String::new(),
        role: "text field".into(),
        name: String::new(),
        rect: Rect::new(0, 0, 0, 0),
        enabled: true,
        focused: true,
        sensitive: false,
    }
}

/// Text at least this long is pasted instead of typed.
const PASTE_FROM: usize = 40;

/// Does the window title look like a terminal ("Terminal", "user@host: ~/src")?
fn looks_like_terminal(title: &str) -> bool {
    let t = title.to_lowercase();
    let named = [
        "terminal",
        "konsole",
        "xterm",
        "alacritty",
        "kitty",
        "tilix",
        "wezterm",
        "powershell",
        "cmd.exe",
        "command prompt",
        "terminator",
        "guake",
        "yakuake",
    ]
    .iter()
    .any(|n| t.contains(n));
    // Shells put "user@host: ~/folder" in the title.
    let prompt = t.contains('@') && t.contains(':') && (t.contains('~') || t.contains('/'));
    named || prompt
}

/// Is this element a search box (by its accessibility role or label)?
///
/// Only the label counts, never the position: a chat list near the top of
/// the window looks just like a search bar in pixels, and getting this wrong
/// would skip the "right person?" question for a real message.
fn is_search_field(e: &Element) -> bool {
    let s = format!("{} {}", e.role, e.name).to_lowercase();
    ["search", "find", "look up", "filter"]
        .iter()
        .any(|w| s.contains(w))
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

/// Where an annotation really goes, in physical pixels:
/// - around the named element's real bounds, when the model named one;
/// - else the model's box, snapped to an element it clearly means (they
///   overlap by half or more), so circles hug the real button;
/// - always kept inside the screen the model was looking at.
fn annotation_rect(
    shape: Shape,
    rect: Rect,
    element: Option<&str>,
    s: &Scaler,
    elements: &[Element],
) -> Rect {
    let named = element.and_then(|id| elements.iter().find(|e| e.id == id && e.placed()));
    let r = match named {
        Some(e) => e.rect,
        None => {
            let r = s.rect_to_physical(rect);
            if shape == Shape::Arrow {
                r // an arrow's box is a direction, not a thing
            } else {
                elements
                    .iter()
                    .map(|e| (overlap(r, e.rect), e))
                    .filter(|(o, _)| *o >= 0.5)
                    .max_by(|a, b| a.0.total_cmp(&b.0))
                    .map_or(r, |(_, e)| e.rect)
            }
        }
    };
    clamp_rect(
        r,
        Rect::new(s.origin.x, s.origin.y, s.physical.width, s.physical.height),
    )
}

/// How much two boxes are the same box: shared area / combined area (0..1).
fn overlap(a: Rect, b: Rect) -> f64 {
    let x0 = a.x.max(b.x) as i64;
    let y0 = a.y.max(b.y) as i64;
    let x1 = (a.x as i64 + a.width as i64).min(b.x as i64 + b.width as i64);
    let y1 = (a.y as i64 + a.height as i64).min(b.y as i64 + b.height as i64);
    let shared = ((x1 - x0).max(0) * (y1 - y0).max(0)) as f64;
    let total = a.width as f64 * a.height as f64 + b.width as f64 * b.height as f64 - shared;
    if total <= 0.0 {
        0.0
    } else {
        shared / total
    }
}

/// Keep `r` inside `screen` (moved first, shrunk only if it is bigger).
fn clamp_rect(r: Rect, screen: Rect) -> Rect {
    let w = r.width.clamp(1, screen.width.max(1));
    let h = r.height.clamp(1, screen.height.max(1));
    let max_x = screen.x + (screen.width - w) as i32;
    let max_y = screen.y + (screen.height - h) as i32;
    Rect::new(r.x.clamp(screen.x, max_x), r.y.clamp(screen.y, max_y), w, h)
}

fn to_physical(step: &Step, s: &Scaler, elements: &[Element]) -> std::result::Result<Step, String> {
    let p = |pt| s.to_physical(pt);
    Ok(match step {
        Step::Overlay(Overlay::Annotate {
            shape,
            rect,
            element,
            label,
            ttl_ms,
        }) => Step::Overlay(Overlay::Annotate {
            shape: *shape,
            rect: annotation_rect(*shape, *rect, element.as_deref(), s, elements),
            element: None,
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
                if !el.placed() {
                    // Position unknown: it is pressed by id (see `A11yTree::activate`).
                    return Ok(Step::Action(Action::ClickElement { id: id.clone() }));
                }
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
                        tracing::info!(input = ?ev.ok(), "you took over");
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
