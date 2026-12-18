//! **OpenAI Realtime**: the "live streaming" mode (M4).
//!
//! Imagine a phone call instead of letters. Turn-by-turn providers get a new
//! letter (an HTTP request carrying the whole conversation) every step. Here
//! Kairo dials once when the task starts and keeps the line open: each step
//! only sends what is new (the latest screenshot and what happened), and the
//! reply streams back on the same line. That saves the connection set-up and
//! the re-upload of the conversation on every step, which is most of the wait
//! for short steps.
//!
//! The Realtime API has no computer-use tool, so the model writes steps in
//! Kairo's own JSON (see [`crate::compat::JsonProtocol`]). Old screenshots are
//! deleted from the server's conversation as new ones arrive, so a long task
//! doesn't pay for every picture again.
//!
//! ```text
//! start:  connect wss://…/realtime?model=… → session.update (instructions) → "Task: …"
//! step:   delete old screenshot → new screenshot + results → response.create
//!         ← response.output_text.delta … ← response.done (text + usage)
//! ```

use std::time::Duration;

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use kairo_core::budget::Usage;
use kairo_core::geometry::Size;
use kairo_core::ports::{
    ModelProvider, Observation, ProviderInfo, ProviderSession, TaskContext, TurnResponse,
};
use kairo_core::{Error, Result};
use kairo_keys::ApiKey;
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::compat::JsonProtocol;
use crate::profile::ProviderProfile;
use crate::{http, image, pricing};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Longest wait for one reply.
const TURN_TIMEOUT: Duration = Duration::from_secs(120);
/// Longest wait to connect.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// OpenAI's Realtime API, one WebSocket per task.
pub struct Realtime {
    profile: ProviderProfile,
    key: Option<ApiKey>,
}

impl Realtime {
    /// Create from a profile (its mode is `streaming`) and key.
    pub fn new(profile: ProviderProfile, key: Option<ApiKey>) -> Result<Self> {
        Ok(Self { profile, key })
    }

    async fn connect(&self) -> Result<Socket> {
        if self.profile.model.is_empty() {
            return Err(Error::Provider(
                "choose a Realtime model in Settings (for example gpt-realtime)".into(),
            ));
        }
        let url = socket_url(&self.profile.base_url(), &self.profile.model);
        let mut req = url
            .as_str()
            .into_client_request()
            .map_err(|e| Error::Provider(format!("bad Realtime address {url}: {e}")))?;
        if let Some(key) = &self.key {
            let v = HeaderValue::from_str(&format!("Bearer {}", key.expose())).map_err(|_| {
                Error::Provider("the API key has characters that can't be sent".into())
            })?;
            req.headers_mut().insert("Authorization", v);
        }
        let (ws, _) = tokio::time::timeout(CONNECT_TIMEOUT, tokio_tungstenite::connect_async(req))
            .await
            .map_err(|_| Error::Provider("the Realtime server did not answer in time".into()))?
            .map_err(explain_connect)?;
        Ok(ws)
    }
}

/// `https://api.openai.com/v1` → `wss://api.openai.com/v1/realtime?model=…`.
pub fn socket_url(base: &str, model: &str) -> String {
    let base = base.trim_end_matches('/');
    let base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base.to_string()
    };
    let model: String = model
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("{base}/realtime?model={model}")
}

fn explain_connect(e: tokio_tungstenite::tungstenite::Error) -> Error {
    use tokio_tungstenite::tungstenite::Error as W;
    match e {
        W::Http(resp) => {
            let code = resp.status().as_u16();
            Error::Provider(match code {
                401 | 403 => format!("{} (HTTP {code})", http::KEY_REJECTED),
                404 => "this model or server has no Realtime API (HTTP 404). Use \"Turn by turn\" mode, or a model such as gpt-realtime.".into(),
                429 => "too many requests or no credit left (HTTP 429)".into(),
                _ => format!("the Realtime server refused the connection (HTTP {code})"),
            })
        }
        other => Error::Provider(format!("could not reach the Realtime server: {other}")),
    }
}

async fn send(ws: &mut Socket, v: Value) -> Result<()> {
    ws.send(Message::text(v.to_string()))
        .await
        .map_err(|e| Error::Provider(format!("the Realtime connection broke: {e}")))
}

/// Wait for the next JSON event (answering pings on the way).
async fn next_event(ws: &mut Socket) -> Result<Value> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(t))) => {
                if let Ok(v) = serde_json::from_str::<Value>(t.as_str()) {
                    return Ok(v);
                }
            }
            Some(Ok(Message::Close(f))) => {
                return Err(Error::Provider(format!(
                    "the Realtime server closed the connection{}",
                    f.map(|f| format!(": {}", f.reason)).unwrap_or_default()
                )))
            }
            Some(Ok(_)) => {}
            Some(Err(e)) => {
                return Err(Error::Provider(format!(
                    "the Realtime connection broke: {e}"
                )))
            }
            None => return Err(Error::Provider("the Realtime connection ended".into())),
        }
    }
}

/// A server `error` event as a readable error.
fn server_error(ev: &Value) -> Error {
    let msg = ev
        .pointer("/error/message")
        .and_then(Value::as_str)
        .unwrap_or("unknown error");
    Error::Provider(format!("Realtime: {msg}"))
}

#[async_trait]
impl ModelProvider for Realtime {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            provider: "openai-realtime".into(),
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
        let mut ws = self.connect().await?;
        let proto = JsonProtocol::new(self.profile.coordinates.resolve(&self.profile.model));
        send(&mut ws, session_update(&proto.system(ctx))).await?;
        send(
            &mut ws,
            json!({
                "type": "conversation.item.create",
                "item": {
                    "type": "message",
                    "role": "user",
                    "content": [{ "type": "input_text", "text": format!("Task: {task}") }]
                }
            }),
        )
        .await?;
        Ok(Box::new(RealtimeSession {
            ws,
            proto,
            shots: 0,
            last_shot: None,
        }))
    }

    async fn ping(&self) -> Result<()> {
        let mut ws = self.connect().await?;
        // The server greets every new connection with `session.created`.
        let greeting = tokio::time::timeout(CONNECT_TIMEOUT, async {
            loop {
                let ev = next_event(&mut ws).await?;
                match ev["type"].as_str() {
                    Some("session.created") => return Ok(()),
                    Some("error") => return Err(server_error(&ev)),
                    _ => {}
                }
            }
        })
        .await
        .map_err(|_| Error::Provider("the Realtime server did not say hello".into()))?;
        let _ = ws.close(None).await;
        greeting
    }
}

/// Text in, text out, Kairo's instructions.
fn session_update(instructions: &str) -> Value {
    json!({
        "type": "session.update",
        "session": {
            "type": "realtime",
            "instructions": instructions,
            "output_modalities": ["text"],
        }
    })
}

struct RealtimeSession {
    ws: Socket,
    proto: JsonProtocol,
    shots: u64,
    /// Server id of the conversation item holding the newest screenshot.
    last_shot: Option<String>,
}

/// The events for one step: forget the old screenshot, add the new one,
/// ask for a reply.
fn build_step_events(
    proto: &mut JsonProtocol,
    shots: &mut u64,
    last_shot: &mut Option<String>,
    obs: &Observation,
) -> Vec<Value> {
    let mut out = Vec::new();
    let text = proto.user_text(obs);
    let mut content = vec![json!({ "type": "input_text", "text": text })];
    let mut item = json!({ "type": "message", "role": "user" });
    if let Some(img) = &obs.screenshot {
        if let Some(old) = last_shot.take() {
            out.push(json!({ "type": "conversation.item.delete", "item_id": old }));
        }
        *shots += 1;
        let id = format!("kairo_shot_{shots}");
        content.push(json!({ "type": "input_image", "image_url": image::data_uri(img) }));
        item["id"] = json!(id);
        *last_shot = Some(id);
    }
    item["content"] = json!(content);
    out.push(json!({ "type": "conversation.item.create", "item": item }));
    out.push(json!({ "type": "response.create" }));
    out
}

/// What one reply said, read from the server's events.
#[derive(Debug, Default)]
pub(crate) struct ReplyCollector {
    text: String,
    pub usage: Usage,
    done: bool,
}

impl ReplyCollector {
    /// Feed one server event. `Err` for server errors and failed replies.
    pub fn push(&mut self, ev: &Value) -> Result<()> {
        match ev["type"].as_str().unwrap_or_default() {
            // GA and beta names of the text stream.
            "response.output_text.delta" | "response.text.delta" => {
                if let Some(d) = ev["delta"].as_str() {
                    self.text.push_str(d);
                }
            }
            "response.done" => {
                let r = &ev["response"];
                let status = r["status"].as_str().unwrap_or("completed");
                if matches!(status, "failed" | "cancelled") {
                    let why = r
                        .pointer("/status_details/error/message")
                        .or_else(|| r.pointer("/status_details/reason"))
                        .and_then(Value::as_str)
                        .unwrap_or(status);
                    return Err(Error::Provider(format!("Realtime reply {status}: {why}")));
                }
                if self.text.is_empty() {
                    self.text = full_text(r);
                }
                let u = &r["usage"];
                self.usage = Usage {
                    input_tokens: u["input_tokens"].as_u64().unwrap_or(0),
                    cached_input_tokens: u
                        .pointer("/input_token_details/cached_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
                };
                self.done = true;
            }
            "error" => {
                // Deleting a screenshot the server already dropped is harmless.
                if ev.pointer("/error/code").and_then(Value::as_str) == Some("item_not_found")
                    || ev
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .is_some_and(|m| m.contains("does not exist"))
                {
                    return Ok(());
                }
                return Err(server_error(ev));
            }
            _ => {}
        }
        Ok(())
    }

    pub fn done(&self) -> bool {
        self.done
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

/// All `output_text` of a finished response.
fn full_text(response: &Value) -> String {
    let mut out = String::new();
    for item in response["output"].as_array().into_iter().flatten() {
        for c in item["content"].as_array().into_iter().flatten() {
            if let Some(t) = c["text"].as_str().or_else(|| c["transcript"].as_str()) {
                out.push_str(t);
            }
        }
    }
    out
}

#[async_trait]
impl ProviderSession for RealtimeSession {
    async fn step(&mut self, obs: Observation) -> Result<TurnResponse> {
        for ev in build_step_events(&mut self.proto, &mut self.shots, &mut self.last_shot, &obs) {
            send(&mut self.ws, ev).await?;
        }
        let mut reply = ReplyCollector::default();
        let ws = &mut self.ws;
        tokio::time::timeout(TURN_TIMEOUT, async {
            while !reply.done() {
                let ev = next_event(ws).await?;
                reply.push(&ev)?;
            }
            Ok::<_, Error>(())
        })
        .await
        .map_err(|_| Error::Provider("the Realtime model took too long to answer".into()))??;
        let turn = self.proto.parse(reply.text());
        Ok(TurnResponse {
            turn,
            usage: reply.usage,
        })
    }
}

impl Drop for RealtimeSession {
    fn drop(&mut self) {
        // Hang up politely if we can; the server also ends idle sessions.
        let _ = futures_util::FutureExt::now_or_never(self.ws.close(None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::CoordSpace;
    use kairo_core::ports::{EncodedImage, StepOutcome};
    use std::sync::Arc;

    #[test]
    fn socket_address_from_api_address() {
        assert_eq!(
            socket_url("https://api.openai.com/v1/", "gpt-realtime"),
            "wss://api.openai.com/v1/realtime?model=gpt-realtime"
        );
        assert_eq!(
            socket_url("http://localhost:8080/v1", "my model"),
            "ws://localhost:8080/v1/realtime?model=my%20model"
        );
    }

    fn img() -> EncodedImage {
        EncodedImage {
            mime: "image/png",
            bytes: Arc::from(vec![1u8, 2, 3]),
            size: Size::new(1280, 720),
        }
    }

    #[test]
    fn each_step_replaces_the_previous_screenshot() {
        let mut proto = JsonProtocol::new(CoordSpace::Pixels);
        let (mut shots, mut last) = (0u64, None);
        let first = build_step_events(
            &mut proto,
            &mut shots,
            &mut last,
            &Observation {
                screenshot: Some(img()),
                ..Default::default()
            },
        );
        assert_eq!(first.len(), 2);
        assert_eq!(first[0]["item"]["id"], "kairo_shot_1");
        assert_eq!(first[0]["item"]["content"][1]["type"], "input_image");
        assert_eq!(first[1]["type"], "response.create");

        let second = build_step_events(
            &mut proto,
            &mut shots,
            &mut last,
            &Observation {
                screenshot: Some(img()),
                outcomes: vec![StepOutcome::Done],
                ..Default::default()
            },
        );
        assert_eq!(second[0]["type"], "conversation.item.delete");
        assert_eq!(second[0]["item_id"], "kairo_shot_1");
        assert_eq!(second[1]["item"]["id"], "kairo_shot_2");
    }

    #[test]
    fn collects_streamed_text_and_usage() {
        let mut r = ReplyCollector::default();
        for ev in [
            json!({"type":"response.created"}),
            json!({"type":"response.output_text.delta","delta":"{\"steps\":[],"}),
            json!({"type":"response.output_text.delta","delta":"\"finished\":true}"}),
            json!({"type":"response.done","response":{"status":"completed","usage":{"input_tokens":900,"output_tokens":12,"input_token_details":{"cached_tokens":800}}}}),
        ] {
            r.push(&ev).unwrap();
        }
        assert!(r.done());
        assert_eq!(r.text(), "{\"steps\":[],\"finished\":true}");
        assert_eq!(r.usage.input_tokens, 900);
        assert_eq!(r.usage.cached_input_tokens, 800);
        let turn = JsonProtocol::new(CoordSpace::Pixels).parse(r.text());
        assert!(turn.finished);
    }

    #[test]
    fn text_comes_from_the_final_response_when_not_streamed() {
        let mut r = ReplyCollector::default();
        r.push(&json!({"type":"response.done","response":{"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"{\"finished\":true}"}]}]}})).unwrap();
        assert_eq!(r.text(), "{\"finished\":true}");
    }

    #[test]
    fn server_errors_stop_the_step_but_a_missing_old_screenshot_does_not() {
        let mut r = ReplyCollector::default();
        assert!(r
            .push(&json!({"type":"error","error":{"code":"item_not_found","message":"Item kairo_shot_1 does not exist"}}))
            .is_ok());
        assert!(r
            .push(&json!({"type":"error","error":{"message":"Invalid model"}}))
            .is_err());
        assert!(ReplyCollector::default()
            .push(&json!({"type":"response.done","response":{"status":"failed","status_details":{"error":{"message":"quota"}}}}))
            .is_err());
    }
}
