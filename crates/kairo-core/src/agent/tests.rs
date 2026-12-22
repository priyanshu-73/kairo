//! Agent-loop tests with fake eyes, hands, AI, safety and human.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use tokio::sync::{broadcast, mpsc, watch};

use super::*;
use crate::action::{ModelTurn, MouseButton};
use crate::budget::{Pricing, Usage};
use crate::frame::PixelFormat;
use crate::geometry::{Point, Rect, Size};
use crate::ports::{EncodedImage, ProviderInfo, ProviderMode, TaskContext, TurnResponse};

// ---------- fakes ----------

struct FakeScreen;
#[async_trait]
impl ScreenSource for FakeScreen {
    async fn displays(&self) -> Result<Vec<Display>> {
        Ok(vec![Display {
            id: 1,
            name: "fake".into(),
            origin: Point::new(0, 0),
            size: Size::new(400, 200),
            scale_factor: 1.0,
            primary: true,
        }])
    }
    async fn capture(&self, display: DisplayId) -> Result<Frame> {
        Ok(Frame {
            display,
            size: Size::new(400, 200),
            stride: 1600,
            format: PixelFormat::Bgra8,
            data: vec![40u8; 400 * 200 * 4].into(),
            captured_at: Instant::now(),
        })
    }
}

struct FakeEncoder;
impl FrameEncoder for FakeEncoder {
    fn encode(&self, _f: &Frame, size: Size) -> Result<EncodedImage> {
        Ok(EncodedImage {
            mime: "image/png",
            bytes: vec![1, 2, 3].into(),
            size,
        })
    }
}

#[derive(Default)]
/// What was done, and what Kairo asked to paste (this fake can't paste).
struct FakeInput(Mutex<Vec<Action>>, Mutex<Vec<String>>);
#[async_trait]
impl InputSink for FakeInput {
    async fn perform(&self, a: &Action) -> Result<()> {
        self.0.lock().unwrap().push(a.clone());
        Ok(())
    }
    async fn paste(&self, text: &str) -> Result<bool> {
        self.1.lock().unwrap().push(text.to_string());
        Ok(false)
    }
}

/// Elements, and what `locate` says (`None`: "can't tell").
struct FakeA11y(Vec<Element>, Option<std::result::Result<Rect, String>>);
#[async_trait]
impl A11yTree for FakeA11y {
    async fn snapshot(&self) -> Result<Vec<Element>> {
        Ok(self.0.clone())
    }
    async fn locate(&self, _id: &str) -> Result<Option<Rect>> {
        match &self.1 {
            None => Ok(None),
            Some(Ok(r)) => Ok(Some(*r)),
            Some(Err(e)) => Err(crate::Error::Other(e.clone())),
        }
    }
}

struct FnGate(fn(&Action) -> GateDecision);
impl SafetyGate for FnGate {
    fn check(
        &self,
        a: &Action,
        _t: Option<&Element>,
        _f: Option<&Element>,
        _app: Option<&str>,
        _typed: bool,
    ) -> GateDecision {
        (self.0)(a)
    }
}

struct FixedConfirm(bool, Mutex<Vec<String>>);
#[async_trait]
impl Confirmer for FixedConfirm {
    async fn confirm(&self, what: &str, _why: &str, _t: Duration) -> bool {
        self.1.lock().unwrap().push(what.to_string());
        self.0
    }
}

#[derive(Default)]
struct FakeLauncher(Mutex<Vec<String>>);
#[async_trait]
impl AppLauncher for FakeLauncher {
    async fn apps(&self) -> Result<Vec<String>> {
        Ok(vec!["Files".into(), "Text Editor".into()])
    }
    async fn open(&self, name: &str) -> Result<String> {
        if name.eq_ignore_ascii_case("notepad") || name == "Text Editor" {
            self.0.lock().unwrap().push("Text Editor".into());
            Ok("Text Editor".into())
        } else if name == "browser" {
            self.0.lock().unwrap().push("Chrome".into());
            Ok("Chrome".into())
        } else {
            Err(Error::Platform(format!("no app called {name}")))
        }
    }
}

/// Plays back scripted turns and records every observation it receives.
struct Script {
    turns: Mutex<Vec<TurnResponse>>,
    seen: Arc<Mutex<Vec<Observation>>>,
    pricing: Pricing,
    ctx: Mutex<Option<TaskContext>>,
}
struct ScriptSession {
    turns: Vec<TurnResponse>,
    seen: Arc<Mutex<Vec<Observation>>>,
}
#[async_trait]
impl ProviderSession for ScriptSession {
    async fn step(&mut self, obs: Observation) -> Result<TurnResponse> {
        self.seen.lock().unwrap().push(obs);
        if self.turns.is_empty() {
            return Err(Error::Provider("script ran out".into()));
        }
        Ok(self.turns.remove(0))
    }
}
#[async_trait]
impl ModelProvider for Script {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            provider: "fake".into(),
            model: "m".into(),
            mode: ProviderMode::Turn,
            pricing: self.pricing,
        }
    }
    fn image_size(&self, screen: Size) -> Size {
        Size::new(screen.width / 2, screen.height / 2) // model sees half size
    }
    async fn start(&self, _task: &str, ctx: &TaskContext) -> Result<Box<dyn ProviderSession>> {
        *self.ctx.lock().unwrap() = Some(ctx.clone());
        let turns = std::mem::take(&mut *self.turns.lock().unwrap());
        Ok(Box::new(ScriptSession {
            turns,
            seen: self.seen.clone(),
        }))
    }
    async fn ping(&self) -> Result<()> {
        Ok(())
    }
}

fn turn(steps: Vec<Step>, finished: bool) -> TurnResponse {
    TurnResponse {
        turn: ModelTurn {
            steps,
            message: finished.then(|| "all done".to_string()),
            finished,
            warning: None,
        },
        usage: Usage {
            input_tokens: 1000,
            cached_input_tokens: 0,
            output_tokens: 100,
        },
    }
}

fn click(x: i32, y: i32) -> Step {
    Step::Action(Action::Click {
        at: Some(Point::new(x, y)),
        button: MouseButton::Left,
        count: 1,
        modifiers: vec![],
    })
}

struct Rig {
    provider: Script,
    deps: AgentDeps,
    input: Arc<FakeInput>,
    confirm: Arc<FixedConfirm>,
    launcher: Arc<FakeLauncher>,
    seen: Arc<Mutex<Vec<Observation>>>,
    cfg: AgentConfig,
}

fn rig(
    turns: Vec<TurnResponse>,
    gate: fn(&Action) -> GateDecision,
    confirm_yes: bool,
    elements: Vec<Element>,
) -> Rig {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let input = Arc::new(FakeInput::default());
    let confirm = Arc::new(FixedConfirm(confirm_yes, Mutex::new(Vec::new())));
    let launcher = Arc::new(FakeLauncher::default());
    Rig {
        provider: Script {
            turns: Mutex::new(turns),
            seen: seen.clone(),
            pricing: Pricing::default(),
            ctx: Mutex::new(None),
        },
        deps: AgentDeps {
            screen: Arc::new(FakeScreen),
            encoder: Arc::new(FakeEncoder),
            input: input.clone(),
            a11y: Arc::new(FakeA11y(elements, None)),
            gate: Arc::new(FnGate(gate)),
            confirmer: confirm.clone(),
            launcher: launcher.clone(),
        },
        input,
        confirm,
        launcher,
        seen,
        cfg: AgentConfig {
            step_delay: Duration::ZERO,
            settle_max: Duration::from_millis(20),
            settle_poll: Duration::from_millis(1),
            app_window_max: Duration::from_millis(20),
            enter_change_max: Duration::from_millis(20),
            input_grace: Duration::ZERO,
            ..AgentConfig::default()
        },
    }
}

fn allow(_: &Action) -> GateDecision {
    GateDecision::Allow
}

async fn go(
    r: &Rig,
    human: Option<broadcast::Receiver<HumanInputEvent>>,
    cancel: watch::Receiver<bool>,
) -> (Result<AgentOutcome>, Vec<AgentEvent>) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let out = run(
        "do it",
        &r.provider,
        &r.deps,
        &r.cfg,
        Controls { cancel, human },
        &tx,
    )
    .await;
    drop(tx);
    let mut evs = Vec::new();
    while let Some(e) = rx.recv().await {
        evs.push(e);
    }
    (out, evs)
}

fn no_cancel() -> watch::Receiver<bool> {
    let (tx, rx) = watch::channel(false);
    std::mem::forget(tx); // keep the kill switch "alive" for the whole test
    rx
}

// ---------- tests ----------

#[tokio::test]
async fn scales_model_clicks_to_screen_and_finishes() {
    let r = rig(
        vec![turn(vec![click(50, 25)], false), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let (out, evs) = go(&r, None, no_cancel()).await;
    assert_eq!(
        out.unwrap(),
        AgentOutcome::Done {
            summary: Some("all done".into())
        }
    );
    // Model saw 200x100; the screen is 400x200 → doubled.
    assert_eq!(
        *r.input.0.lock().unwrap(),
        vec![Action::Click {
            at: Some(Point::new(100, 50)),
            button: MouseButton::Left,
            count: 1,
            modifiers: vec![]
        }]
    );
    let seen = r.seen.lock().unwrap();
    assert_eq!(
        seen[0].screenshot.as_ref().unwrap().size,
        Size::new(200, 100)
    );
    assert_eq!(seen[1].outcomes, vec![StepOutcome::Done]);
    assert!(evs.contains(&AgentEvent::State(State::Done)));
}

#[tokio::test]
async fn a_no_from_the_user_skips_the_action_and_tells_the_model() {
    fn confirm_clicks(a: &Action) -> GateDecision {
        match a {
            Action::Click { .. } => GateDecision::Confirm("looks like Send".into()),
            _ => GateDecision::Allow,
        }
    }
    let r = rig(
        vec![
            turn(vec![click(10, 10), click(20, 20)], false),
            turn(vec![], true),
        ],
        confirm_clicks,
        false,
        vec![],
    );
    let (out, evs) = go(&r, None, no_cancel()).await;
    assert!(matches!(out.unwrap(), AgentOutcome::Done { .. }));
    assert!(
        r.input.0.lock().unwrap().is_empty(),
        "nothing may run after a no"
    );
    assert_eq!(r.confirm.1.lock().unwrap().len(), 1);
    let seen = r.seen.lock().unwrap();
    assert_eq!(
        seen[1].outcomes,
        vec![
            StepOutcome::Denied("looks like Send".into()),
            StepOutcome::Skipped
        ]
    );
    assert!(seen[1].notes[0].contains("declined"));
    assert!(evs.contains(&AgentEvent::State(State::AwaitingConfirm)));
}

#[tokio::test]
async fn a_yes_runs_the_action() {
    fn confirm_all(_: &Action) -> GateDecision {
        GateDecision::Confirm("sure?".into())
    }
    let r = rig(
        vec![turn(vec![click(10, 10)], true), turn(vec![], true)],
        confirm_all,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(matches!(out.unwrap(), AgentOutcome::Done { .. }));
    assert_eq!(r.input.0.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_block_halts_the_rest_of_the_batch() {
    fn block_clicks(a: &Action) -> GateDecision {
        match a {
            Action::Click { .. } => GateDecision::Block("password manager".into()),
            _ => GateDecision::Allow,
        }
    }
    let typing = Step::Action(Action::Type { text: "hi".into() });
    let r = rig(
        vec![turn(vec![click(1, 1), typing], false), turn(vec![], true)],
        block_clicks,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert!(r.input.0.lock().unwrap().is_empty());
    let seen = r.seen.lock().unwrap();
    assert_eq!(
        seen[1].outcomes,
        vec![
            StepOutcome::Blocked("password manager".into()),
            StepOutcome::Skipped
        ]
    );
}

#[tokio::test]
async fn click_element_becomes_a_click_on_the_element_centre() {
    let save = Element {
        id: "e7".into(),
        role: "button".into(),
        name: "Save".into(),
        rect: Rect::new(300, 100, 40, 20),
        enabled: true,
        focused: false,
        sensitive: false,
    };
    let r = rig(
        vec![
            turn(
                vec![Step::Action(Action::ClickElement { id: "e7".into() })],
                true,
            ),
            turn(vec![], true),
        ],
        allow,
        true,
        vec![save],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert_eq!(
        *r.input.0.lock().unwrap(),
        vec![Action::Click {
            at: Some(Point::new(320, 110)),
            button: MouseButton::Left,
            count: 1,
            modifiers: vec![]
        }]
    );
    // And the model was shown the element in its own (half-size) coordinates.
    let seen = r.seen.lock().unwrap();
    assert_eq!(seen[0].elements[0].rect, Rect::new(150, 50, 20, 10));
}

fn chat_row() -> Element {
    Element {
        id: "e3".into(),
        role: "list item".into(),
        name: "Asha".into(),
        rect: Rect::new(100, 100, 200, 40),
        enabled: true,
        focused: false,
        sensitive: false,
    }
}

#[tokio::test]
async fn an_element_that_changed_since_the_screenshot_is_not_clicked() {
    let mut r = rig(
        vec![
            turn(
                vec![Step::Action(Action::ClickElement { id: "e3".into() })],
                false,
            ),
            turn(vec![], true),
        ],
        allow,
        true,
        vec![chat_row()],
    );
    r.deps.a11y = Arc::new(FakeA11y(
        vec![chat_row()],
        Some(Err(
            "it changed (it was \"Asha\", now it is \"Aravind\")".into()
        )),
    ));
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert!(r.input.0.lock().unwrap().is_empty(), "nothing was clicked");
    let seen = r.seen.lock().unwrap();
    assert!(matches!(seen[1].outcomes[0], StepOutcome::Failed(_)));
    assert!(
        seen[1]
            .notes
            .iter()
            .any(|n| n.contains("Element e3 was not clicked") && n.contains("Aravind")),
        "{:?}",
        seen[1].notes
    );
}

#[tokio::test]
async fn an_element_that_moved_is_clicked_where_it_is_now() {
    let mut r = rig(
        vec![
            turn(
                vec![Step::Action(Action::ClickElement { id: "e3".into() })],
                false,
            ),
            turn(vec![], true),
        ],
        allow,
        true,
        vec![chat_row()],
    );
    r.deps.a11y = Arc::new(FakeA11y(
        vec![chat_row()],
        Some(Ok(Rect::new(100, 300, 200, 40))),
    ));
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert_eq!(
        *r.input.0.lock().unwrap(),
        vec![Action::Click {
            at: Some(Point::new(200, 320)),
            button: MouseButton::Left,
            count: 1,
            modifiers: vec![]
        }]
    );
}

#[tokio::test]
async fn the_budget_stops_an_expensive_session() {
    let mut r = rig(
        vec![
            turn(vec![click(1, 1)], false),
            turn(vec![click(1, 1)], false),
        ],
        allow,
        true,
        vec![],
    );
    r.provider.pricing = Pricing {
        input_per_mtok: 1_000_000_000,
        cached_input_per_mtok: 0,
        output_per_mtok: 0,
    };
    r.cfg.budget_micro_usd = Some(500_000); // $0.50; each turn costs $1
    let (out, evs) = go(&r, None, no_cancel()).await;
    assert!(matches!(out, Err(Error::BudgetExceeded { .. })));
    assert!(r.input.0.lock().unwrap().is_empty());
    assert!(evs.contains(&AgentEvent::State(State::Failed)));
}

#[tokio::test]
async fn moving_the_mouse_interrupts_acting() {
    let r = rig(
        vec![turn(
            vec![Step::Action(Action::Wait { ms: 5_000 }), click(1, 1)],
            false,
        )],
        allow,
        true,
        vec![],
    );
    let (htx, hrx) = broadcast::channel(8);
    let sender = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let _ = htx.send(HumanInputEvent::Mouse);
        tokio::time::sleep(Duration::from_millis(200)).await; // keep the channel open
    });
    let started = Instant::now();
    let (out, evs) = go(&r, Some(hrx), no_cancel()).await;
    assert_eq!(out.unwrap(), AgentOutcome::Interrupted);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "must not wait out the 5 s step"
    );
    assert!(r.input.0.lock().unwrap().is_empty());
    assert!(evs.contains(&AgentEvent::State(State::Interrupted)));
    sender.abort();
}

#[tokio::test]
async fn the_kill_switch_stops_everything() {
    let r = rig(
        vec![turn(vec![Step::Action(Action::Wait { ms: 5_000 })], false)],
        allow,
        true,
        vec![],
    );
    let (ctx, crx) = watch::channel(false);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let _ = ctx.send(true);
        tokio::time::sleep(Duration::from_millis(200)).await;
    });
    let (out, evs) = go(&r, None, crx).await;
    assert_eq!(out.unwrap(), AgentOutcome::Stopped);
    assert!(evs.contains(&AgentEvent::State(State::Idle)));
}

#[tokio::test]
async fn an_empty_unfinished_turn_gets_a_nudge() {
    let r = rig(
        vec![turn(vec![], false), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert!(r.seen.lock().unwrap()[1].notes[0].contains("No actions"));
}

#[tokio::test]
async fn talking_without_doing_anything_ends_the_task() {
    // An answer (or a question for you) without "finished": done after two.
    let said = |m: &str| {
        let mut t = turn(vec![], false);
        t.turn.message = Some(m.into());
        t
    };
    let r = rig(
        (0..10).map(|_| said("Which chat do you mean?")).collect(),
        allow,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert_eq!(
        out.unwrap(),
        AgentOutcome::Done {
            summary: Some("Which chat do you mean?".into())
        }
    );
    assert_eq!(r.seen.lock().unwrap().len(), 2);

    // Nothing said and nothing done: stuck, stop after three.
    let r = rig(
        (0..10).map(|_| turn(vec![], false)).collect(),
        allow,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(
        matches!(&out, Err(Error::Other(m)) if m.contains("without doing anything")),
        "{out:?}"
    );
    assert_eq!(r.seen.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn gives_up_after_max_turns() {
    let mut r = rig(
        // Different clicks each time, so this isn't "stuck", just long.
        (0..5).map(|i| turn(vec![click(1 + i, 1)], false)).collect(),
        allow,
        true,
        vec![],
    );
    r.cfg.max_turns = 3;
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(matches!(out, Err(Error::Other(m)) if m.contains("3 turns")));
    assert_eq!(r.input.0.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn open_app_uses_the_launcher_on_the_working_display() {
    let open = Step::Action(Action::OpenApp {
        name: "notepad".into(),
    });
    let r = rig(
        vec![turn(vec![open], false), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert_eq!(
        *r.launcher.0.lock().unwrap(),
        vec!["Text Editor".to_string()]
    );
    // The pointer went to the middle of the (400x200) working display first.
    assert_eq!(
        r.input.0.lock().unwrap()[0],
        Action::Move {
            to: Point::new(200, 100)
        }
    );
    // The model was told what's installed, and what got opened.
    let ctx = r.provider.ctx.lock().unwrap().clone().unwrap();
    assert!(ctx.apps.contains(&"Text Editor".to_string()));
    assert!(r.seen.lock().unwrap()[1].notes[0].contains("Text Editor"));
}

#[tokio::test]
async fn a_website_is_typed_into_the_browsers_address_bar() {
    let open = Step::Action(Action::OpenApp {
        name: "youtube.com".into(),
    });
    let r = rig(
        vec![turn(vec![open], false), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert_eq!(*r.launcher.0.lock().unwrap(), vec!["Chrome".to_string()]);
    let done: Vec<Action> = r.input.0.lock().unwrap()[1..].to_vec();
    assert_eq!(
        done,
        vec![
            Action::Key {
                combo: crate::action::KeyCombo::parse("ctrl+l").unwrap()
            },
            Action::Type {
                text: "https://youtube.com".into()
            },
            Action::Key {
                combo: crate::action::KeyCombo::parse("enter").unwrap()
            },
        ]
    );
    assert!(r.seen.lock().unwrap()[1].notes[0].contains("https://youtube.com"));
}

#[tokio::test]
async fn an_unknown_app_is_reported_to_the_model_not_fatal() {
    let open = Step::Action(Action::OpenApp {
        name: "Photoshop".into(),
    });
    let r = rig(
        vec![turn(vec![open], false), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert!(
        matches!(&r.seen.lock().unwrap()[1].outcomes[0], StepOutcome::Failed(m) if m.contains("Photoshop"))
    );
}

/// A provider that thinks for a while before answering.
struct SlowScript(Script);
#[async_trait]
impl ModelProvider for SlowScript {
    fn info(&self) -> ProviderInfo {
        self.0.info()
    }
    fn image_size(&self, screen: Size) -> Size {
        self.0.image_size(screen)
    }
    async fn start(&self, task: &str, ctx: &TaskContext) -> Result<Box<dyn ProviderSession>> {
        let inner = self.0.start(task, ctx).await?;
        Ok(Box::new(SlowSession(inner)))
    }
    async fn ping(&self) -> Result<()> {
        Ok(())
    }
}
struct SlowSession(Box<dyn ProviderSession>);
#[async_trait]
impl ProviderSession for SlowSession {
    async fn step(&mut self, obs: Observation) -> Result<TurnResponse> {
        tokio::time::sleep(Duration::from_secs(5)).await;
        self.0.step(obs).await
    }
}

#[tokio::test]
async fn moving_the_mouse_while_the_model_thinks_stops_it() {
    let r = rig(vec![turn(vec![click(1, 1)], true)], allow, true, vec![]);
    let slow = SlowScript(r.provider);
    let (htx, hrx) = broadcast::channel(8);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let _ = htx.send(HumanInputEvent::Mouse);
        tokio::time::sleep(Duration::from_millis(300)).await;
    });
    let (tx, _rx) = mpsc::unbounded_channel();
    let started = Instant::now();
    let out = run(
        "do it",
        &slow,
        &r.deps,
        &r.cfg,
        Controls {
            cancel: no_cancel(),
            human: Some(hrx),
        },
        &tx,
    )
    .await;
    assert_eq!(out.unwrap(), AgentOutcome::Interrupted);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "must not wait for the model to finish thinking"
    );
    assert!(r.input.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn input_during_the_grace_period_is_ignored() {
    let mut r = rig(
        vec![turn(vec![click(1, 1)], true), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    r.cfg.input_grace = Duration::from_secs(5);
    let (htx, hrx) = broadcast::channel(8);
    let _ = htx.send(HumanInputEvent::Keyboard); // e.g. releasing Enter after typing the command
    let (out, _) = go(&r, Some(hrx), no_cancel()).await;
    assert!(matches!(out.unwrap(), AgentOutcome::Done { .. }));
    assert_eq!(r.input.0.lock().unwrap().len(), 1);
    drop(htx);
}

#[tokio::test]
async fn finishing_right_after_acting_is_checked_first() {
    // Ctrl+S + "finished" in one turn: the model must see the result before Kairo stops.
    let r = rig(
        vec![turn(vec![click(10, 10)], true), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(matches!(out, Ok(AgentOutcome::Done { .. })));
    let seen = r.seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "one extra look before finishing");
    assert!(seen[1]
        .notes
        .iter()
        .any(|n| n.contains("not seen the result")));
}

#[tokio::test]
async fn an_answer_with_drawings_finishes_without_another_turn() {
    // "What does this button do?": a circle, the answer, finished. Nothing on
    // the screen changed, so there is nothing to check: one model turn only.
    let circle = Step::Overlay(Overlay::Annotate {
        shape: Shape::Circle,
        rect: Rect::new(10, 10, 20, 20),
        element: None,
        label: Some("This one".into()),
        ttl_ms: 4_000,
    });
    let r = rig(vec![turn(vec![circle], true)], allow, true, vec![]);
    let (out, evs) = go(&r, None, no_cancel()).await;
    assert!(matches!(out, Ok(AgentOutcome::Done { .. })));
    assert_eq!(r.seen.lock().unwrap().len(), 1, "no second turn");
    assert!(r.input.0.lock().unwrap().is_empty());
    assert!(evs
        .iter()
        .any(|e| matches!(e, AgentEvent::Overlay(Overlay::Annotate { .. }))));
    assert!(evs.contains(&AgentEvent::State(State::Done)));
}

#[tokio::test]
async fn each_look_reports_the_empty_places_in_desktop_pixels() {
    let r = rig(vec![turn(vec![], true)], allow, true, vec![]);
    let (_, evs) = go(&r, None, no_cancel()).await;
    let free = evs
        .iter()
        .find_map(|e| match e {
            AgentEvent::FreeSpace(f) => Some(f.clone()),
            _ => None,
        })
        .expect("a FreeSpace event");
    // The fake screen is one plain colour: all of it is free.
    assert_eq!(free.len(), 1, "{free:?}");
}

#[test]
fn terminals_are_recognised_by_their_title() {
    assert!(looks_like_terminal("Terminal"));
    assert!(looks_like_terminal("priya@laptop: ~/storybizz/kairo"));
    assert!(looks_like_terminal("Windows PowerShell"));
    assert!(!looks_like_terminal("Inbox - Outlook"));
    assert!(!looks_like_terminal("Untitled Document 1 - Text Editor"));
}

#[tokio::test]
async fn long_text_is_pasted_short_text_is_typed() {
    let long = "Dear team, please find the weekly report attached. Thanks!".to_string();
    let typ = |t: &str| Step::Action(Action::Type { text: t.into() });
    let r = rig(
        vec![turn(vec![typ("hi"), typ(&long)], false), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(matches!(out, Ok(AgentOutcome::Done { .. })));
    // The fake input can't paste, so both are typed; the long one asked to paste first.
    assert_eq!(*r.input.1.lock().unwrap(), vec![long.clone()]);
    assert_eq!(r.input.0.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn repeating_the_same_click_gets_a_nudge_then_stops() {
    let mut r = rig(
        (0..10).map(|_| turn(vec![click(30, 40)], false)).collect(),
        allow,
        true,
        vec![],
    );
    r.cfg.max_turns = 20;
    let (out, evs) = go(&r, None, no_cancel()).await;
    assert!(
        matches!(&out, Err(Error::Other(m)) if m.contains("stuck")),
        "{out:?}"
    );
    // Stops before acting a 3rd time (it once pressed Alt+Tab 4 times in a row).
    assert_eq!(r.input.0.lock().unwrap().len(), 2);
    let seen = r.seen.lock().unwrap();
    assert!(seen[2]
        .notes
        .iter()
        .any(|n| n.contains("2 times in this task")));
    assert!(!seen[1].notes.iter().any(|n| n.contains("in this task")));
    assert!(evs
        .iter()
        .any(|e| matches!(e, AgentEvent::Message(m) if m.contains("stuck"))));
}

#[tokio::test]
async fn going_round_in_a_circle_is_stuck_too() {
    // Search, click a result, search again, click again… (it once did this
    // for two minutes in Teams).
    let search = || {
        turn(
            vec![
                click(914, 261),
                Step::Action(Action::Type {
                    text: "Sumit Kumar".into(),
                }),
            ],
            false,
        )
    };
    let pick = || turn(vec![click(648, 449)], false);
    let mut turns = Vec::new();
    for _ in 0..10 {
        turns.push(search());
        turns.push(pick());
    }
    let mut r = rig(turns, allow, true, vec![]);
    r.cfg.max_turns = 40;
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(
        matches!(&out, Err(Error::Other(m)) if m.contains("stuck")),
        "{out:?}"
    );
    // A, B, A, B, then the third A stops it: 4 batches acted.
    assert_eq!(r.seen.lock().unwrap().len(), 5);
}

#[tokio::test]
async fn scrolling_again_and_again_is_not_being_stuck() {
    let scroll = || {
        Step::Action(Action::Scroll {
            at: None,
            dx: 0,
            dy: 5,
            modifiers: vec![],
        })
    };
    let mut turns: Vec<_> = (0..5).map(|_| turn(vec![scroll()], false)).collect();
    turns.push(turn(vec![], true));
    let mut r = rig(turns, allow, true, vec![]);
    r.cfg.max_turns = 20;
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(matches!(out, Ok(AgentOutcome::Done { .. })), "{out:?}");
    assert_eq!(r.input.0.lock().unwrap().len(), 5);
}

/// Records, for every Enter, whether Kairo thought it had unsent typed text.
#[derive(Default)]
struct TypedLog(Mutex<Vec<bool>>);
impl SafetyGate for TypedLog {
    fn check(
        &self,
        a: &Action,
        _t: Option<&Element>,
        _f: Option<&Element>,
        _app: Option<&str>,
        typed: bool,
    ) -> GateDecision {
        if matches!(a, Action::Key { combo } if combo.to_string() == "enter") {
            self.0.lock().unwrap().push(typed);
        }
        GateDecision::Allow
    }
}

#[tokio::test]
async fn typing_into_a_search_box_is_not_an_unsent_message() {
    fn act(a: Action) -> Step {
        Step::Action(a)
    }
    fn key(k: &str) -> Step {
        act(Action::Key {
            combo: crate::action::KeyCombo::parse(k).unwrap(),
        })
    }
    fn typ(t: &str) -> Step {
        act(Action::Type { text: t.into() })
    }
    let search = Element {
        id: "e1".into(),
        role: "entry".into(),
        name: "Search (Ctrl+Alt+E)".into(),
        rect: Rect::new(100, 10, 200, 20),
        enabled: true,
        focused: false,
        sensitive: false,
    };
    let steps = vec![
        // Search for the person, pick them with the keyboard…
        click(100, 10),
        typ("sumit"),
        key("down"),
        key("enter"), // 1: picks a search result → no question
        // …then the chat's message box has focus by itself.
        typ("hi"),
        key("enter"), // 2: sends → must ask
        // Search again and pick the result with the mouse (chat_row).
        click(100, 10),
        typ("sumit"),
        click(100, 60),
        typ("hi"),
        key("enter"), // 3: sends → must ask
    ];
    let mut r = rig(
        vec![turn(steps, false), turn(vec![], true)],
        allow,
        true,
        vec![search, chat_row()],
    );
    let log = Arc::new(TypedLog::default());
    r.deps.gate = log.clone();
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert_eq!(*log.0.lock().unwrap(), vec![false, true, true]);
}

/// Records, for every click, whether Kairo thought it might send typed text.
#[derive(Default)]
struct ClickLog(Mutex<Vec<bool>>);
impl SafetyGate for ClickLog {
    fn check(
        &self,
        a: &Action,
        _t: Option<&Element>,
        _f: Option<&Element>,
        _app: Option<&str>,
        typed: bool,
    ) -> GateDecision {
        if matches!(a, Action::Click { .. }) {
            self.0.lock().unwrap().push(typed);
        }
        GateDecision::Allow
    }
}

#[tokio::test]
async fn without_button_names_only_clicks_after_a_real_message_may_send() {
    fn typ(t: &str) -> Step {
        Step::Action(Action::Type { text: t.into() })
    }
    let steps = vec![
        click(100, 10),
        typ("sumit"),
        click(100, 60), // 1: picks a search result → not a send
        typ("Hi Sumit, the report is ready for review."),
        click(900, 700), // 2: may be the send icon → ask
        typ("ok"),
        click(900, 700), // 3: too short to tell → don't ask
    ];
    let mut r = rig(
        vec![turn(steps, false), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let log = Arc::new(ClickLog::default());
    r.deps.gate = log.clone();
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok(), "{out:?}");
    assert_eq!(*log.0.lock().unwrap(), vec![false, false, true, false]);
}

#[tokio::test]
async fn picking_a_suggestion_with_the_arrow_keys_is_not_sending() {
    fn act(a: Action) -> Step {
        Step::Action(a)
    }
    fn key(k: &str) -> Step {
        act(Action::Key {
            combo: crate::action::KeyCombo::parse(k).unwrap(),
        })
    }
    fn typ(t: &str) -> Step {
        act(Action::Type { text: t.into() })
    }
    // No button names known (an empty accessibility tree), as in Outlook.
    let steps = vec![
        click(100, 10),
        typ("sumit"),
        key("down"),
        key("enter"), // 1: picks a person → no question
        typ("hi"),
        key("enter"), // 2: sends → must ask
    ];
    let mut r = rig(
        vec![turn(steps, false), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let log = Arc::new(TypedLog::default());
    r.deps.gate = log.clone();
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert_eq!(*log.0.lock().unwrap(), vec![false, true]);
}

#[test]
fn the_same_click_and_text_with_a_new_ending_is_the_same_attempt() {
    let typ = |t: &str| Step::Action(Action::Type { text: t.into() });
    let key = |k: &str| {
        Step::Action(Action::Key {
            combo: crate::action::KeyCombo::parse(k).unwrap(),
        })
    };
    let a = vec![click(10, 10), typ("sumit"), key("ctrl+enter")];
    let b = vec![click(10, 10), typ("sumit"), key("escape")];
    let c = vec![click(10, 10), typ("sumit kumar"), key("escape")];
    let d = vec![click(10, 10), click(20, 20)];
    let e = vec![click(10, 10), click(20, 20), key("escape")];
    assert!(same_attempt(&a, &b));
    assert!(!same_attempt(&a, &c));
    // Without typing, the start alone isn't enough (two clicks, then something new).
    assert!(!same_attempt(&d, &e));
}

#[test]
fn the_same_keys_in_another_mix_are_the_same_attempt() {
    let key = |k: &str| {
        Step::Action(Action::Key {
            combo: crate::action::KeyCombo::parse(k).unwrap(),
        })
    };
    let wait = |ms| Step::Action(Action::Wait { ms });
    // From a real log: the model cycled window keys for 1.5 minutes.
    let snap = vec![
        key("super+up"),
        wait(1_000),
        key("super+right"),
        wait(1_000),
        key("super+down"),
        wait(1_000),
        key("super+left"),
    ];
    let mut again = vec![key("escape"), wait(500)];
    again.extend(snap.clone());
    let mut more = vec![key("escape"), key("ctrl+shift+n"), key("ctrl+shift+n")];
    more.extend(snap.clone());
    assert!(same_attempt(&snap, &again));
    assert!(same_attempt(&again, &more));
    // Different keys are a new try.
    let other = vec![key("super+shift+left"), key("super+up"), key("enter")];
    assert!(!same_attempt(&snap, &other));
}

#[test]
fn waits_after_plain_keys_are_short() {
    let key = |k: &str| {
        Step::Action(Action::Key {
            combo: crate::action::KeyCombo::parse(k).unwrap(),
        })
    };
    let wait = |ms| Step::Action(Action::Wait { ms });
    let b = vec![
        key("super+left"),
        wait(1_000),
        key("ctrl+shift+n"),
        wait(2_000),
        key("tab"),
        wait(1_000),
        key("enter"),
        wait(2_000),
        click(1, 1),
    ];
    assert_eq!(wait_ms(&b, 1, 1_000), 300); // after super+left
    assert_eq!(wait_ms(&b, 3, 2_000), 1_000); // a Ctrl shortcut may open a window
    assert_eq!(wait_ms(&b, 5, 1_000), 300); // after tab
    assert_eq!(wait_ms(&b, 7, 2_000), 1_000); // after enter
}

#[tokio::test]
async fn enter_in_the_address_bar_is_not_sending_but_a_long_message_still_is() {
    fn key(k: &str) -> Step {
        Step::Action(Action::Key {
            combo: crate::action::KeyCombo::parse(k).unwrap(),
        })
    }
    fn typ(t: &str) -> Step {
        Step::Action(Action::Type { text: t.into() })
    }
    let steps = vec![
        key("ctrl+l"),
        typ("youtube.com"),
        key("enter"), // 1: opens a page → no question
        click(100, 10),
        typ("see you at the meeting tomorrow morning"),
        key("down"),
        key("enter"), // 2: a long message, even after Down → must ask
    ];
    let mut r = rig(
        vec![turn(steps, false), turn(vec![], true)],
        allow,
        true,
        vec![],
    );
    let log = Arc::new(TypedLog::default());
    r.deps.gate = log.clone();
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert_eq!(*log.0.lock().unwrap(), vec![false, true]);
}

#[test]
fn waits_are_trimmed_because_kairo_waits_for_the_screen_anyway() {
    let wait = |ms| Step::Action(Action::Wait { ms });
    let batch = vec![click(1, 1), wait(2_000), click(2, 2), wait(5_000)];
    assert_eq!(wait_ms(&batch, 1, 2_000), 1_000);
    assert_eq!(wait_ms(&batch, 3, 5_000), 0);
    assert_eq!(wait_ms(&batch, 1, 300), 300);
    let only = vec![wait(5_000)];
    assert_eq!(wait_ms(&only, 0, 5_000), 3_000);
}

#[test]
fn search_boxes_are_known_by_their_label_not_their_place() {
    let mut e = chat_row();
    assert!(!is_search_field(&e));
    e.name = "Search people and messages".into();
    assert!(is_search_field(&e));
    e.name = "Type a message".into();
    e.role = "search box".into();
    assert!(is_search_field(&e));
}

fn el(id: &str, r: Rect) -> Element {
    Element {
        id: id.into(),
        role: "button".into(),
        name: id.into(),
        rect: r,
        enabled: true,
        focused: false,
        sensitive: false,
    }
}

/// A 1920x1080 screen sent to the model at 960x540 (half size).
fn half() -> Scaler {
    Scaler::new(Point::new(0, 0), Size::new(1920, 1080), Size::new(960, 540))
}

#[test]
fn an_annotation_named_by_element_fits_it_exactly() {
    let send = el("e3", Rect::new(1700, 990, 120, 40));
    let r = annotation_rect(
        Shape::Circle,
        Rect::new(0, 0, 5, 5),
        Some("e3"),
        &half(),
        &[send],
    );
    assert_eq!(r, Rect::new(1700, 990, 120, 40));
}

#[test]
fn a_box_that_means_a_button_snaps_to_it() {
    // The model's box, a little off: (848,493)-(908,513) on its picture.
    let send = el("e3", Rect::new(1700, 990, 120, 40));
    let r = annotation_rect(
        Shape::Circle,
        Rect::new(848, 493, 62, 22),
        None,
        &half(),
        &[send],
    );
    assert_eq!(r, Rect::new(1700, 990, 120, 40));
    // Far from any element: stays the model's box.
    let r = annotation_rect(Shape::Circle, Rect::new(10, 10, 20, 20), None, &half(), &[]);
    assert_eq!(r, Rect::new(20, 20, 40, 40));
}

#[test]
fn annotations_never_leave_the_screen() {
    // x2/y2 given as width/height: far too big, pushed past the corner.
    let r = annotation_rect(
        Shape::Rect,
        Rect::new(900, 500, 950, 530),
        None,
        &half(),
        &[],
    );
    assert!(r.x >= 0 && r.y >= 0);
    assert!(
        r.x + r.width as i32 <= 1920 && r.y + r.height as i32 <= 1080,
        "{r:?}"
    );
}

/// Blocks typing when the focused field is a password, like the real rules.
struct PasswordGate;
impl SafetyGate for PasswordGate {
    fn check(
        &self,
        a: &Action,
        _t: Option<&Element>,
        f: Option<&Element>,
        _app: Option<&str>,
        _typed: bool,
    ) -> GateDecision {
        if matches!(a, Action::Type { .. }) && f.is_some_and(|f| f.sensitive) {
            return GateDecision::Block("password".into());
        }
        GateDecision::Allow
    }
}

fn login_form() -> Vec<Element> {
    let field = |id: &str, name: &str, y: i32, sensitive: bool| Element {
        id: id.into(),
        role: if sensitive {
            "password field".into()
        } else {
            "text field".into()
        },
        name: name.into(),
        rect: Rect::new(100, y, 200, 20),
        enabled: true,
        focused: !sensitive,
        sensitive,
    };
    let mut label = field("e3", "Password", 80, false);
    label.role = "text".into();
    label.focused = false;
    vec![
        field("e1", "Email", 20, false),
        field("e2", "Password", 100, true),
        label,
    ]
}

/// What was typed after these steps on a login form (email field focused).
async fn typed_on_login_form(first: Step) -> usize {
    let secret = Step::Action(Action::Type {
        text: "hunter2".into(),
    });
    let mut r = rig(
        vec![turn(vec![first, secret], false), turn(vec![], true)],
        allow,
        true,
        login_form(),
    );
    r.deps.gate = Arc::new(PasswordGate);
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok(), "{out:?}");
    let done = r.input.0.lock().unwrap();
    done.iter()
        .filter(|a| matches!(a, Action::Type { .. }))
        .count()
}

#[tokio::test]
async fn focus_is_followed_within_a_batch_so_passwords_stay_blocked() {
    let tab = Step::Action(Action::Key {
        combo: crate::action::KeyCombo::parse("tab").unwrap(),
    });
    // Points are in the model's half-size picture.
    assert_eq!(typed_on_login_form(click(100, 55)).await, 0, "the field");
    assert_eq!(typed_on_login_form(click(100, 45)).await, 0, "its label");
    assert_eq!(typed_on_login_form(tab).await, 0, "Tab from the email");
    assert_eq!(typed_on_login_form(click(100, 15)).await, 1, "the email");
}

/// Records whether each typed text might send something.
#[derive(Default)]
struct TypeLog(Mutex<Vec<bool>>);
impl SafetyGate for TypeLog {
    fn check(
        &self,
        a: &Action,
        _t: Option<&Element>,
        _f: Option<&Element>,
        _app: Option<&str>,
        typed: bool,
    ) -> GateDecision {
        if matches!(a, Action::Type { .. }) {
            self.0.lock().unwrap().push(typed);
        }
        GateDecision::Allow
    }
}

#[tokio::test]
async fn a_typed_line_break_counts_as_pressing_enter() {
    let typ = |t: &str| Step::Action(Action::Type { text: t.into() });
    let mut r = rig(
        vec![
            turn(vec![typ("hi"), typ("hi\n")], false),
            turn(vec![], true),
        ],
        allow,
        true,
        vec![],
    );
    let log = Arc::new(TypeLog::default());
    r.deps.gate = log.clone();
    let (out, _) = go(&r, None, no_cancel()).await;
    assert!(out.is_ok());
    assert_eq!(*log.0.lock().unwrap(), vec![false, true]);
}

#[test]
fn enter_at_the_end_of_a_batch_waits_for_the_page() {
    let key = |k: &str| {
        Step::Action(Action::Key {
            combo: crate::action::KeyCombo::parse(k).unwrap(),
        })
    };
    let wait = Step::Action(Action::Wait { ms: 500 });
    let typed = Step::Action(Action::Type { text: "x".into() });
    assert!(ends_with_enter(&[typed.clone(), key("enter")]));
    assert!(ends_with_enter(&[key("enter"), wait.clone()]));
    assert!(!ends_with_enter(&[key("enter"), typed]));
    assert!(!ends_with_enter(&[key("ctrl+l"), wait]));
    assert!(!ends_with_enter(&[]));
}
