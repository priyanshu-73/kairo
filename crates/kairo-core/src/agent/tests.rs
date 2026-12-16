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
struct FakeInput(Mutex<Vec<Action>>);
#[async_trait]
impl InputSink for FakeInput {
    async fn perform(&self, a: &Action) -> Result<()> {
        self.0.lock().unwrap().push(a.clone());
        Ok(())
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
async fn gives_up_after_max_turns() {
    let mut r = rig(
        (0..5).map(|_| turn(vec![click(1, 1)], false)).collect(),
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
    // Stops before acting a 6th time.
    assert_eq!(r.input.0.lock().unwrap().len(), 5);
    let seen = r.seen.lock().unwrap();
    assert!(seen[3].notes.iter().any(|n| n.contains("3 times in a row")));
    assert!(!seen[2].notes.iter().any(|n| n.contains("in a row")));
    assert!(evs
        .iter()
        .any(|e| matches!(e, AgentEvent::Message(m) if m.contains("stuck"))));
}
