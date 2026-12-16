//! **OpenAI-compatible** chat endpoints (Ollama, vLLM, LM Studio, OpenRouter…).
//!
//! These servers don't have a computer-use tool, so we ask the model to reply
//! with a JSON object in Kairo's own action schema:
//! `{"steps": [...], "message": "...", "finished": false}`.
//! Only the newest screenshot is kept in the history to save tokens
//! (there's no thinking to preserve here, so editing old turns is safe).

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
        let space = self.profile.coordinates.resolve(&self.profile.model);
        Ok(Box::new(CompatSession {
            http: self.http.clone(),
            model: self.profile.model.clone(),
            space,
            shot: None,
            messages: vec![
                json!({ "role": "system", "content": system_prompt() + &coord_rule(space) + &prompt::context_text(ctx) }),
                json!({ "role": "user", "content": format!("Task: {task}") }),
            ],
            last_steps: 0,
            retry_note: None,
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
        Err(Error::Provider(format!(
            "\"{}\" can't see images (it's a text-only model), so Kairo would be clicking blind. \
             Choose a vision model, for example qwen2.5vl:7b, gemma3:12b or llama3.2-vision \
             (`ollama pull qwen2.5vl:7b`), or a hosted one such as Qwen3-VL.",
            self.profile.model
        )))
    }
}

/// Tool-calling prompt plus the JSON protocol.
pub fn system_prompt() -> String {
    format!(
        "{}\n\nReply with ONLY one JSON object, no prose around it:\n\
{{\"steps\": [ ...actions... ], \"message\": \"short text for the user or empty\", \"finished\": false}}\n\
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
{{\"type\":\"annotate\",\"shape\":\"circle\",\"rect\":{{\"x\":1,\"y\":2,\"width\":30,\"height\":20}},\"label\":\"Click here\"}}\n\
Set \"finished\": true with an empty \"steps\" list when the task is done.",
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
    /// How this model writes coordinates.
    space: CoordSpace,
    /// Size of the last screenshot sent (to convert grid coordinates back).
    shot: Option<kairo_core::geometry::Size>,
    messages: Vec<Value>,
    last_steps: usize,
    retry_note: Option<String>,
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default, alias = "actions")]
    steps: Vec<Step>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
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

#[async_trait]
impl ProviderSession for CompatSession {
    async fn step(&mut self, obs: Observation) -> Result<TurnResponse> {
        // Drop older screenshots: keep only the newest one in the history.
        for m in self.messages.iter_mut() {
            if let Some(parts) = m["content"].as_array_mut() {
                parts.retain(|p| p["type"] != "image_url");
            }
        }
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
        let mut parts = vec![json!({ "type": "text", "text": text })];
        if let Some(img) = &obs.screenshot {
            parts
                .push(json!({ "type": "image_url", "image_url": { "url": image::data_uri(img) } }));
        }
        self.messages
            .push(json!({ "role": "user", "content": parts }));

        let body = json!({ "model": self.model, "messages": self.messages, "temperature": 0 });
        let resp = match self.http.post("/chat/completions", &body, &[]).await {
            Ok(r) => r,
            Err(e) => {
                self.messages.pop();
                return Err(e);
            }
        };
        let content = resp
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .unwrap_or_default()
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
        let turn = match extract_json(&content).map(serde_json::from_str::<Reply>) {
            Some(Ok(mut r)) => {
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
                self.retry_note = Some(format!("Your last reply was not valid JSON for Kairo ({e}). Reply with only the JSON object."));
                ModelTurn::default()
            }
            None => {
                self.retry_note = Some(
                    "Your last reply had no JSON object. Reply with only the JSON object.".into(),
                );
                ModelTurn::default()
            }
        };
        self.last_steps = turn.steps.len();
        Ok(TurnResponse { turn, usage })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairo_core::action::Action;
    use kairo_core::geometry::Point;

    #[test]
    fn extracts_json_from_fenced_chatty_replies() {
        let reply = "Sure! ```json\n{\"steps\":[{\"type\":\"click\",\"at\":{\"x\":5,\"y\":6}}],\"message\":\"a } in text\",\"finished\":false}\n``` hope that helps";
        let r: Reply = serde_json::from_str(extract_json(reply).unwrap()).unwrap();
        assert_eq!(r.steps.len(), 1);
        assert_eq!(r.message.as_deref(), Some("a } in text"));
        assert!(matches!(
            r.steps[0],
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
        assert_eq!(r.steps.len(), 2);
        assert!(r.finished);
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
