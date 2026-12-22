//! OpenAI **Responses API** with the GA `computer` tool.
//!
//! Wire contract (verified 2026-12):
//! - `tools: [{"type": "computer"}]` (plus our two function tools);
//! - output items of type `computer_call` carry an ordered `actions` array:
//!   `click{button,x,y,keys?}`, `double_click{x,y}`, `drag{path:[{x,y}…]}`,
//!   `move{x,y}`, `scroll{x,y,scroll_x,scroll_y}` (pixel deltas, ~100 per wheel
//!   click), `keypress{keys:[…]}`, `type{text}`, `wait`, `screenshot`;
//! - we answer with `computer_call_output` → `computer_screenshot`
//!   (`detail: "original"`) and chain turns with `previous_response_id`;
//! - `pending_safety_checks` must be acknowledged; Kairo first asks the user.

use async_trait::async_trait;
use kairo_core::action::{
    Action, KeyCombo, ModelTurn, Modifier, MouseButton, Overlay, Shape, Step,
};
use kairo_core::budget::Usage;
use kairo_core::geometry::{Point, Rect, Size};
use kairo_core::ports::TaskContext;
use kairo_core::ports::{
    ModelProvider, Observation, ProviderInfo, ProviderSession, StepOutcome, TurnResponse,
};
use kairo_core::{Error, Result};
use kairo_keys::ApiKey;
use serde_json::{json, Value};

use crate::http::Http;
use crate::profile::ProviderProfile;
use crate::{image, pricing, prompt};

/// OpenAI as a Kairo provider.
pub struct OpenAi {
    http: Http,
    profile: ProviderProfile,
}

impl OpenAi {
    /// Create from a profile and key.
    pub fn new(profile: ProviderProfile, key: Option<ApiKey>) -> Result<Self> {
        Ok(Self {
            http: Http::new(&profile, key)?,
            profile,
        })
    }
}

#[async_trait]
impl ModelProvider for OpenAi {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            provider: "openai".into(),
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
        screen.fit_within(self.profile.max_image)
    }

    async fn start(&self, task: &str, ctx: &TaskContext) -> Result<Box<dyn ProviderSession>> {
        if self.profile.model.is_empty() {
            return Err(Error::Provider(
                "choose a model in Settings (click Test to list them)".into(),
            ));
        }
        Ok(Box::new(OpenAiSession {
            http: self.http.clone(),
            model: self.profile.model.clone(),
            instructions: prompt::system_prompt() + &prompt::context_text(ctx),
            task: task.to_string(),
            previous: None,
            pending: Vec::new(),
        }))
    }

    async fn ping(&self) -> Result<()> {
        crate::check_model(&self.http, &self.profile.model).await
    }
}

#[derive(Debug, Clone)]
enum Pending {
    Computer {
        call_id: String,
        steps: std::ops::Range<usize>,
        checks: Vec<Value>,
    },
    Function {
        call_id: String,
        steps: std::ops::Range<usize>,
        error: Option<String>,
    },
}

struct OpenAiSession {
    http: Http,
    model: String,
    instructions: String,
    task: String,
    previous: Option<String>,
    pending: Vec<Pending>,
}

#[async_trait]
impl ProviderSession for OpenAiSession {
    async fn step(&mut self, obs: Observation) -> Result<TurnResponse> {
        let body = self.request(&obs);
        let resp = self.http.post("/responses", &body, &[]).await?;
        self.pending.clear();
        self.parse(resp)
    }
}

fn first_problem(outcomes: &[StepOutcome], steps: std::ops::Range<usize>) -> Option<String> {
    steps
        .into_iter()
        .find_map(|i| match outcomes.get(i).unwrap_or(&StepOutcome::Skipped) {
            StepOutcome::Done => None,
            StepOutcome::Failed(e) => Some(format!("failed: {e}")),
            StepOutcome::Denied(r) => Some(format!("declined by the user ({r}); do not retry it")),
            StepOutcome::Blocked(r) => Some(format!("blocked by the user's safety policy ({r})")),
            StepOutcome::Skipped => Some("not executed because an earlier action failed".into()),
        })
}

impl OpenAiSession {
    fn request(&self, obs: &Observation) -> Value {
        let mut input = Vec::new();
        let mut notes: Vec<String> = obs.notes.clone();
        notes.extend(obs.pointer.map(prompt::pointer_text));
        let shot = obs.screenshot.as_ref().map(|img| {
            json!({ "type": "computer_screenshot", "image_url": image::data_uri(img), "detail": "original" })
        });
        let mut image_used = false;

        for p in &self.pending {
            match p {
                Pending::Computer {
                    call_id,
                    steps,
                    checks,
                } => {
                    let declined = steps
                        .clone()
                        .any(|i| matches!(obs.outcomes.get(i), Some(StepOutcome::Denied(_))));
                    let mut item = json!({ "type": "computer_call_output", "call_id": call_id });
                    if let Some(s) = &shot {
                        item["output"] = s.clone();
                        image_used = true;
                    }
                    if !checks.is_empty() && !declined {
                        item["acknowledged_safety_checks"] = Value::Array(checks.clone());
                    }
                    if let Some(problem) = first_problem(&obs.outcomes, steps.clone()) {
                        // computer_call_output has no error field: say it in words.
                        notes.push(format!(
                            "Some of your computer actions did not complete: {problem}."
                        ));
                    }
                    input.push(item);
                }
                Pending::Function {
                    call_id,
                    steps,
                    error,
                } => {
                    let out = error
                        .clone()
                        .or_else(|| {
                            first_problem(&obs.outcomes, steps.clone())
                                .map(|p| format!("Error: {p}"))
                        })
                        .unwrap_or_else(|| "OK".into());
                    input.push(json!({ "type": "function_call_output", "call_id": call_id, "output": out }));
                }
            }
        }

        let mut text = String::new();
        if self.previous.is_none() {
            text.push_str(&format!("Task: {}\n", self.task));
        }
        for n in &notes {
            text.push_str(n);
            text.push('\n');
        }
        if let Some(t) = prompt::elements_text(&obs.elements) {
            text.push_str(&t);
        }
        let mut content = Vec::new();
        if !text.trim().is_empty() {
            content.push(json!({ "type": "input_text", "text": text }));
        }
        if !image_used {
            if let Some(img) = &obs.screenshot {
                content.push(json!({ "type": "input_image", "image_url": image::data_uri(img), "detail": "original" }));
            }
        }
        if !content.is_empty() {
            input.push(json!({ "role": "user", "content": content }));
        }

        let mut body = json!({
            "model": self.model,
            "instructions": self.instructions,
            "tools": tools(),
            "input": input,
        });
        if let Some(prev) = &self.previous {
            body["previous_response_id"] = json!(prev);
        }
        body
    }

    fn parse(&mut self, resp: Value) -> Result<TurnResponse> {
        if let Some(id) = resp["id"].as_str() {
            self.previous = Some(id.to_string());
        }
        let mut steps = Vec::new();
        let mut words = Vec::new();
        let mut warnings = Vec::new();

        for item in resp["output"].as_array().cloned().unwrap_or_default() {
            match item["type"].as_str() {
                Some("message") => {
                    for c in item["content"].as_array().cloned().unwrap_or_default() {
                        if let Some(t) = c["text"].as_str().map(str::trim).filter(|t| !t.is_empty())
                        {
                            words.push(t.to_string());
                        }
                    }
                }
                Some("computer_call") => {
                    let start = steps.len();
                    for a in item["actions"].as_array().cloned().unwrap_or_default() {
                        match map_action(&a) {
                            Ok(Some(s)) => steps.push(s),
                            Ok(None) => {}
                            Err(e) => {
                                words.push(format!("(skipped an action Kairo couldn't read: {e})"))
                            }
                        }
                    }
                    let checks = item["pending_safety_checks"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    for c in &checks {
                        warnings.push(
                            c["message"]
                                .as_str()
                                .unwrap_or("the provider flagged this step")
                                .to_string(),
                        );
                    }
                    self.pending.push(Pending::Computer {
                        call_id: item["call_id"].as_str().unwrap_or_default().to_string(),
                        steps: start..steps.len(),
                        checks,
                    });
                }
                Some("function_call") => {
                    let call_id = item["call_id"].as_str().unwrap_or_default().to_string();
                    let args: Value = item["arguments"]
                        .as_str()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or(Value::Null);
                    let start = steps.len();
                    let error = match map_function(item["name"].as_str().unwrap_or_default(), &args)
                    {
                        Ok(s) => {
                            steps.push(s);
                            None
                        }
                        Err(e) => Some(format!("Error: {e}")),
                    };
                    self.pending.push(Pending::Function {
                        call_id,
                        steps: start..steps.len(),
                        error,
                    });
                }
                _ => {} // reasoning items etc. stay server-side via previous_response_id
            }
        }

        let u = &resp["usage"];
        let input = u["input_tokens"].as_u64().unwrap_or(0);
        let cached = u
            .pointer("/input_tokens_details/cached_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        Ok(TurnResponse {
            turn: ModelTurn {
                steps,
                message: (!words.is_empty()).then(|| words.join("\n")),
                finished: self.pending.is_empty(),
                warning: (!warnings.is_empty()).then(|| warnings.join(" ")),
            },
            usage: Usage {
                input_tokens: input.saturating_sub(cached),
                cached_input_tokens: cached,
                output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
            },
        })
    }
}

/// Our function tools, in Responses API form.
fn tools() -> Value {
    json!([
        { "type": "computer" },
        {
            "type": "function",
            "name": "open_app",
            "description": "Open an installed app by name, e.g. \"Text Editor\" or \"Firefox\". Faster and more reliable than clicking icons.",
            "parameters": {
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"],
                "additionalProperties": false
            }
        },
        {
            "type": "function",
            "name": "click_element",
            "description": "Click a UI element from the 'Visible UI elements' list by its id. More reliable than pixel clicks.",
            "parameters": {
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"],
                "additionalProperties": false
            }
        },
        {
            "type": "function",
            "name": "kairo_annotate",
            "description": "Draw on the user's screen to show them something (it does not click). Coordinates are screenshot pixels. When the thing is in the Visible UI elements list, also give its id as element: the shape then fits it exactly.",
            "parameters": {
                "type": "object",
                "properties": {
                    "shape": { "type": "string", "enum": ["circle", "rect", "arrow", "text"] },
                    "x": { "type": "integer" }, "y": { "type": "integer" },
                    "width": { "type": "integer" }, "height": { "type": "integer" },
                    "element": { "type": "string", "description": "Id from the Visible UI elements list, e.g. e12" },
                    "label": { "type": "string" }
                },
                "required": ["shape", "x", "y", "width", "height"],
                "additionalProperties": false
            }
        }
    ])
}

fn xy(a: &Value) -> std::result::Result<Point, String> {
    match (a["x"].as_f64(), a["y"].as_f64()) {
        (Some(x), Some(y)) => Ok(Point::new(x.round() as i32, y.round() as i32)),
        _ => Err(format!("{} without x/y", a["type"])),
    }
}

fn keys_modifiers(a: &Value) -> Vec<Modifier> {
    a["keys"]
        .as_array()
        .map(|ks| {
            ks.iter()
                .filter_map(|k| k.as_str())
                .filter_map(|k| Modifier::parse(&k.to_ascii_lowercase()))
                .collect()
        })
        .unwrap_or_default()
}

/// Map one computer action. `Ok(None)` for actions that need no input (screenshot).
fn map_action(a: &Value) -> std::result::Result<Option<Step>, String> {
    let act = match a["type"].as_str() {
        Some("screenshot") => return Ok(None),
        Some("click") => Action::Click {
            at: Some(xy(a)?),
            button: match a["button"].as_str() {
                Some("right") => MouseButton::Right,
                Some("wheel") | Some("middle") => MouseButton::Middle,
                _ => MouseButton::Left,
            },
            count: 1,
            modifiers: keys_modifiers(a),
        },
        Some("double_click") => Action::Click {
            at: Some(xy(a)?),
            button: MouseButton::Left,
            count: 2,
            modifiers: keys_modifiers(a),
        },
        Some("move") => Action::Move { to: xy(a)? },
        Some("drag") => {
            let path: Vec<Point> = a["path"]
                .as_array()
                .map(|p| p.iter().filter_map(|pt| xy(pt).ok()).collect())
                .unwrap_or_default();
            match (path.first(), path.last()) {
                (Some(from), Some(to)) if path.len() >= 2 => Action::Drag {
                    from: *from,
                    to: *to,
                    modifiers: keys_modifiers(a),
                },
                _ => return Err("drag needs at least two path points".into()),
            }
        }
        Some("scroll") => {
            // Pixel deltas → wheel clicks (~100 px each), at least one click if non-zero.
            let clicks = |v: &Value| {
                let d = v.as_f64().unwrap_or(0.0);
                let c = (d / 100.0).round() as i32;
                if d != 0.0 && c == 0 {
                    d.signum() as i32
                } else {
                    c
                }
            };
            Action::Scroll {
                at: xy(a).ok(),
                dx: clicks(&a["scroll_x"]),
                dy: clicks(&a["scroll_y"]),
                modifiers: keys_modifiers(a),
            }
        }
        Some("keypress") => {
            let keys: Vec<String> = a["keys"]
                .as_array()
                .map(|k| {
                    k.iter()
                        .filter_map(|s| s.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let joined = keys.join("+");
            Action::Key {
                combo: KeyCombo::parse(&joined)
                    .ok_or_else(|| format!("unknown keys {joined:?}"))?,
            }
        }
        Some("type") => Action::Type {
            text: a["text"].as_str().ok_or("type without text")?.to_string(),
        },
        Some("wait") => Action::Wait { ms: 1000 },
        other => return Err(format!("unknown action {other:?}")),
    };
    Ok(Some(Step::Action(act)))
}

fn map_function(name: &str, args: &Value) -> std::result::Result<Step, String> {
    match name {
        "open_app" => Ok(Step::Action(Action::OpenApp {
            name: args["name"].as_str().ok_or("missing name")?.to_string(),
        })),
        "click_element" => Ok(Step::Action(Action::ClickElement {
            id: args["id"].as_str().ok_or("missing id")?.to_string(),
        })),
        "kairo_annotate" => {
            let shape = match args["shape"].as_str() {
                Some("circle") => Shape::Circle,
                Some("rect") => Shape::Rect,
                Some("arrow") => Shape::Arrow,
                Some("text") => Shape::Text,
                other => return Err(format!("bad shape {other:?}")),
            };
            let n = |k: &str| args[k].as_i64().unwrap_or(0);
            Ok(Step::Overlay(Overlay::Annotate {
                shape,
                rect: Rect::new(
                    n("x") as i32,
                    n("y") as i32,
                    n("width").max(1) as u32,
                    n("height").max(1) as u32,
                ),
                element: args["element"].as_str().map(str::to_string),
                label: args["label"].as_str().map(str::to_string),
                ttl_ms: 4000,
            }))
        }
        other => Err(format!("unknown function {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairo_core::ports::EncodedImage;
    use std::sync::Arc;

    fn session() -> OpenAiSession {
        let mut p = ProviderProfile::preset(crate::ProviderKind::OpenAi);
        p.model = "test-model".into();
        OpenAiSession {
            http: Http::new(&p, None).unwrap(),
            model: p.model,
            instructions: String::new(),
            task: "find penguins".into(),
            previous: None,
            pending: vec![],
        }
    }

    fn img() -> EncodedImage {
        EncodedImage {
            mime: "image/png",
            bytes: Arc::from(vec![9u8]),
            size: Size::new(4, 4),
        }
    }

    #[test]
    fn first_request_sends_task_and_image() {
        let s = session();
        let b = s.request(&Observation {
            screenshot: Some(img()),
            ..Default::default()
        });
        assert_eq!(b["tools"][0]["type"], "computer");
        assert!(b.get("previous_response_id").is_none());
        let c = &b["input"][0]["content"];
        assert!(c[0]["text"].as_str().unwrap().contains("find penguins"));
        assert_eq!(c[1]["type"], "input_image");
        assert_eq!(c[1]["detail"], "original");
    }

    #[test]
    fn parses_batched_actions_then_returns_screenshot_with_previous_id() {
        let mut s = session();
        let r = s
            .parse(json!({
                "id": "resp_1",
                "output": [
                    { "type": "reasoning", "summary": [] },
                    { "type": "computer_call", "call_id": "call_002", "status": "completed", "pending_safety_checks": [],
                      "actions": [
                        { "type": "click", "button": "left", "x": 405, "y": 157 },
                        { "type": "type", "text": "penguin" },
                        { "type": "keypress", "keys": ["CTRL", "A"] },
                        { "type": "scroll", "x": 10, "y": 10, "scroll_x": 0, "scroll_y": 250 },
                        { "type": "screenshot" }
                      ] }
                ],
                "usage": { "input_tokens": 1000, "output_tokens": 50, "input_tokens_details": { "cached_tokens": 800 } }
            }))
            .unwrap();
        assert_eq!(r.turn.steps.len(), 4);
        assert!(!r.turn.finished && r.turn.warning.is_none());
        assert_eq!(
            r.usage,
            Usage {
                input_tokens: 200,
                cached_input_tokens: 800,
                output_tokens: 50
            }
        );
        assert!(matches!(
            r.turn.steps[3],
            Step::Action(Action::Scroll { dy: 3, dx: 0, .. })
        ));
        assert_eq!(
            r.turn.steps[2],
            Step::Action(Action::Key {
                combo: KeyCombo::parse("ctrl+a").unwrap()
            })
        );

        let b = s.request(&Observation {
            screenshot: Some(img()),
            outcomes: vec![StepOutcome::Done; 4],
            ..Default::default()
        });
        assert_eq!(b["previous_response_id"], "resp_1");
        assert_eq!(b["input"][0]["type"], "computer_call_output");
        assert_eq!(b["input"][0]["call_id"], "call_002");
        assert_eq!(b["input"][0]["output"]["type"], "computer_screenshot");
    }

    #[test]
    fn safety_checks_become_a_warning_and_are_acknowledged_after_yes() {
        let mut s = session();
        let r = s
            .parse(json!({ "id": "r2", "output": [ { "type": "computer_call", "call_id": "c1",
                "pending_safety_checks": [ { "id": "sc1", "code": "malicious_instructions", "message": "Check the page before continuing." } ],
                "actions": [ { "type": "click", "button": "left", "x": 1, "y": 1 } ] } ], "usage": {} }))
            .unwrap();
        assert_eq!(
            r.turn.warning.as_deref(),
            Some("Check the page before continuing.")
        );
        let b = s.request(&Observation {
            screenshot: Some(img()),
            outcomes: vec![StepOutcome::Done],
            ..Default::default()
        });
        assert_eq!(b["input"][0]["acknowledged_safety_checks"][0]["id"], "sc1");
    }

    #[test]
    fn no_calls_means_finished() {
        let mut s = session();
        let r = s
            .parse(json!({ "id": "r3", "output": [ { "type": "message", "content": [ { "type": "output_text", "text": "Done." } ] } ], "usage": {} }))
            .unwrap();
        assert!(r.turn.finished);
        assert_eq!(r.turn.message.as_deref(), Some("Done."));
    }
}
