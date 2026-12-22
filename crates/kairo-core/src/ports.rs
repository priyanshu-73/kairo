//! **Ports**: the plugs that the rest of Kairo plugs into.
//!
//! `kairo-core` says *what* it needs ("give me a screenshot", "click here",
//! "ask the AI", "is this safe?"). Other crates say *how*:
//!
//! | Port | Kid version | Implemented in |
//! |---|---|---|
//! | [`ScreenSource`] | the eyes | `kairo-capture` |
//! | [`FrameEncoder`] | shrinks the photo before posting it | `kairo-capture` |
//! | [`InputSink`] | the hands | `kairo-input` |
//! | [`HumanInputWatcher`] | "is the human touching the mouse?" | `kairo-input` |
//! | [`A11yTree`] | reading the labels on buttons | `kairo-a11y` |
//! | [`ModelProvider`] / [`ProviderSession`] | the AI brain on the phone | `kairo-providers` |
//! | [`SafetyGate`] | the grown-up who says "wait!" | `kairo-safety` |
//! | [`Confirmer`] | asking you "are you sure?" | the desktop app |
//! | [`AppLauncher`] | "open the Text Editor for me" | `kairo-apps` |
//!
//! Because the core only talks to these traits, the whole agent loop is
//! tested with fakes and never needs to know about Windows, Wayland or any
//! particular AI company.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::action::{Action, ModelTurn};
use crate::budget::{Pricing, Usage};
use crate::frame::{Display, DisplayId, Frame};
use crate::geometry::{Point, Rect, Size};
use crate::{Error, Result};

/// The eyes: lists monitors and grabs screenshots.
#[async_trait]
pub trait ScreenSource: Send + Sync {
    /// All monitors, in virtual-desktop coordinates.
    async fn displays(&self) -> Result<Vec<Display>>;
    /// Grab the current picture of one display.
    async fn capture(&self, display: DisplayId) -> Result<Frame>;
}

/// Shrinks and compresses a frame for the model. CPU-heavy: the agent calls
/// it on a blocking thread.
pub trait FrameEncoder: Send + Sync {
    /// Resize `frame` to exactly `size` and compress it.
    fn encode(&self, frame: &Frame, size: Size) -> Result<EncodedImage>;
}

/// The hands: performs mouse and keyboard [`Action`]s.
///
/// Implementations must **not** check safety. The agent has already asked
/// the [`SafetyGate`] before calling this. Points are physical pixels.
#[async_trait]
pub trait InputSink: Send + Sync {
    /// Do one action. `ClickElement` is resolved to a click by the agent
    /// before it gets here, so sinks may return `Unsupported` for it.
    async fn perform(&self, action: &Action) -> Result<()>;

    /// Put `text` in all at once through the clipboard (Ctrl+V), then put
    /// back what was on the clipboard before. Much faster than typing long
    /// text, and it arrives whole (no autocomplete or focus delays eating
    /// letters). `Ok(false)`: this sink can't, so type it instead.
    async fn paste(&self, _text: &str) -> Result<bool> {
        Ok(false)
    }

    /// Can [`Self::paste`] work here? A typed line break is an Enter press
    /// (it may send a message); a pasted one isn't.
    fn can_paste(&self) -> bool {
        false
    }

    /// Where the mouse pointer is now, in physical pixels of the virtual
    /// desktop. `None` where it can't be read (Wayland doesn't tell apps).
    async fn pointer(&self) -> Option<Point> {
        None
    }
}

/// The human touched the mouse or keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HumanInputEvent {
    /// Physical mouse moved or clicked.
    Mouse,
    /// Physical key pressed.
    Keyboard,
    /// The kill-switch hotkey.
    KillSwitch,
}

/// Watches for *real* (not Kairo-generated) input so Kairo can step aside instantly.
pub trait HumanInputWatcher: Send + Sync {
    /// Get a stream of human input events.
    fn subscribe(&self) -> broadcast::Receiver<HumanInputEvent>;
}

/// One button, text box or link found in the accessibility tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    /// Short id the model can use in `click_element` (stable for one snapshot only).
    pub id: String,
    /// What it is: "button", "text", "link", "checkbox"…
    pub role: String,
    /// Its label ("Save", "Search").
    pub name: String,
    /// Where it is (physical pixels, or model pixels once converted for a provider).
    pub rect: Rect,
    /// Can it be used right now?
    pub enabled: bool,
    /// Does it have keyboard focus?
    pub focused: bool,
    /// Is this a password field? The safety engine uses this.
    #[serde(default)]
    pub sensitive: bool,
}

/// The element whose rectangle contains `p`. The smallest one wins, because
/// a button sits inside a toolbar, which sits inside a window.
pub fn element_at(elements: &[Element], p: Point) -> Option<&Element> {
    elements
        .iter()
        .filter(|e| e.rect.contains(p))
        .min_by_key(|e| e.rect.width as u64 * e.rect.height as u64)
}

/// Reads the accessibility tree: the labels apps publish for screen readers.
#[async_trait]
pub trait A11yTree: Send + Sync {
    /// Interactive elements currently visible on screen, top-most window first.
    async fn snapshot(&self) -> Result<Vec<Element>>;
    /// Name of the focused application, if known.
    async fn focused_app(&self) -> Result<Option<String>> {
        Ok(None)
    }
    /// Where element `id` from the latest snapshot is *now* (physical
    /// pixels). Checked right before clicking it:
    /// - `Ok(Some(rect))`: still the same element; click here;
    /// - `Ok(None)`: this backend can't tell; use the snapshot's rect;
    /// - `Err`: it changed or closed since the screenshot; don't click.
    async fn locate(&self, _id: &str) -> Result<Option<Rect>> {
        Ok(None)
    }
    /// Does a password field have the keyboard right now? `None`: can't tell.
    async fn password_focused(&self) -> Option<bool> {
        None
    }
    /// Press element `id` through the accessibility API itself (its
    /// "click"/"press" action, or focus for a text field), without moving
    /// the pointer. Used for elements whose position on screen is unknown
    /// (native Wayland apps report positions inside their own window only).
    /// `Ok(false)`: this backend can't.
    async fn activate(&self, _id: &str) -> Result<bool> {
        Ok(false)
    }
}

impl Element {
    /// Is its position on screen known? (Not for native Wayland apps: their
    /// elements come with an empty rect and are pressed by id.)
    pub fn placed(&self) -> bool {
        self.rect.width > 0 && self.rect.height > 0
    }
}

/// What the safety engine decided about one action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateDecision {
    /// Go ahead.
    Allow,
    /// Ask the user first; the text says why.
    Confirm(String),
    /// Never; the text says why.
    Block(String),
}

/// Checks every action before it runs. Implemented by `kairo-safety`.
pub trait SafetyGate: Send + Sync {
    /// Decide about `action`. `target` is the element under the pointer,
    /// `focused` the element with keyboard focus, `app` the app (or window
    /// title) in front, and `typed` says Kairo typed text that hasn't been
    /// sent yet (no click or Enter since).
    fn check(
        &self,
        action: &Action,
        target: Option<&Element>,
        focused: Option<&Element>,
        app: Option<&str>,
        typed: bool,
    ) -> GateDecision;
}

/// Asks the human "are you sure?" (overlay countdown + Yes/No).
#[async_trait]
pub trait Confirmer: Send + Sync {
    /// `what` is a short description of the action, `why` the reason.
    /// Returns `true` only on an explicit yes before `timeout`.
    async fn confirm(&self, what: &str, why: &str, timeout: Duration) -> bool;
}

/// Opens installed apps by name. Implemented by `kairo-apps`.
#[async_trait]
pub trait AppLauncher: Send + Sync {
    /// Names of installed apps (for the model's context), sorted.
    async fn apps(&self) -> Result<Vec<String>>;
    /// Open the best match for `name`. Returns the name of the app that was opened.
    async fn open(&self, name: &str) -> Result<String>;
    /// The name of the user's default web browser, if known.
    async fn default_browser(&self) -> Option<String> {
        None
    }
}

/// Facts about the computer, given to the model at the start of a task.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskContext {
    /// "Ubuntu (GNOME, X11)", "Windows 11"…
    pub system: String,
    /// Installed app names the model can pass to `open_app`.
    pub apps: Vec<String>,
    /// The user's default web browser ("Google Chrome"), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_browser: Option<String>,
}

/// How a provider talks to Kairo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderMode {
    /// Request → response, with a screenshot per turn (Anthropic, OpenAI computer use, local VLMs).
    Turn,
    /// One long live connection with audio and frames streaming in (OpenAI Realtime, M4).
    Streaming,
}

/// Facts about a provider and model that the agent loop needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInfo {
    /// e.g. "anthropic", "openai", "openai-compatible", "kairo-cloud".
    pub provider: String,
    /// Model id as the provider names it.
    pub model: String,
    /// Turn-based or streaming.
    pub mode: ProviderMode,
    /// Prices, for the budget. Zero when unknown (e.g. local models).
    pub pricing: Pricing,
}

/// An image ready to send (already shrunk and compressed).
#[derive(Clone)]
pub struct EncodedImage {
    /// "image/png", "image/jpeg" or "image/webp".
    pub mime: &'static str,
    /// The compressed bytes.
    pub bytes: Arc<[u8]>,
    /// Pixel size of the image (= model space).
    pub size: Size,
}

impl std::fmt::Debug for EncodedImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncodedImage")
            .field("mime", &self.mime)
            .field("size", &self.size)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// What happened to one step of the previous turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcome {
    /// It ran.
    Done,
    /// It ran and failed.
    Failed(String),
    /// The user said no.
    Denied(String),
    /// The safety policy refused it.
    Blocked(String),
    /// Not run, because an earlier step in the batch didn't complete.
    Skipped,
}

/// Everything the agent tells the provider at the start of a turn.
#[derive(Debug, Clone, Default)]
pub struct Observation {
    /// Fresh screenshot, already in model space.
    pub screenshot: Option<EncodedImage>,
    /// Visible UI elements, with rects in model space.
    pub elements: Vec<Element>,
    /// One outcome per step of the previous turn (empty on the first turn).
    pub outcomes: Vec<StepOutcome>,
    /// Plain-language notes, e.g. "The user took over the mouse."
    pub notes: Vec<String>,
    /// Where the mouse pointer is, in model space, when it is on the
    /// screenshot (the screenshot itself doesn't show it). Providers say it
    /// in their own coordinates.
    pub pointer: Option<Point>,
}

/// What a provider returns for one turn.
#[derive(Debug, Clone)]
pub struct TurnResponse {
    /// Steps, with points in **model space**. The agent loop scales them.
    pub turn: ModelTurn,
    /// Tokens used, for the budget.
    pub usage: Usage,
}

/// One task's conversation with a provider. It keeps the provider's own
/// transcript (tool ids, previous response ids…) so the core never has to.
#[async_trait]
pub trait ProviderSession: Send {
    /// Send an observation, get the next batch of steps.
    async fn step(&mut self, obs: Observation) -> Result<TurnResponse>;
}

/// The AI brain. One implementation per provider.
#[async_trait]
pub trait ModelProvider: Send + Sync {
    /// Static facts about this provider and model.
    fn info(&self) -> ProviderInfo;

    /// The screenshot size this model should get for a display of `screen` pixels.
    fn image_size(&self, screen: Size) -> Size;

    /// Start working on `task` on the computer described by `ctx`. Turn-mode providers only.
    async fn start(&self, task: &str, ctx: &TaskContext) -> Result<Box<dyn ProviderSession>>;

    /// Cheap call that checks the key and model work ("Test connection" button).
    async fn ping(&self) -> Result<()>;
}

/// Convenience for adapters: an error for features a provider lacks.
pub fn unsupported<T>(what: &str) -> Result<T> {
    Err(Error::Unsupported(what.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(id: &str, rect: Rect) -> Element {
        Element {
            id: id.into(),
            role: "button".into(),
            name: id.into(),
            rect,
            enabled: true,
            focused: false,
            sensitive: false,
        }
    }

    #[test]
    fn smallest_element_under_point_wins() {
        let els = vec![
            el("window", Rect::new(0, 0, 1000, 1000)),
            el("save", Rect::new(10, 10, 50, 20)),
        ];
        assert_eq!(element_at(&els, Point::new(20, 15)).unwrap().id, "save");
        assert_eq!(element_at(&els, Point::new(500, 500)).unwrap().id, "window");
        assert!(element_at(&els, Point::new(2000, 0)).is_none());
    }
}
