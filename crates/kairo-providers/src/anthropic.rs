//! Anthropic Claude with the **computer toolset** (`computer_toolset_20260801`).
//!
//! Wire contract (Claude API, verified 2026-12):
//! - one `tools` entry `{"type": "computer_toolset_20260801"}`: no `name`, no
//!   display size, no beta header. `configs` turns members off;
//! - Claude calls members as `tool_use` blocks whose `name` is the member
//!   (`left_click`, `type`, …) with `"toolset_name": "computer"`, often several
//!   per turn (a batch);
//! - every `tool_result` for a member must echo `"toolset_name": "computer"`;
//!   a batch stops at its first failure, and later calls are answered with the
//!   exact halt text;
//! - coordinates are pixels of the screenshot we sent, which must already fit
//!   the image limits (see [`crate::image::anthropic_size`]);
//! - the assistant's content is appended back **unchanged** every turn
//!   (preserved thinking, prompt caching).

use std::ops::Range;

use async_trait::async_trait;
use kairo_core::action::{Action, KeyCombo, Modifier, MouseButton, Overlay, Shape, Step};
use kairo_core::budget::Usage;
use kairo_core::geometry::{Point, Rect, Size};
use kairo_core::ports::TaskContext;
use kairo_core::ports::{
    EncodedImage, ModelProvider, Observation, ProviderInfo, ProviderSession, StepOutcome,
    TurnResponse,
};
use kairo_core::{Error, Result};
use kairo_keys::ApiKey;
use serde_json::{json, Value};

use crate::http::Http;
use crate::profile::ProviderProfile;
use crate::{image, pricing, prompt};

/// The toolset version this adapter speaks.
pub const TOOLSET: &str = "computer_toolset_20260801";
/// Answer for batch members after a failure (exact text from the docs).
pub const HALT: &str = "Not executed: an earlier computer action in this turn failed.";

/// Models that accept the server-side refusal fallback (`fallbacks: "default"`).
const FALLBACK_MODELS: &[&str] = &[
    "claude-fable-5-2",
    "claude-fable-5-1",
    "claude-opus-5-5",
    "claude-opus-5",
    "claude-sonnet-5-5",
];
/// Models that return short progress notes with `thinking.display: "updates"`.
const UPDATES_MODELS: &[&str] = &[
    "claude-fable-5-2",
    "claude-fable-5-1",
    "claude-fable-5",
    "claude-opus-5-5",
    "claude-sonnet-5-5",
];

/// Claude as a Kairo provider.
pub struct Anthropic {
    http: Http,
    profile: ProviderProfile,
}

impl Anthropic {
    /// Create from a profile and key.
    pub fn new(profile: ProviderProfile, key: Option<ApiKey>) -> Result<Self> {
        Ok(Self {
            http: Http::new(&profile, key)?,
            profile,
        })
    }
}

#[async_trait]
impl ModelProvider for Anthropic {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            provider: "anthropic".into(),
            model: self.profile.model.clone(),
            mode: self.profile.mode,
            pricing: self
                .profile
                .pricing
                .or_else(|| pricing::lookup(&self.profile.model))
                .unwrap_or_default(),
        }
    }

    fn image_size(&self, screen: Size) -> Size {
        image::anthropic_size(screen, self.profile.max_image)
    }

    async fn start(&self, task: &str, ctx: &TaskContext) -> Result<Box<dyn ProviderSession>> {
        Ok(Box::new(AnthropicSession {
            http: self.http.clone(),
            model: self.profile.model.clone(),
            system: prompt::system_prompt() + &prompt::context_text(ctx),
            task: task.to_string(),
            messages: Vec::new(),
            pending: Vec::new(),
        }))
    }

    async fn ping(&self) -> Result<()> {
        crate::check_model(&self.http, &self.profile.model).await
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Member,
    Custom,
}

/// A `tool_use` we must answer next turn.
#[derive(Debug, Clone)]
struct Pending {
    id: String,
    kind: Kind,
    /// Which of the turn's steps this call produced (empty for `screenshot`).
    steps: Range<usize>,
    /// `screenshot` calls are answered with the image.
    wants_image: bool,
    /// Set when the call couldn't be mapped (answered with an error).
    error: Option<String>,
}

struct AnthropicSession {
    http: Http,
    model: String,
    system: String,
    task: String,
    messages: Vec<Value>,
    pending: Vec<Pending>,
}

#[async_trait]
impl ProviderSession for AnthropicSession {
    async fn step(&mut self, obs: Observation) -> Result<TurnResponse> {
        let user = self.user_message(&obs);
        self.messages.push(user);
        let (body, headers) = self.request();
        let resp = match self.http.post("/messages", &body, &headers).await {
            Ok(r) => r,
            Err(e) => {
                self.messages.pop(); // keep the transcript valid for a retry
                return Err(e);
            }
        };
        self.parse(resp)
    }
}

impl AnthropicSession {
    fn request(&self) -> (Value, Vec<(&'static str, String)>) {
        let fallback = FALLBACK_MODELS.contains(&self.model.as_str());
        let updates = UPDATES_MODELS.contains(&self.model.as_str());
        let mut body = json!({
            "model": self.model,
            "max_tokens": 16000,
            "system": [{ "type": "text", "text": self.system }],
            "tools": tools(),
            "messages": self.messages,
            // Auto-cache the growing prefix (tools → system → messages).
            "cache_control": { "type": "ephemeral" },
            // Speed matters for live computer use; medium is the default on Opus 5.5 — set it explicitly.
            "output_config": { "effort": "medium" },
        });
        let mut betas = Vec::new();
        if updates {
            body["thinking"] = json!({ "type": "adaptive", "display": "updates" });
            betas.push("thinking-display-updates-2026-08-18");
        }
        if fallback {
            body["fallbacks"] = json!("default");
            betas.push("server-side-fallback-2026-07-01");
        }
        let headers = if betas.is_empty() {
            vec![]
        } else {
            vec![("anthropic-beta", betas.join(","))]
        };
        (body, headers)
    }

    fn user_message(&mut self, obs: &Observation) -> Value {
        let mut content = Vec::new();
        let mut image_used = false;
        if self.messages.is_empty() {
            content.push(text(&format!("Task: {}", self.task)));
        } else {
            let image_at = self
                .pending
                .iter()
                .position(|p| p.wants_image)
                .or_else(|| self.pending.len().checked_sub(1));
            for (k, p) in self.pending.iter().enumerate() {
                let (msg, is_error) = match &p.error {
                    Some(e) => (e.clone(), true),
                    None => outcome_text(&obs.outcomes, p.steps.clone(), p.wants_image),
                };
                let mut c = vec![text(&msg)];
                if Some(k) == image_at {
                    if let Some(img) = &obs.screenshot {
                        c.push(image_block(img));
                        image_used = true;
                    }
                }
                let mut r = json!({ "type": "tool_result", "tool_use_id": p.id, "content": c });
                if is_error {
                    r["is_error"] = json!(true);
                }
                if p.kind == Kind::Member {
                    r["toolset_name"] = json!("computer");
                }
                content.push(r);
            }
        }
        for n in &obs.notes {
            content.push(text(n));
        }
        if let Some(p) = obs.pointer {
            content.push(text(&prompt::pointer_text(p)));
        }
        if let Some(t) = prompt::elements_text(&obs.elements) {
            content.push(text(&t));
        }
        if !image_used {
            if let Some(img) = &obs.screenshot {
                content.push(image_block(img));
            }
        }
        self.pending.clear();
        json!({ "role": "user", "content": content })
    }

    fn parse(&mut self, resp: Value) -> Result<TurnResponse> {
        if resp["stop_reason"] == "refusal" {
            let cat = resp
                .pointer("/stop_details/category")
                .and_then(Value::as_str)
                .unwrap_or("unspecified");
            return Err(Error::Provider(format!(
                "Claude declined this request (category: {cat})."
            )));
        }
        let content = resp["content"].as_array().cloned().unwrap_or_default();
        let mut steps = Vec::new();
        let mut words = Vec::new();
        let mut pending = Vec::new();
        let mut halted = false;

        for block in &content {
            match block["type"].as_str() {
                Some("text") => push_words(&mut words, block["text"].as_str()),
                // Progress notes between tool calls (display: "updates").
                Some("thinking") => push_words(&mut words, block["thinking"].as_str()),
                Some("tool_use") => {
                    let id = block["id"].as_str().unwrap_or_default().to_string();
                    let name = block["name"].as_str().unwrap_or_default();
                    let input = &block["input"];
                    let kind = if block["toolset_name"] == "computer" {
                        Kind::Member
                    } else {
                        Kind::Custom
                    };
                    if halted {
                        pending.push(Pending {
                            id,
                            kind,
                            steps: 0..0,
                            wants_image: false,
                            error: Some(HALT.into()),
                        });
                        continue;
                    }
                    let mapped = match kind {
                        Kind::Member => map_member(name, input),
                        Kind::Custom => map_custom(name, input),
                    };
                    match mapped {
                        Ok((new, wants_image)) => {
                            let start = steps.len();
                            steps.extend(new);
                            pending.push(Pending {
                                id,
                                kind,
                                steps: start..steps.len(),
                                wants_image,
                                error: None,
                            });
                        }
                        Err(e) => {
                            halted = true;
                            pending.push(Pending {
                                id,
                                kind,
                                steps: 0..0,
                                wants_image: false,
                                error: Some(e),
                            });
                        }
                    }
                }
                _ => {} // e.g. "fallback" blocks: kept in the transcript, nothing to do
            }
        }

        // Echo the assistant turn back unchanged.
        self.messages
            .push(json!({ "role": "assistant", "content": content }));
        let finished = pending.is_empty();
        self.pending = pending;

        let u = &resp["usage"];
        let n = |k: &str| u[k].as_u64().unwrap_or(0);
        Ok(TurnResponse {
            turn: kairo_core::action::ModelTurn {
                steps,
                message: (!words.is_empty()).then(|| words.join("\n")),
                finished,
                warning: None,
            },
            usage: Usage {
                input_tokens: n("input_tokens") + n("cache_creation_input_tokens"),
                cached_input_tokens: n("cache_read_input_tokens"),
                output_tokens: n("output_tokens"),
            },
        })
    }
}

fn push_words(words: &mut Vec<String>, s: Option<&str>) {
    if let Some(t) = s.map(str::trim).filter(|t| !t.is_empty()) {
        words.push(t.to_string());
    }
}

fn text(s: &str) -> Value {
    json!({ "type": "text", "text": s })
}

fn image_block(img: &EncodedImage) -> Value {
    json!({ "type": "image", "source": { "type": "base64", "media_type": img.mime, "data": image::b64(img) } })
}

/// The tools Claude gets: the computer toolset (minus members Kairo can't do
/// yet) plus two Kairo tools.
pub fn tools() -> Value {
    json!([
        {
            "type": TOOLSET,
            "configs": {
                "zoom": { "enabled": false },
                "cursor_position": { "enabled": false },
                "hold_key": { "enabled": false },
                "left_mouse_down": { "enabled": false },
                "left_mouse_up": { "enabled": false }
            }
        },
        {
            "name": "open_app",
            "description": "Open an installed app by name, e.g. \"Text Editor\" or \"Firefox\". Faster and more reliable than clicking icons. Common names like \"notepad\" or \"browser\" work too.",
            "input_schema": {
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"],
                "additionalProperties": false
            }
        },
        {
            "name": "click_element",
            "description": "Click a UI element from the 'Visible UI elements' list by its id. More reliable than pixel clicks.",
            "input_schema": {
                "type": "object",
                "properties": { "id": { "type": "string", "description": "Element id, e.g. e12" } },
                "required": ["id"],
                "additionalProperties": false
            }
        },
        {
            "name": "kairo_annotate",
            "description": "Draw on the user's screen to show them something (it does not click). Coordinates are screenshot pixels. When the thing is in the Visible UI elements list, also give its id as element: the shape then fits it exactly.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "shape": { "type": "string", "enum": ["circle", "rect", "arrow", "text"] },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "element": { "type": "string", "description": "Id from the Visible UI elements list, e.g. e12" },
                    "label": { "type": "string", "description": "Short caption shown next to the shape" }
                },
                "required": ["shape", "x", "y", "width", "height"],
                "additionalProperties": false
            }
        }
    ])
}

/// What to tell Claude about one call, from the outcomes of its steps.
fn outcome_text(outcomes: &[StepOutcome], steps: Range<usize>, screenshot: bool) -> (String, bool) {
    for i in steps {
        match outcomes.get(i).unwrap_or(&StepOutcome::Skipped) {
            StepOutcome::Done => {}
            StepOutcome::Failed(e) => return (format!("Error: {e}"), true),
            StepOutcome::Denied(r) => {
                return (
                    format!("The user declined this action ({r}). Do not retry it."),
                    true,
                )
            }
            StepOutcome::Blocked(r) => {
                return (format!("Blocked by the user's safety policy: {r}"), true)
            }
            StepOutcome::Skipped => return (HALT.into(), true),
        }
    }
    (
        if screenshot {
            "Current screen:".into()
        } else {
            "OK".into()
        },
        false,
    )
}

fn point(v: &Value) -> Option<Point> {
    let a = v.as_array()?;
    Some(Point::new(
        a.first()?.as_f64()?.round() as i32,
        a.get(1)?.as_f64()?.round() as i32,
    ))
}

fn modifiers(v: &Value) -> std::result::Result<Vec<Modifier>, String> {
    let Some(s) = v.as_str().filter(|s| !s.is_empty()) else {
        return Ok(vec![]);
    };
    s.split('+')
        .map(|m| {
            Modifier::parse(&m.trim().to_ascii_lowercase())
                .ok_or_else(|| format!("unknown modifier key {m:?}"))
        })
        .collect()
}

/// Map one computer-toolset member call to Kairo steps. `bool` = answer with the screenshot.
fn map_member(name: &str, input: &Value) -> std::result::Result<(Vec<Step>, bool), String> {
    let req = |k: &str| point(&input[k]).ok_or_else(|| format!("{name}: missing or bad {k}"));
    let click = |button, count| -> std::result::Result<(Vec<Step>, bool), String> {
        Ok((
            vec![Step::Action(Action::Click {
                at: point(&input["coordinate"]),
                button,
                count,
                modifiers: modifiers(&input["text"])?,
            })],
            false,
        ))
    };
    match name {
        "screenshot" => Ok((vec![], true)),
        "left_click" => click(MouseButton::Left, 1),
        "right_click" => click(MouseButton::Right, 1),
        "middle_click" => click(MouseButton::Middle, 1),
        "double_click" => click(MouseButton::Left, 2),
        "triple_click" => click(MouseButton::Left, 3),
        "left_click_drag" => Ok((
            vec![Step::Action(Action::Drag {
                from: req("start_coordinate")?,
                to: req("coordinate")?,
                modifiers: modifiers(&input["text"])?,
            })],
            false,
        )),
        "mouse_move" => Ok((
            vec![Step::Action(Action::Move {
                to: req("coordinate")?,
            })],
            false,
        )),
        "scroll" => {
            let amount = input["scroll_amount"].as_i64().unwrap_or(3).clamp(1, 50) as i32;
            let (dx, dy) = match input["scroll_direction"].as_str() {
                Some("up") => (0, -amount),
                Some("down") => (0, amount),
                Some("left") => (-amount, 0),
                Some("right") => (amount, 0),
                other => return Err(format!("scroll: bad scroll_direction {other:?}")),
            };
            Ok((
                vec![Step::Action(Action::Scroll {
                    at: point(&input["coordinate"]),
                    dx,
                    dy,
                    modifiers: modifiers(&input["text"])?,
                })],
                false,
            ))
        }
        "type" => {
            let t = input["text"].as_str().ok_or("type: missing text")?;
            Ok((
                vec![Step::Action(Action::Type {
                    text: t.to_string(),
                })],
                false,
            ))
        }
        "key" => {
            let t = input["text"].as_str().ok_or("key: missing text")?;
            let combo = KeyCombo::parse(t).ok_or_else(|| format!("key: unknown key {t:?}"))?;
            let repeat = input["repeat"].as_u64().unwrap_or(1).clamp(1, 100) as usize;
            Ok((vec![Step::Action(Action::Key { combo }); repeat], false))
        }
        "wait" => {
            let secs = input["duration"].as_f64().unwrap_or(1.0).clamp(0.0, 300.0);
            Ok((
                vec![Step::Action(Action::Wait {
                    ms: (secs * 1000.0) as u32,
                })],
                false,
            ))
        }
        other => Err(format!(
            "{other} is not available in Kairo. Use screenshot and the other actions."
        )),
    }
}

/// Map a call to one of Kairo's own tools.
fn map_custom(name: &str, input: &Value) -> std::result::Result<(Vec<Step>, bool), String> {
    match name {
        "open_app" => {
            let name = input["name"].as_str().ok_or("open_app: missing name")?;
            Ok((
                vec![Step::Action(Action::OpenApp {
                    name: name.to_string(),
                })],
                false,
            ))
        }
        "click_element" => {
            let id = input["id"].as_str().ok_or("click_element: missing id")?;
            Ok((
                vec![Step::Action(Action::ClickElement { id: id.to_string() })],
                false,
            ))
        }
        "kairo_annotate" => {
            let shape = match input["shape"].as_str() {
                Some("circle") => Shape::Circle,
                Some("rect") => Shape::Rect,
                Some("arrow") => Shape::Arrow,
                Some("text") => Shape::Text,
                other => return Err(format!("kairo_annotate: bad shape {other:?}")),
            };
            let n = |k: &str| input[k].as_i64().unwrap_or(0);
            Ok((
                vec![Step::Overlay(Overlay::Annotate {
                    shape,
                    rect: Rect::new(
                        n("x") as i32,
                        n("y") as i32,
                        n("width").max(1) as u32,
                        n("height").max(1) as u32,
                    ),
                    element: input["element"].as_str().map(str::to_string),
                    label: input["label"].as_str().map(str::to_string),
                    ttl_ms: 4000,
                })],
                false,
            ))
        }
        other => Err(format!("unknown tool {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn session() -> AnthropicSession {
        let profile = ProviderProfile::preset(crate::ProviderKind::Anthropic);
        AnthropicSession {
            http: Http::new(&profile, None).unwrap(),
            model: profile.model,
            system: "sys".into(),
            task: "open settings".into(),
            messages: Vec::new(),
            pending: Vec::new(),
        }
    }

    fn img() -> EncodedImage {
        EncodedImage {
            mime: "image/png",
            bytes: Arc::from(vec![1u8, 2, 3]),
            size: Size::new(10, 10),
        }
    }

    /// A response in the documented shape: a batch of three member calls plus text.
    fn batch_response() -> Value {
        json!({
            "id": "msg_1", "type": "message", "role": "assistant", "stop_reason": "tool_use",
            "content": [
                { "type": "text", "text": "Searching for cats." },
                { "type": "tool_use", "id": "toolu_A", "name": "left_click", "toolset_name": "computer", "input": { "coordinate": [640, 60] } },
                { "type": "tool_use", "id": "toolu_B", "name": "type", "toolset_name": "computer", "input": { "text": "pictures of cats" } },
                { "type": "tool_use", "id": "toolu_C", "name": "key", "toolset_name": "computer", "input": { "text": "Tab", "repeat": 2 } },
                { "type": "tool_use", "id": "toolu_D", "name": "screenshot", "toolset_name": "computer", "input": {} }
            ],
            "usage": { "input_tokens": 100, "cache_creation_input_tokens": 20, "cache_read_input_tokens": 500, "output_tokens": 40 }
        })
    }

    #[test]
    fn request_uses_the_toolset_and_model_gated_extras() {
        let s = session();
        let (body, headers) = s.request();
        assert_eq!(body["model"], "claude-opus-5-5");
        assert_eq!(body["tools"][0]["type"], TOOLSET);
        assert!(
            body["tools"][0].get("name").is_none(),
            "the toolset entry takes no name"
        );
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["thinking"]["display"], "updates");
        assert_eq!(body["output_config"]["effort"], "medium");
        assert!(body.get("temperature").is_none());
        let beta = &headers[0].1;
        assert!(
            beta.contains("server-side-fallback-2026-07-01")
                && beta.contains("thinking-display-updates-2026-08-18")
        );

        let mut haiku = session();
        haiku.model = "claude-haiku-5-5".into();
        let (body, headers) = haiku.request();
        assert!(
            body.get("fallbacks").is_none() && body.get("thinking").is_none() && headers.is_empty()
        );
    }

    #[test]
    fn first_message_has_task_elements_and_image() {
        let mut s = session();
        let obs = Observation {
            screenshot: Some(img()),
            ..Default::default()
        };
        let m = s.user_message(&obs);
        let c = m["content"].as_array().unwrap();
        assert_eq!(c[0]["text"], "Task: open settings");
        assert_eq!(c.last().unwrap()["type"], "image");
    }

    #[test]
    fn parses_a_batch_and_answers_every_call_with_toolset_name() {
        let mut s = session();
        s.user_message(&Observation::default());
        s.messages.push(json!({"role":"user","content":[]}));
        let r = s.parse(batch_response()).unwrap();
        assert!(!r.turn.finished);
        assert_eq!(r.turn.message.as_deref(), Some("Searching for cats."));
        assert_eq!(r.turn.steps.len(), 4); // click, type, Tab, Tab
        assert_eq!(
            r.usage,
            Usage {
                input_tokens: 120,
                cached_input_tokens: 500,
                output_tokens: 40
            }
        );
        // assistant content echoed unchanged
        assert_eq!(
            s.messages.last().unwrap()["content"],
            batch_response()["content"]
        );

        // Next turn: click OK, type DENIED, Tab+Tab skipped → halt text; screenshot gets the image.
        let obs = Observation {
            screenshot: Some(img()),
            outcomes: vec![
                StepOutcome::Done,
                StepOutcome::Denied("looks risky".into()),
                StepOutcome::Skipped,
                StepOutcome::Skipped,
            ],
            notes: vec!["The user declined: type 16 characters.".into()],
            ..Default::default()
        };
        let m = s.user_message(&obs);
        let c = m["content"].as_array().unwrap();
        let results: Vec<&Value> = c.iter().filter(|b| b["type"] == "tool_result").collect();
        assert_eq!(results.len(), 4);
        for r in &results {
            assert_eq!(r["toolset_name"], "computer");
        }
        assert_eq!(results[0]["tool_use_id"], "toolu_A");
        assert_eq!(results[0]["content"][0]["text"], "OK");
        assert_eq!(results[1]["is_error"], true);
        assert_eq!(results[2]["content"][0]["text"], HALT);
        assert_eq!(results[3]["tool_use_id"], "toolu_D");
        assert_eq!(results[3]["content"][1]["type"], "image");
        assert_eq!(
            c.iter().filter(|b| b["type"] == "image").count(),
            0,
            "image only inside the screenshot result"
        );
        assert!(c
            .iter()
            .any(|b| b["type"] == "text" && b["text"].as_str().unwrap().contains("declined")));
    }

    #[test]
    fn no_tool_calls_means_finished_and_refusals_are_errors() {
        let mut s = session();
        let r = s
            .parse(json!({"stop_reason":"end_turn","content":[{"type":"text","text":"Done: settings are open."}],"usage":{}}))
            .unwrap();
        assert!(r.turn.finished && r.turn.steps.is_empty());
        let e = s.parse(json!({"stop_reason":"refusal","stop_details":{"type":"refusal","category":"cyber"},"content":[]}));
        assert!(e.unwrap_err().to_string().contains("cyber"));
    }

    #[test]
    fn member_mapping() {
        let (s, _) = map_member(
            "left_click",
            &json!({"coordinate":[10,20],"text":"ctrl+shift"}),
        )
        .unwrap();
        assert_eq!(
            s[0],
            Step::Action(Action::Click {
                at: Some(Point::new(10, 20)),
                button: MouseButton::Left,
                count: 1,
                modifiers: vec![Modifier::Ctrl, Modifier::Shift]
            })
        );
        let (s, _) = map_member(
            "scroll",
            &json!({"coordinate":[5,5],"scroll_direction":"up","scroll_amount":4}),
        )
        .unwrap();
        assert!(matches!(
            s[0],
            Step::Action(Action::Scroll { dy: -4, dx: 0, .. })
        ));
        let (s, _) = map_member("key", &json!({"text":"Return"})).unwrap();
        assert_eq!(
            s[0],
            Step::Action(Action::Key {
                combo: KeyCombo::parse("enter").unwrap()
            })
        );
        let (_, shot) = map_member("screenshot", &json!({})).unwrap();
        assert!(shot);
        assert!(map_member("zoom", &json!({})).is_err());
    }

    #[test]
    fn a_bad_call_halts_the_rest_of_the_batch() {
        let mut s = session();
        let r = s
            .parse(json!({"stop_reason":"tool_use","content":[
                {"type":"tool_use","id":"a","name":"key","toolset_name":"computer","input":{"text":"a+b"}},
                {"type":"tool_use","id":"b","name":"left_click","toolset_name":"computer","input":{"coordinate":[1,1]}}
            ],"usage":{}}))
            .unwrap();
        assert!(r.turn.steps.is_empty());
        assert_eq!(s.pending[1].error.as_deref(), Some(HALT));
    }
}
