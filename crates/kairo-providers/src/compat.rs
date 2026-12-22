//! **OpenAI-compatible** chat endpoints (Ollama, vLLM, LM Studio, OpenRouter…).
//!
//! These servers don't have a computer-use tool, so we ask the model to reply
//! with a JSON object in Kairo's own action schema:
//! `{"steps": [...], "message": "...", "finished": false}`.
//! Only the newest screenshot is kept in the history to save tokens
//! (there's no thinking to preserve here, so editing old turns is safe).
//!
//! **Speed:** many open models (Qwen 3 and later, Nemotron, GLM) "think out
//! loud" before every answer, which can take longer than the answer itself.
//! Kairo turns that off for them (`enable_thinking: false`); a server that
//! refuses the setting gets the request again without it.

use async_trait::async_trait;
use kairo_core::action::{ModelTurn, Step};
use kairo_core::budget::Usage;
use kairo_core::geometry::Size;
use kairo_core::ports::TaskContext;
use kairo_core::ports::{
    ModelProvider, Observation, ProviderInfo, ProviderSession, StepOutcome, TurnResponse,
};
use kairo_core::{Error, Result};
use kairo_keys::ApiKey;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::http::Http;
use crate::profile::{CoordSpace, ProviderProfile};
use crate::{image, pricing, prompt};

/// Any OpenAI-compatible chat-completions server.
pub struct Compat {
    http: Http,
    profile: ProviderProfile,
}

impl Compat {
    /// Create from a profile and (optional) key.
    pub fn new(profile: ProviderProfile, key: Option<ApiKey>) -> Result<Self> {
        Ok(Self {
            http: Http::new(&profile, key)?,
            profile,
        })
    }
}

#[async_trait]
impl ModelProvider for Compat {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            provider: "openai-compatible".into(),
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
        self.require_vision().await?;
        let proto = JsonProtocol::new(self.profile.coordinates.resolve(&self.profile.model));
        Ok(Box::new(CompatSession {
            http: self.http.clone(),
            model: self.profile.model.clone(),
            no_think: thinks_by_default(&self.profile.model),
            messages: vec![
                json!({ "role": "system", "content": proto.system(ctx) }),
                json!({ "role": "user", "content": format!("Task: {task}") }),
            ],
            proto,
        }))
    }

    async fn ping(&self) -> Result<()> {
        crate::check_model(&self.http, &self.profile.model).await?;
        if !self.profile.model.is_empty() {
            self.require_vision().await?;
        }
        Ok(())
    }
}

/// Model-name fragments of models known to understand images.
const VISION_HINTS: &[&str] = &[
    "vl",
    "vision",
    "llava",
    "gemma3",
    "gemma-3",
    "minicpm-v",
    "pixtral",
    "ui-tars",
    "uitars",
    "moondream",
    "qvq",
    "internvl",
    "glm-4v",
    "glm-4.5v",
    "multimodal",
    "molmo",
    "llama4",
    "llama-4",
    "mistral-small-3",
    "gpt-4o",
    "gpt-4.1",
    "gpt-5",
    "claude",
    "gemini",
    "omni",
];

/// Guess from the name alone. `true` = looks like a vision model; `false` = no idea.
pub fn name_suggests_vision(model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    VISION_HINTS.iter().any(|h| m.contains(h))
}

impl Compat {
    /// `Some(true/false)` when the server says, else `None`.
    async fn vision_capability(&self) -> Option<bool> {
        // Ollama: POST /api/show → {"capabilities": ["completion", "vision", …]}
        let url = format!("{}/api/show", self.http.root());
        let info = self
            .http
            .try_post_url(&url, &json!({ "model": self.profile.model }))
            .await?;
        let caps = info["capabilities"].as_array()?;
        Some(caps.iter().any(|c| c == "vision"))
    }

    /// Refuse text-only models: they can't see screenshots and would click blind.
    async fn require_vision(&self) -> Result<()> {
        // The server may not say (non-Ollama). Then fall back to the name; if the
        // name gives no hint either, let the model try rather than block it.
        let sees = match self.vision_capability().await {
            Some(v) => v,
            None => return Ok(()),
        };
        if sees {
            return Ok(());
        }
        Err(text_only(&self.profile.model))
    }
}

/// The error for a model that can't look at screenshots.
fn text_only(model: &str) -> Error {
    Error::Provider(format!(
        "\"{model}\" can't see images (it's a text-only model), and Kairo needs to see the \
         screen. Pick a model that can see images in Settings: on NVIDIA \
         qwen/qwen4-35b-a3b or moonshotai/kimi-k3.1-pro; on Ollama qwen2.5vl:7b, gemma3:12b or \
         llama3.2-vision (`ollama pull qwen2.5vl:7b`)."
    ))
}

/// Does this server error mean "this model doesn't take images"? Servers
/// word it differently (vLLM: "multimodal processing is not enabled",
/// OpenAI-style: "image input is not supported", …).
fn images_refused(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    m.contains("multimodal")
        || m.contains("image input")
        || m.contains("image_url")
        || m.contains("does not support image")
        || m.contains("doesn't support image")
        || m.contains("images are not supported")
        || m.contains("vision is not supported")
}

/// Tool-calling prompt plus the JSON protocol.
pub fn system_prompt() -> String {
    format!(
        "{}\n\nReply with ONLY one JSON object, no prose around it:\n\
{{\"steps\": [ ...actions... ], \"message\": \"usually empty; only an answer to the user's question, or why you could not do the task\", \"finished\": false}}\n\
Actions (coordinates are screenshot pixels):\n\
{{\"type\":\"click\",\"at\":{{\"x\":10,\"y\":20}},\"button\":\"left\",\"count\":1}}\n\
{{\"type\":\"move\",\"to\":{{\"x\":10,\"y\":20}}}}\n\
{{\"type\":\"drag\",\"from\":{{\"x\":1,\"y\":2}},\"to\":{{\"x\":3,\"y\":4}}}}\n\
{{\"type\":\"scroll\",\"at\":{{\"x\":10,\"y\":20}},\"dx\":0,\"dy\":3}}   (dy>0 scrolls down, in wheel clicks)\n\
{{\"type\":\"type\",\"text\":\"hello\"}}\n\
{{\"type\":\"key\",\"combo\":\"ctrl+s\"}}\n\
{{\"type\":\"wait\",\"ms\":500}}\n\
{{\"type\":\"click_element\",\"id\":\"e12\"}}\n\
{{\"type\":\"open_app\",\"name\":\"Text Editor\"}}   (opens an installed app by name: faster than clicking icons)\n\
{{\"type\":\"open_app\",\"name\":\"youtube.com\"}}   (opens a website in the user's browser: use this for any site, never click to it)\n\
{{\"type\":\"annotate\",\"shape\":\"circle\",\"rect\":{{\"x\":1,\"y\":2,\"width\":30,\"height\":20}},\"element\":\"e12\",\"label\":\"Click here\"}}   (rect is x, y, width, height; element is optional)\n\
Set \"finished\": true with an empty \"steps\" list when the task is done. To answer a question, send the answer in \
\"message\" and \"finished\": true in one reply, together with an annotate step circling where on the screen the \
answer is (for example the view count you read): the answer is written next to that circle.",
        prompt::system_prompt()
    )
}

/// The coordinate instruction for the system prompt.
fn coord_rule(space: CoordSpace) -> String {
    match space {
        CoordSpace::Grid1000 => {
            "\n\nIMPORTANT: write every coordinate and box on a 0–1000 grid over the screenshot: \
(0,0) is the top-left corner and (1000,1000) the bottom-right, whatever the image size."
                .into()
        }
        _ => "\n\nIMPORTANT: write every coordinate in pixels of the screenshot you were sent \
(its size is given with each screenshot); (0,0) is the top-left corner."
            .into(),
    }
}

/// Multiply every point and box in `steps` by (fx, fy).
fn scale_steps(steps: &mut [Step], fx: f64, fy: f64) {
    use kairo_core::action::{Action, Overlay};
    use kairo_core::geometry::{Point, Rect};
    let p = |pt: &mut Point| {
        *pt = Point::new(
            (pt.x as f64 * fx).round() as i32,
            (pt.y as f64 * fy).round() as i32,
        )
    };
    for s in steps {
        match s {
            Step::Action(Action::Move { to }) => p(to),
            Step::Action(Action::Click { at: Some(at), .. })
            | Step::Action(Action::Scroll { at: Some(at), .. }) => p(at),
            Step::Action(Action::Drag { from, to, .. }) => {
                p(from);
                p(to);
            }
            Step::Overlay(Overlay::Annotate { rect, .. }) => {
                *rect = Rect::new(
                    (rect.x as f64 * fx).round() as i32,
                    (rect.y as f64 * fy).round() as i32,
                    (rect.width as f64 * fx).round().max(1.0) as u32,
                    (rect.height as f64 * fy).round().max(1.0) as u32,
                )
            }
            _ => {}
        }
    }
}

struct CompatSession {
    http: Http,
    model: String,
    /// Ask the server to skip the model's thinking (see the module docs).
    no_think: bool,
    proto: JsonProtocol,
    messages: Vec<Value>,
}

/// Open models that think before answering unless told not to.
fn thinks_by_default(model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    [
        "qwen3", "qwen-3", "qwen4", "qwen-4", "nemotron", "glm-4.5", "glm-4.6", "glm-5",
    ]
    .iter()
    .any(|k| m.contains(k))
}

/// The reply without any `<think>…</think>` part (some servers put the
/// model's thinking in the answer, and its braces would confuse the JSON reader).
fn without_thinking(content: &str) -> &str {
    match content.rfind("</think>") {
        Some(i) => &content[i + "</think>".len()..],
        None => content,
    }
}

#[derive(Deserialize, Default)]
struct Reply {
    /// Read one by one, so one unknown step doesn't throw the whole reply away.
    #[serde(default, alias = "actions")]
    steps: Vec<Value>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    finished: bool,
}

/// Read each step on its own: the good ones, and "step 2 ("hover")" for each
/// one Kairo can't do.
fn read_steps(raw: Vec<Value>) -> (Vec<Step>, Vec<String>) {
    let mut steps = Vec::with_capacity(raw.len());
    let mut bad = Vec::new();
    for (i, v) in raw.into_iter().enumerate() {
        let kind = v["type"].as_str().unwrap_or("?").to_string();
        match serde_json::from_value::<Step>(v) {
            Ok(step) => steps.push(step),
            Err(_) => bad.push(format!("step {} (\"{kind}\")", i + 1)),
        }
    }
    (steps, bad)
}

/// Read a reply forgivingly. Models often slip on the JSON: a quote inside a
/// text that isn't escaped, a trailing comma, a line break inside a text,
/// `"finished": "true"`, or one step that isn't in a list. A slip like that
/// used to throw the whole reply away (and the task, after three of them).
fn lenient_reply(text: &str) -> std::result::Result<Reply, serde_json::Error> {
    let v: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) if e.is_syntax() || e.is_eof() => {
            serde_json::from_str(&name_missing_y(&reopen_closed_step(&repair_json(text))))
                .map_err(|_| e)?
        }
        Err(e) => return Err(e),
    };
    Ok(reply_from_value(v))
}

fn reply_from_value(v: Value) -> Reply {
    let obj = match v {
        Value::Object(o) => o,
        // A bare list of steps.
        Value::Array(steps) => {
            return Reply {
                steps,
                ..Reply::default()
            }
        }
        _ => return Reply::default(),
    };
    let steps = match obj.get("steps").or_else(|| obj.get("actions")) {
        Some(Value::Array(a)) => a.clone(),
        Some(o @ Value::Object(_)) => vec![o.clone()],
        _ => Vec::new(),
    };
    let message = match obj.get("message") {
        Some(Value::String(m)) => Some(m.clone()),
        None | Some(Value::Null) => None,
        Some(other) => Some(other.to_string()),
    };
    let finished = match obj.get("finished") {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(t)) => t.trim().eq_ignore_ascii_case("true"),
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
        _ => false,
    };
    Reply {
        steps,
        message,
        finished,
    }
}

/// Fix the JSON slips models make: a `"` inside a text that isn't followed
/// by `,` `}` `]` or `:` is part of the text (escape it), a raw line break
/// inside a text becomes `\n`, a comma right before `}` or `]` goes, and a
/// point written `(x, y)` (vision models' own habit) becomes `[x, y]`.
fn repair_json(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 16);
    let (mut in_str, mut esc) = (false, false);
    for (i, &c) in chars.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
                out.push(c);
                continue;
            }
            match c {
                '\\' => {
                    esc = true;
                    out.push(c);
                }
                '"' => {
                    let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
                    if matches!(next, None | Some(',' | '}' | ']' | ':')) {
                        in_str = false;
                        out.push(c);
                    } else {
                        out.push_str("\\\"");
                    }
                }
                '\n' => out.push_str("\\n"),
                '\r' => {}
                '\t' => out.push_str("\\t"),
                _ => out.push(c),
            }
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                out.push(c);
            }
            ',' => {
                let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
                if !matches!(next, Some('}' | ']' | ')')) {
                    out.push(c);
                }
            }
            '(' => out.push('['),
            ')' => out.push(']'),
            _ => out.push(c),
        }
    }
    out
}

/// The outline of a reply that isn't valid JSON, for the log: every text
/// becomes `"…"` and every digit `0`, so it shows which slip the model made
/// (a `(x, y)`, a missing comma) and never what it said. Short field names
/// (`"steps"`, `"at"`) are kept: they are Kairo's, not the model's words.
fn json_outline(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if out.chars().count() >= 160 {
            out.push('…');
            break;
        }
        match c {
            '"' => {
                let mut word = String::new();
                let mut esc = false;
                for c in chars.by_ref() {
                    if esc {
                        esc = false;
                    } else if c == '\\' {
                        esc = true;
                    } else if c == '"' {
                        break;
                    }
                    word.push(c);
                }
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                let key = chars.peek() == Some(&':')
                    && word.len() <= 16
                    && word.chars().all(|c| c.is_ascii_lowercase() || c == '_');
                if key {
                    out.push_str(&format!("\"{word}\""));
                } else {
                    out.push_str("\"…\"");
                }
            }
            c if c.is_ascii_digit() => out.push('0'),
            c if c.is_whitespace() => {}
            c if c.is_ascii_punctuation() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// `{"x": 10, 20}` becomes `{"x": 10, "y": 20}`: some models (Qwen3-VL)
/// leave out the second name in every point, which broke every reply.
/// A step closed one brace too early, so its last fields land in the list:
/// `[{"type":"click","at":{"x":1,"y":2}},"button":"left"]` (seen from
/// Qwen3-VL). A key straight inside a list can't be: reopen the step it
/// belongs to, and close it before the list ends.
fn reopen_closed_step(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len() + 4);
    let mut stack: Vec<char> = Vec::new();
    // Where in `out` the last object closed straight inside a list.
    let mut closed_at: Option<usize> = None;
    let (mut in_str, mut esc) = (false, false);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                closed_at = None;
            }
            '{' | '[' => {
                stack.push(c);
                closed_at = None;
            }
            '}' => {
                if stack.last() == Some(&'{') {
                    stack.pop();
                }
                closed_at = (stack.last() == Some(&'[')).then_some(out.len());
            }
            ']' => {
                if stack.last() == Some(&'{') {
                    // The reopened step ends with the list.
                    stack.pop();
                    out.push('}');
                }
                if stack.last() == Some(&'[') {
                    stack.pop();
                }
                closed_at = None;
            }
            ',' if stack.last() == Some(&'[') => {
                // Is a `"key":` next?
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                let mut is_key = false;
                if j < chars.len() && chars[j] == '"' {
                    let mut k = j + 1;
                    while k < chars.len() && chars[k] != '"' {
                        k += if chars[k] == '\\' { 2 } else { 1 };
                    }
                    k += 1;
                    while k < chars.len() && chars[k].is_whitespace() {
                        k += 1;
                    }
                    is_key = k < chars.len() && chars[k] == ':';
                }
                if let (true, Some(p)) = (is_key, closed_at) {
                    out.remove(p);
                    stack.push('{');
                }
                closed_at = None;
            }
            c if !c.is_whitespace() && c != ',' => closed_at = None,
            _ => {}
        }
        out.push(c);
        i += 1;
    }
    out.into_iter().collect()
}

fn name_missing_y(s: &str) -> String {
    let b = s.as_bytes();
    let skip_ws = |j: &mut usize| {
        while *j < b.len() && b[*j].is_ascii_whitespace() {
            *j += 1;
        }
    };
    let number = |j: &mut usize| {
        let start = *j;
        if *j < b.len() && b[*j] == b'-' {
            *j += 1;
        }
        let digits = *j;
        while *j < b.len() && (b[*j].is_ascii_digit() || b[*j] == b'.') {
            *j += 1;
        }
        *j > digits && *j > start
    };
    let mut out = String::with_capacity(s.len() + 16);
    let mut i = 0;
    while let Some(off) = s[i..].find("\"x\"") {
        let k = i + off;
        out.push_str(&s[i..k + 3]);
        i = k + 3;
        // `\"x\"` is inside a text, not a field name.
        if k > 0 && b[k - 1] == b'\\' {
            continue;
        }
        let mut j = i;
        skip_ws(&mut j);
        if j >= b.len() || b[j] != b':' {
            continue;
        }
        j += 1;
        skip_ws(&mut j);
        if !number(&mut j) {
            continue;
        }
        skip_ws(&mut j);
        if j >= b.len() || b[j] != b',' {
            continue;
        }
        j += 1;
        let comma_end = j;
        skip_ws(&mut j);
        let y = j;
        if !number(&mut j) {
            continue;
        }
        let mut end = j;
        skip_ws(&mut end);
        if end < b.len() && b[end] == b'}' {
            out.push_str(&s[i..comma_end]);
            out.push_str("\"y\":");
            out.push_str(&s[y..j]);
            i = j;
        }
    }
    out.push_str(&s[i..]);
    out
}

/// A [`Reply`] after its steps were read.
struct ReadReply {
    steps: Vec<Step>,
    message: Option<String>,
    finished: bool,
}

/// Find the first JSON object in a reply, tolerating ```json fences and chatter.
pub fn extract_json(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let bytes = text.as_bytes();
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if in_str {
            match b {
                _ if esc => esc = false,
                b'\\' => esc = true,
                b'"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[start..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Kairo's JSON action protocol, shared by every transport that has no
/// computer-use tool of its own (chat completions here, the Realtime
/// WebSocket in [`crate::realtime`]): it writes each turn's text and reads
/// the model's JSON reply back into steps.
pub(crate) struct JsonProtocol {
    /// How this model writes coordinates.
    pub space: CoordSpace,
    /// Size of the last screenshot sent (to convert grid coordinates back).
    pub shot: Option<kairo_core::geometry::Size>,
    last_steps: usize,
    retry_note: Option<String>,
}

impl JsonProtocol {
    pub fn new(space: CoordSpace) -> Self {
        Self {
            space,
            shot: None,
            last_steps: 0,
            retry_note: None,
        }
    }

    /// The system prompt for this protocol (with the coordinate rule and the computer's facts).
    pub fn system(&self, ctx: &TaskContext) -> String {
        system_prompt() + &coord_rule(self.space) + &prompt::context_text(ctx)
    }

    /// The text that goes with one observation (the screenshot is sent beside it).
    pub fn user_text(&mut self, obs: &Observation) -> String {
        let mut text = String::new();
        if !obs.outcomes.is_empty() {
            text.push_str("Results of your last steps:\n");
            for (i, o) in obs.outcomes.iter().enumerate().take(self.last_steps) {
                let r = match o {
                    StepOutcome::Done => "done".to_string(),
                    StepOutcome::Failed(e) => format!("failed: {e}"),
                    StepOutcome::Denied(r) => format!("declined by the user ({r}); do not retry"),
                    StepOutcome::Blocked(r) => format!("blocked by safety policy ({r})"),
                    StepOutcome::Skipped => "not executed (an earlier step failed)".into(),
                };
                text.push_str(&format!("{}. {r}\n", i + 1));
            }
        }
        if let Some(n) = self.retry_note.take() {
            text.push_str(&n);
            text.push('\n');
        }
        for n in &obs.notes {
            text.push_str(n);
            text.push('\n');
        }
        if let Some(img) = &obs.screenshot {
            self.shot = Some(img.size);
        }
        if let Some(p) = obs.pointer {
            let p = match (self.space, self.shot) {
                (CoordSpace::Grid1000, Some(sz)) => kairo_core::geometry::Point::new(
                    (p.x as f64 * 1000.0 / sz.width.max(1) as f64).round() as i32,
                    (p.y as f64 * 1000.0 / sz.height.max(1) as f64).round() as i32,
                ),
                _ => p,
            };
            text.push_str(&prompt::pointer_text(p));
            text.push('\n');
        }
        let elements = match (self.space, self.shot) {
            (CoordSpace::Grid1000, Some(sz)) => {
                let mut els = obs.elements.clone();
                let (fx, fy) = (
                    1000.0 / sz.width.max(1) as f64,
                    1000.0 / sz.height.max(1) as f64,
                );
                for e in &mut els {
                    e.rect = kairo_core::geometry::Rect::new(
                        (e.rect.x as f64 * fx).round() as i32,
                        (e.rect.y as f64 * fy).round() as i32,
                        (e.rect.width as f64 * fx).round() as u32,
                        (e.rect.height as f64 * fy).round() as u32,
                    );
                }
                els
            }
            _ => obs.elements.clone(),
        };
        if let Some(t) = prompt::elements_text(&elements) {
            text.push_str(&t);
        }
        match (self.space, self.shot) {
            (CoordSpace::Grid1000, _) => text.push_str(
                "Here is the current screen (use the 0–1000 grid). Reply with the JSON object.",
            ),
            (_, Some(sz)) => text.push_str(&format!(
                "Here is the current screen ({}x{} pixels). Reply with the JSON object.",
                sz.width, sz.height
            )),
            _ => text.push_str("Here is the current screen. Reply with the JSON object."),
        }
        text
    }

    /// Read the model's reply. A reply that isn't valid JSON gives an empty
    /// turn and a note asking for JSON next time.
    pub fn parse(&mut self, content: &str) -> ModelTurn {
        let turn = match extract_json(content).map(lenient_reply) {
            Some(Ok(r)) => {
                let (steps, bad) = read_steps(r.steps);
                if !bad.is_empty() {
                    // Counts and step types only: never what the reply says.
                    tracing::warn!(
                        skipped = bad.len(),
                        kept = steps.len(),
                        which = %bad.join(", "),
                        "reply had steps Kairo can't read"
                    );
                    self.retry_note = Some(format!(
                        "Kairo could not read {} of your last steps, so they were not done: {}. \
                         Use only the step types and fields described above.",
                        bad.len(),
                        bad.join(", ")
                    ));
                }
                let mut r = ReadReply {
                    steps,
                    message: r.message,
                    finished: r.finished,
                };
                if let (CoordSpace::Grid1000, Some(sz)) = (self.space, self.shot) {
                    scale_steps(
                        &mut r.steps,
                        sz.width as f64 / 1000.0,
                        sz.height as f64 / 1000.0,
                    );
                }
                ModelTurn {
                    steps: r.steps,
                    message: r.message.filter(|m| !m.is_empty()),
                    finished: r.finished,
                    warning: None,
                }
            }
            Some(Err(e)) => {
                // Where and what kind of slip: never what the reply says.
                tracing::warn!(
                    line = e.line(),
                    column = e.column(),
                    kind = ?e.classify(),
                    outline = %json_outline(extract_json(content).unwrap_or(content)),
                    "reply was not valid JSON"
                );
                self.retry_note = Some(format!("Your last reply was not valid JSON for Kairo ({e}). Reply with only the JSON object."));
                ModelTurn::default()
            }
            None => {
                tracing::warn!("reply had no JSON object");
                self.retry_note = Some(
                    "Your last reply had no JSON object. Reply with only the JSON object.".into(),
                );
                ModelTurn::default()
            }
        };
        self.last_steps = turn.steps.len();
        turn
    }
}

/// A hosted model that hasn't *started* answering in this long is usually
/// stuck in the provider's queue (free tiers do this at busy times): asking
/// again is faster than waiting. Replies stream in, and the first piece
/// normally comes within 1-10 s, even from models that think for a long time.
const NO_START: std::time::Duration = std::time::Duration::from_secs(35);

/// Once a reply has started, how long it may pause before Kairo gives up.
const STALLED: std::time::Duration = std::time::Duration::from_secs(60);

/// Why a streamed turn didn't produce a reply.
enum StreamFail {
    /// Nothing arrived in [`NO_START`]: probably stuck in a queue.
    NoStart,
    /// Anything else, as a normal error.
    Error(Error),
}

impl CompatSession {
    /// Send one model turn. Hosted servers stream the reply, so one that
    /// doesn't even start in `NO_START` is asked once more, while a reply that
    /// is coming in is never cut off. Local servers get all the time they
    /// need (a big model on a CPU can take minutes).
    async fn post_turn(&self, body: &Value) -> Result<Value> {
        if self.http.is_local() {
            return self.http.post("/chat/completions", body, &[]).await;
        }
        self.streamed_turn(body).await
    }

    /// [`Self::post_turn`] for hosted servers: streamed, with one more try
    /// when the reply doesn't start.
    async fn streamed_turn(&self, body: &Value) -> Result<Value> {
        let mut streamed = body.clone();
        streamed["stream"] = json!(true);
        streamed["stream_options"] = json!({ "include_usage": true });
        for attempt in 1..=2u32 {
            match self.stream_turn(&streamed).await {
                Ok(reply) => return Ok(reply),
                Err(StreamFail::NoStart) => tracing::warn!(
                    attempt,
                    waited_s = NO_START.as_secs(),
                    "the AI didn't start answering; asking again"
                ),
                Err(StreamFail::Error(e)) => {
                    let msg = e.to_string();
                    let refused = msg.contains("(HTTP 400)") || msg.contains("(HTTP 422)");
                    if refused && msg.to_ascii_lowercase().contains("stream") {
                        // This server can't stream: ask the plain way.
                        tracing::info!("server refused a streamed reply; asking without streaming");
                        return self.http.post("/chat/completions", body, &[]).await;
                    }
                    return Err(e);
                }
            }
        }
        Err(Error::Provider(format!(
            "The AI service didn't start answering in {} s, so it is probably busy. Try again in a moment, or pick another model in Settings.",
            NO_START.as_secs()
        )))
    }

    /// One streamed request: wait up to `NO_START` for its first piece, then
    /// read on as long as pieces keep coming.
    async fn stream_turn(&self, body: &Value) -> std::result::Result<Value, StreamFail> {
        let start = async {
            let mut resp = self.http.send("/chat/completions", body, &[]).await?;
            let sse = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.contains("event-stream"));
            let first = resp
                .chunk()
                .await
                .map_err(|e| Error::Provider(format!("the AI's reply broke off: {e}")))?;
            Ok::<_, Error>((resp, sse, first))
        };
        let (mut resp, sse, first) = match tokio::time::timeout(NO_START, start).await {
            Err(_) => return Err(StreamFail::NoStart),
            Ok(Err(e)) => return Err(StreamFail::Error(e)),
            Ok(Ok(x)) => x,
        };
        let fail = |e: Error| StreamFail::Error(e);
        if !sse {
            // The server ignored "stream" and sent one normal reply.
            let mut bytes = first.map(|b| b.to_vec()).unwrap_or_default();
            while let Some(more) = resp
                .chunk()
                .await
                .map_err(|e| fail(Error::Provider(e.to_string())))?
            {
                bytes.extend_from_slice(&more);
            }
            return serde_json::from_slice(&bytes)
                .map_err(|e| fail(Error::Provider(format!("unexpected response: {e}"))));
        }
        let mut reply = crate::sse::ChatStream::default();
        if let Some(b) = first {
            reply.feed(&b).map_err(fail)?;
        }
        while !reply.is_done() {
            match tokio::time::timeout(STALLED, resp.chunk()).await {
                Err(_) => {
                    return Err(fail(Error::Provider(format!(
                        "the AI stopped in the middle of its reply (nothing for {} s)",
                        STALLED.as_secs()
                    ))))
                }
                Ok(Err(e)) => {
                    return Err(fail(Error::Provider(format!(
                        "the AI's reply broke off: {e}"
                    ))))
                }
                Ok(Ok(None)) => break,
                Ok(Ok(Some(b))) => reply.feed(&b).map_err(fail)?,
            }
        }
        reply.finish().map_err(fail)
    }
}

#[async_trait]
impl ProviderSession for CompatSession {
    async fn step(&mut self, obs: Observation) -> Result<TurnResponse> {
        // Drop older screenshots: keep only the newest one in the history.
        for m in self.messages.iter_mut() {
            if let Some(parts) = m["content"].as_array_mut() {
                parts.retain(|p| p["type"] != "image_url");
            }
        }
        let text = self.proto.user_text(&obs);
        let mut parts = vec![json!({ "type": "text", "text": text })];
        if let Some(img) = &obs.screenshot {
            parts
                .push(json!({ "type": "image_url", "image_url": { "url": image::data_uri(img) } }));
        }
        self.messages
            .push(json!({ "role": "user", "content": parts }));

        let mut body = json!({ "model": self.model, "messages": self.messages, "temperature": 0 });
        if self.no_think {
            body["chat_template_kwargs"] = json!({ "enable_thinking": false });
        }
        let mut sent = self.post_turn(&body).await;
        if let (true, Err(e)) = (self.no_think, &sent) {
            // The server doesn't know the setting: ask again without it, and
            // don't send it again this task.
            let refused = e.to_string();
            if refused.contains("(HTTP 400)") || refused.contains("(HTTP 422)") {
                tracing::info!("server refused enable_thinking=false; sending without it");
                self.no_think = false;
                if let Some(b) = body.as_object_mut() {
                    b.remove("chat_template_kwargs");
                }
                sent = self.post_turn(&body).await;
            }
        }
        let resp = match sent {
            Ok(r) => r,
            Err(e) => {
                self.messages.pop();
                if obs.screenshot.is_some() && images_refused(&e.to_string()) {
                    return Err(text_only(&self.model));
                }
                return Err(e);
            }
        };
        let content = without_thinking(
            resp.pointer("/choices/0/message/content")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )
        .trim()
        .to_string();
        self.messages
            .push(json!({ "role": "assistant", "content": content }));

        let usage = Usage {
            input_tokens: resp
                .pointer("/usage/prompt_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            cached_input_tokens: 0,
            output_tokens: resp
                .pointer("/usage/completion_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        };
        let turn = self.proto.parse(&content);
        Ok(TurnResponse { turn, usage })
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn common_json_slips_still_give_the_steps() {
        // An unescaped quote inside a text.
        let r = lenient_reply(
            r#"{"steps":[{"type":"type","text":"Raj Shamani "Sam Altman""}],"finished":false}"#,
        )
        .unwrap();
        assert_eq!(r.steps.len(), 1);
        assert_eq!(r.steps[0]["text"], "Raj Shamani \"Sam Altman\"");
        // A trailing comma and a line break inside a text.
        let r = lenient_reply(
            "{\"steps\":[{\"type\":\"type\",\"text\":\"hi\nthere\"},],\"message\":\"\",}",
        )
        .unwrap();
        assert_eq!(r.steps[0]["text"], "hi\nthere");
        // "finished" as text, one step not in a list, message as a number.
        let r = lenient_reply(
            r#"{"steps":{"type":"key","combo":"enter"},"finished":"true","message":3}"#,
        )
        .unwrap();
        assert_eq!(r.steps.len(), 1);
        assert!(r.finished);
        assert_eq!(r.message.as_deref(), Some("3"));
        // A bare list of steps.
        let r = lenient_reply(r#"[{"type":"key","combo":"enter"}]"#).unwrap();
        assert_eq!(r.steps.len(), 1);
        // Real garbage is still an error.
        assert!(lenient_reply("{\"steps\": [ nope").is_err());
    }

    #[test]
    fn points_written_in_brackets_are_read() {
        let r = lenient_reply(
            r#"{"steps":[{"type":"click","at":(1152, 40),"button":"left","count":1}],"finished":false}"#,
        )
        .unwrap();
        let (steps, bad) = read_steps(r.steps);
        assert!(bad.is_empty());
        assert!(matches!(
            &steps[0],
            Step::Action(Action::Click { at: Some(p), .. }) if *p == Point::new(1152, 40)
        ));
        // Brackets inside a text stay as they are.
        let r = lenient_reply(r#"{"steps":[{"type":"type","text":"f(x)"}]}"#).unwrap();
        assert_eq!(r.steps[0]["text"], "f(x)");
    }

    #[test]
    fn a_point_without_its_y_name_is_read() {
        let r = lenient_reply(
            r#"{"steps":[{"type":"click","at":{"x":1152, 40}},{"type":"scroll","at":{"x": 5,6},"dx":0,"dy":3}],"finished":false}"#,
        )
        .unwrap();
        let (steps, bad) = read_steps(r.steps);
        assert!(bad.is_empty());
        assert!(matches!(
            &steps[0],
            Step::Action(Action::Click { at: Some(p), .. }) if *p == Point::new(1152, 40)
        ));
        // Whole, correct points and texts are left alone.
        assert_eq!(
            name_missing_y(r#"{"x":1,"y":2} "say \"x\": 1, 2}""#),
            r#"{"x":1,"y":2} "say \"x\": 1, 2}""#
        );
    }

    #[test]
    fn the_outline_of_a_bad_reply_hides_what_it_says() {
        let o =
            json_outline(r#"{"steps":[{"type":"type","text":"my secret 42"}],"message":"Hi" "x"}"#);
        assert_eq!(o, r#"{"steps":[{"type":"…","text":"…"}],"message":"…""…"}"#);
        assert!(!o.contains("secret") && !o.contains("42"));
        assert_eq!(json_outline(r#"{"at": (12, 3)}"#), r#"{"at":(00,0)}"#);
    }
    use super::*;
    use kairo_core::action::Action;
    use kairo_core::geometry::Point;

    #[test]
    fn thinking_models_are_told_not_to_think() {
        assert!(thinks_by_default("qwen/qwen4-35b-a3b"));
        assert!(thinks_by_default("Qwen/Qwen3-VL-30B-A3B"));
        assert!(thinks_by_default("nvidia/nemotron-3.5-super-vl-120b-a12b"));
        assert!(!thinks_by_default("gpt-4.1-mini"));
        assert!(!thinks_by_default("qwen2.5vl:7b"));
    }

    #[test]
    fn thinking_in_the_reply_is_skipped() {
        let reply = "<think>maybe {\"steps\": []} or a click?</think>\n{\"steps\":[],\"message\":\"hi\",\"finished\":true}";
        let r: Reply =
            serde_json::from_str(extract_json(without_thinking(reply)).unwrap()).unwrap();
        assert!(r.finished);
        assert_eq!(r.message.as_deref(), Some("hi"));
        assert_eq!(without_thinking("plain"), "plain");
    }

    #[test]
    fn extracts_json_from_fenced_chatty_replies() {
        let reply = "Sure! ```json\n{\"steps\":[{\"type\":\"click\",\"at\":{\"x\":5,\"y\":6}}],\"message\":\"a } in text\",\"finished\":false}\n``` hope that helps";
        let r: Reply = serde_json::from_str(extract_json(reply).unwrap()).unwrap();
        assert_eq!(r.message.as_deref(), Some("a } in text"));
        let (steps, bad) = read_steps(r.steps);
        assert!(bad.is_empty());
        assert_eq!(steps.len(), 1);
        assert!(matches!(
            steps[0],
            Step::Action(Action::Click {
                at: Some(Point { x: 5, y: 6 }),
                ..
            })
        ));
        assert!(extract_json("no json here").is_none());
    }

    #[test]
    fn accepts_actions_alias_and_overlay_steps() {
        let r: Reply = serde_json::from_str(
            r#"{"actions":[{"type":"annotate","shape":"circle","rect":{"x":1,"y":2,"width":3,"height":4}},{"type":"key","combo":"ctrl+s"}],"finished":true}"#,
        )
        .unwrap();
        assert_eq!(read_steps(r.steps).0.len(), 2);
        assert!(r.finished);
    }

    #[test]
    fn one_unreadable_step_does_not_lose_the_others() {
        let r: Reply = serde_json::from_str(
            r#"{"steps":[{"type":"hover","x":1},{"type":"key","combo":"ctrl+s"}],"finished":false}"#,
        )
        .unwrap();
        let (steps, bad) = read_steps(r.steps);
        assert_eq!(steps.len(), 1);
        assert_eq!(bad, vec!["step 1 (\"hover\")".to_string()]);
    }
}

#[cfg(test)]
mod grid_tests {
    use super::*;
    use kairo_core::action::{Action, Step};
    use kairo_core::geometry::Point;

    #[test]
    fn qwen3_vl_grid_answers_land_on_the_right_pixels() {
        // Model says "click the middle" on its 0–1000 grid; screenshot is 1280x720.
        let mut steps = vec![Step::Action(Action::Click {
            at: Some(Point::new(500, 500)),
            button: Default::default(),
            count: 1,
            modifiers: vec![],
        })];
        scale_steps(&mut steps, 1280.0 / 1000.0, 720.0 / 1000.0);
        assert!(matches!(
            steps[0],
            Step::Action(Action::Click {
                at: Some(Point { x: 640, y: 360 }),
                ..
            })
        ));
        // Treated as pixels, (500,500) would have been far off-centre: exactly the bug.
    }

    #[test]
    fn the_pointer_is_told_in_the_models_own_coordinates() {
        let obs = |space| {
            let mut p = JsonProtocol::new(space);
            p.user_text(&Observation {
                screenshot: Some(kairo_core::ports::EncodedImage {
                    mime: "image/png",
                    bytes: std::sync::Arc::from(Vec::new()),
                    size: kairo_core::geometry::Size::new(1280, 720),
                }),
                pointer: Some(Point::new(640, 180)),
                ..Default::default()
            })
        };
        assert!(obs(CoordSpace::Grid1000).contains("The mouse pointer is at (500, 250)."));
        assert!(obs(CoordSpace::Pixels).contains("The mouse pointer is at (640, 180)."));
    }

    #[test]
    fn a_step_closed_too_early_is_read() {
        let bad = r#"{"steps":[{"type":"click","at":{"x":100,"y":50}},"button":"left","count":1],"message":"","finished":false}"#;
        let fixed = reopen_closed_step(bad);
        assert_eq!(
            fixed,
            r#"{"steps":[{"type":"click","at":{"x":100,"y":50},"button":"left","count":1}],"message":"","finished":false}"#
        );
        assert!(lenient_reply(bad).is_ok());
        // Good JSON is left alone, strings included.
        let good = r#"{"steps":[{"type":"type","text":"a},\"b\":c"},{"type":"key","combo":"enter"}],"message":"x"}"#;
        assert_eq!(reopen_closed_step(good), good);
    }

    #[test]
    fn prompt_names_the_grid() {
        assert!(coord_rule(CoordSpace::Grid1000).contains("0–1000"));
        assert!(coord_rule(CoordSpace::Pixels).contains("pixels"));
    }
}

#[cfg(test)]
mod vision_tests {
    use super::name_suggests_vision;

    #[test]
    fn vision_name_hints() {
        assert!(name_suggests_vision("Qwen/Qwen3-VL-32B-Instruct"));
        assert!(name_suggests_vision("qwen2.5vl:7b"));
        assert!(name_suggests_vision("llama3.2-vision:11b"));
        assert!(!name_suggests_vision("qwen2.5:7b-instruct"));
    }
}

#[cfg(test)]
mod streaming_tests {
    use super::*;
    use crate::profile::{CoordSpace, ProviderKind, ProviderProfile};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A tiny server: each connection gets the next answer, sent in pieces
    /// with `pause` between them.
    async fn session(
        answers: Vec<Vec<String>>,
        pause: std::time::Duration,
    ) -> (CompatSession, tokio::task::JoinHandle<()>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let profile = ProviderProfile {
            base_url: Some(format!("http://{}", l.local_addr().unwrap())),
            ..ProviderProfile::preset(ProviderKind::OpenAiCompatible)
        };
        let server = tokio::spawn(async move {
            for pieces in answers {
                let (mut s, _) = l.accept().await.unwrap();
                let mut buf = [0u8; 65536];
                let _ = s.read(&mut buf).await;
                for p in pieces {
                    s.write_all(p.as_bytes()).await.unwrap();
                    s.flush().await.unwrap();
                    tokio::time::sleep(pause).await;
                }
                s.shutdown().await.unwrap();
                while matches!(s.read(&mut buf).await, Ok(1..)) {}
            }
        });
        let session = CompatSession {
            http: Http::new(&profile, None).unwrap(),
            model: "m".into(),
            no_think: false,
            proto: JsonProtocol::new(CoordSpace::Auto),
            messages: Vec::new(),
        };
        (session, server)
    }

    fn sse_head() -> String {
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n".into()
    }

    fn piece(text: &str) -> String {
        format!(
            "data: {}\n\n",
            json!({ "choices": [{ "delta": { "content": text } }] })
        )
    }

    #[tokio::test]
    async fn a_slow_but_flowing_reply_is_never_cut_off() {
        let answer = vec![
            sse_head(),
            piece("{\"steps\":"),
            piece("[]}"),
            "data: [DONE]\n\n".into(),
        ];
        let (s, server) = session(vec![answer], std::time::Duration::from_millis(300)).await;
        let r = s.streamed_turn(&json!({ "model": "m" })).await.unwrap();
        server.abort();
        assert_eq!(r["choices"][0]["message"]["content"], "{\"steps\":[]}");
    }

    #[tokio::test]
    async fn a_server_that_ignores_streaming_still_works() {
        let body = r#"{"choices":[{"message":{"content":"hi"}}]}"#;
        let answer = vec![format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )];
        let (s, server) = session(vec![answer], std::time::Duration::ZERO).await;
        let r = s.streamed_turn(&json!({ "model": "m" })).await.unwrap();
        server.abort();
        assert_eq!(r["choices"][0]["message"]["content"], "hi");
    }

    #[tokio::test]
    async fn a_server_that_refuses_streaming_is_asked_plainly() {
        let no = r#"{"error":{"message":"stream is not supported"}}"#;
        let ok = r#"{"choices":[{"message":{"content":"plain"}}]}"#;
        let answers = vec![
            vec![format!(
                "HTTP/1.1 400 Bad Request\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{no}",
                no.len()
            )],
            vec![format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{ok}",
                ok.len()
            )],
        ];
        let (s, server) = session(answers, std::time::Duration::ZERO).await;
        let r = s.streamed_turn(&json!({ "model": "m" })).await.unwrap();
        server.abort();
        assert_eq!(r["choices"][0]["message"]["content"], "plain");
    }
}

#[cfg(test)]
mod text_only_tests {
    use super::{images_refused, text_only};

    #[test]
    fn servers_refusing_images_are_recognised() {
        for m in [
            "the AI service stopped with an error while answering: Received multimodal data but multimodal processing is not enabled. Use --enable-multimodal flag to enable multimodal processing.",
            "the provider rejected the request (HTTP 400): Image input is not supported for this model",
            "the provider rejected the request (HTTP 400): this model does not support image_url content",
        ] {
            assert!(images_refused(m), "{m}");
        }
        for m in [
            "the AI service is having trouble on its side (not Kairo) (HTTP 503)",
            "the API key was rejected (HTTP 401)",
        ] {
            assert!(!images_refused(m), "{m}");
        }
    }

    #[test]
    fn the_message_names_the_model_and_what_to_pick() {
        let m = text_only("poolside/laguna-xs-2.1").to_string();
        assert!(m.contains("poolside/laguna-xs-2.1"));
        assert!(m.contains("qwen/qwen4-35b-a3b"));
    }
}
