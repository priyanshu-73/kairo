//! Shared HTTP plumbing: one client with sane timeouts, auth headers per
//! provider, friendly error messages, and the "Test connection" call.

use std::time::Duration;

use kairo_core::{Error, Result};
use kairo_keys::ApiKey;
use serde::Deserialize;
use serde_json::Value;

use crate::profile::{ProviderKind, ProviderProfile};

/// `anthropic-version` header value.
pub const ANTHROPIC_VERSION: &str = "2023-06-01";

/// A configured HTTP client for one profile.
#[derive(Clone)]
pub struct Http {
    client: reqwest::Client,
    kind: ProviderKind,
    base: String,
    key: Option<ApiKey>,
}

impl Http {
    /// Build a client. Long timeout: one model turn can take a while.
    pub fn new(profile: &ProviderProfile, key: Option<ApiKey>) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("kairo/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|e| Error::Provider(e.to_string()))?;
        Ok(Self {
            client,
            kind: profile.kind,
            base: profile.base_url(),
            key,
        })
    }

    /// Is the server on this computer or the local network (Ollama, LM
    /// Studio, a GPU box)? Those can be slow but don't queue requests.
    pub fn is_local(&self) -> bool {
        is_local_url(&self.base)
    }

    /// `{base}{path}`.
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    fn authed(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let Some(key) = &self.key else { return req };
        match self.kind {
            ProviderKind::Anthropic => req
                .header("x-api-key", key.expose())
                .header("anthropic-version", ANTHROPIC_VERSION),
            _ => req.bearer_auth(key.expose()),
        }
    }

    /// Is this Google's Gemini API (its OpenAI-compatible endpoint)? Gemini
    /// differs in a few places: no `/audio/transcriptions`, and its model
    /// list includes Live-only models that plain requests can't use.
    pub fn is_gemini(&self) -> bool {
        self.base.contains("generativelanguage.googleapis.com")
    }

    /// The server root: the base URL without a trailing `/v1` (Ollama's native API lives there).
    pub fn root(&self) -> String {
        self.base
            .trim_end_matches('/')
            .trim_end_matches("/v1")
            .to_string()
    }

    /// POST JSON to an absolute URL with this client's auth; `None` on any failure.
    pub async fn try_post_url(&self, url: &str, body: &Value) -> Option<Value> {
        let resp = self
            .authed(self.client.post(url))
            .json(body)
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json().await.ok()
    }

    /// POST JSON, return JSON. `extra` adds headers (e.g. `anthropic-beta`).
    /// A short hiccup (a busy or restarting server, a failed connection) is
    /// tried again, so it doesn't end the whole task.
    pub async fn post(&self, path: &str, body: &Value, extra: &[(&str, String)]) -> Result<Value> {
        let resp = self.send(path, body, extra).await?;
        let text = resp
            .text()
            .await
            .map_err(|e| Error::Provider(e.to_string()))?;
        serde_json::from_str(&text)
            .map_err(|e| Error::Provider(format!("unexpected response: {e}")))
    }

    /// POST JSON and return the successful response before reading its
    /// body (for streamed replies). Hiccups are tried again as in [`Self::post`];
    /// a failure becomes a sentence a person can act on.
    pub async fn send(
        &self,
        path: &str,
        body: &Value,
        extra: &[(&str, String)],
    ) -> Result<reqwest::Response> {
        let url = self.url(path);
        let mut waits = RETRY_WAITS.iter();
        let resp = loop {
            let mut req = self.authed(self.client.post(&url)).json(body);
            for (k, v) in extra {
                req = req.header(*k, v);
            }
            let sent = req.send().await;
            let (retry, asked) = match &sent {
                Ok(r) => (is_hiccup(r.status().as_u16()), retry_after(r.headers())),
                Err(e) => (e.is_connect(), None),
            };
            match waits.next() {
                // A server that asks for a long wait won't be ready in time.
                Some(wait) if retry && asked.is_none_or(|a| a <= MAX_RETRY_WAIT) => {
                    let wait = asked.unwrap_or(*wait).max(*wait);
                    tracing::info!(
                        status = sent.as_ref().map_or(0, |r| r.status().as_u16()),
                        wait_ms = wait.as_millis() as u64,
                        "the AI service had a hiccup: trying again"
                    );
                    tokio::time::sleep(wait).await;
                }
                _ => {
                    break sent
                        .map_err(|e| Error::Provider(format!("could not reach {url}: {e}")))?
                }
            }
        };
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let text = resp
            .text()
            .await
            .map_err(|e| Error::Provider(e.to_string()))?;
        let model = body.get("model").and_then(Value::as_str);
        Err(Error::Provider(match (status.as_u16(), model) {
            (404, Some(model)) => model_not_found(model, &text),
            (code, _) => explain(code, &text),
        }))
    }

    /// POST a raw body (e.g. multipart audio), return JSON.
    pub async fn post_bytes(&self, path: &str, content_type: &str, body: Vec<u8>) -> Result<Value> {
        let url = self.url(path);
        let resp = self
            .authed(self.client.post(&url))
            .header("content-type", content_type)
            .body(body)
            .timeout(std::time::Duration::from_secs(60))
            .send()
            .await
            .map_err(|e| Error::Provider(format!("could not reach {url}: {e}")))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| Error::Provider(e.to_string()))?;
        if !status.is_success() {
            return Err(Error::Provider(explain(status.as_u16(), &text)));
        }
        serde_json::from_str(&text)
            .map_err(|e| Error::Provider(format!("unexpected response: {e}")))
    }

    /// List model ids the key can use (`GET {base}/models`). Spends no tokens.
    pub async fn list_models(&self) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct List {
            data: Vec<Entry>,
        }
        #[derive(Deserialize)]
        struct Entry {
            id: String,
            /// Some servers (NVIDIA) say which APIs a model answers.
            #[serde(default)]
            supported_endpoints: Option<Vec<String>>,
        }
        let url = self.url("/models");
        let resp = self
            .authed(self.client.get(&url))
            .send()
            .await
            .map_err(|e| Error::Provider(format!("could not reach {url}: {e}")))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| Error::Provider(e.to_string()))?;
        if !status.is_success() {
            return Err(Error::Provider(explain(status.as_u16(), &text)));
        }
        let list: List = serde_json::from_str(&text)
            .map_err(|e| Error::Provider(format!("unexpected /models response: {e}")))?;
        let mut ids: Vec<String> = list
            .data
            .into_iter()
            .filter(|m| {
                m.supported_endpoints
                    .as_ref()
                    .is_none_or(|e| e.iter().any(|e| e.contains("chat/completions")))
            })
            .map(|m| m.id)
            .filter(|id| can_chat(id))
            .collect();
        if self.is_gemini() {
            ids = self.keep_gemini_callable(ids).await;
        }
        ids.sort();
        Ok(ids)
    }

    /// Gemini lists every model, including Live-only ones (such as
    /// `gemini-4-live`) that answer plain requests with HTTP 400. Ask
    /// Gemini's native model list which ones take ordinary calls
    /// (`generateContent`) and keep only those. If that list can't be read,
    /// drop the ids that look Live-only instead.
    async fn keep_gemini_callable(&self, ids: Vec<String>) -> Vec<String> {
        match self.gemini_callable_models().await {
            Some(ok) => ids
                .into_iter()
                .filter(|id| ok.contains(&gemini_model_name(id)))
                .collect(),
            None => ids.into_iter().filter(|id| !looks_live_only(id)).collect(),
        }
    }

    /// Names (`models/…`) of the Gemini models that support `generateContent`.
    async fn gemini_callable_models(&self) -> Option<std::collections::HashSet<String>> {
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            models: Vec<Model>,
            #[serde(default, rename = "nextPageToken")]
            next: Option<String>,
        }
        #[derive(Deserialize)]
        struct Model {
            name: String,
            #[serde(default, rename = "supportedGenerationMethods")]
            methods: Vec<String>,
        }
        let key = self.key.as_ref()?;
        // `…/v1beta/openai` → `…/v1beta/models`.
        let native = format!(
            "{}/models",
            self.base.trim_end_matches('/').trim_end_matches("/openai")
        );
        let mut out = std::collections::HashSet::new();
        let mut token: Option<String> = None;
        for _ in 0..10 {
            let mut req = self
                .client
                .get(&native)
                .header("x-goog-api-key", key.expose())
                .query(&[("pageSize", "1000")])
                .timeout(std::time::Duration::from_secs(15));
            if let Some(t) = &token {
                req = req.query(&[("pageToken", t.as_str())]);
            }
            let resp = req.send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let page: Page = resp.json().await.ok()?;
            out.extend(
                page.models
                    .into_iter()
                    .filter(|m| m.methods.iter().any(|x| x == "generateContent"))
                    .map(|m| m.name),
            );
            match page.next.filter(|t| !t.is_empty()) {
                Some(t) => token = Some(t),
                None => return Some(out),
            }
        }
        Some(out)
    }
}

/// `gemini-pro-latest` and `models/gemini-pro-latest` are the same model.
fn gemini_model_name(id: &str) -> String {
    if id.starts_with("models/") {
        id.to_string()
    } else {
        format!("models/{id}")
    }
}

/// Gemini's Live-only models carry `live` as a word in their id
/// (`gemini-4-live`, `gemini-transcribe-live-1`, `…-native-audio-…`).
fn looks_live_only(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    id.contains("native-audio") || id.split(['-', '/', '.']).any(|w| w == "live")
}

/// Waits before the second and third try.
const RETRY_WAITS: [Duration; 2] = [Duration::from_millis(700), Duration::from_millis(2500)];
/// The longest wait a server may ask for before Kairo gives up instead.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(8);

/// Errors that often pass by themselves: rate limits, bad gateway,
/// unavailable, gateway timeout, and Anthropic's "overloaded" (529).
fn is_hiccup(status: u16) -> bool {
    matches!(status, 429 | 502 | 503 | 504 | 529)
}

/// The server's `Retry-After` in seconds, if it sent one.
fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let secs: f64 = headers.get("retry-after")?.to_str().ok()?.parse().ok()?;
    Duration::try_from_secs_f64(secs).ok()
}

/// How every "bad key" error starts (HTTP 401 or 403), so callers can tell a
/// refused key from a network problem: see [`crate::key_rejected`].
pub const KEY_REJECTED: &str = "the API key was rejected";

/// Model kinds that can't hold a conversation, so they're no use to Kairo:
/// search embeddings, rerankers, safety and PII filters, image matchers,
/// speech, translation and image generation. Providers list them next to
/// the chat models.
const NOT_CHAT: &[&str] = &[
    "embed",
    "rerank",
    "retriever",
    "nemoguard",
    "safety-guard",
    "guardrail",
    "-pii",
    "nvclip",
    "detector",
    "translate",
    "whisper",
    "tts",
    "dall-e",
    "moderation",
    "transcribe",
    "image-gen",
];

/// Can this model id chat? Judged by its name, for servers that don't say.
pub fn can_chat(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    !NOT_CHAT.iter().any(|k| id.contains(k))
}

/// HTTP 404 for a request that named a model. The base URL answered, so
/// the model is the problem far more often than the address.
fn model_not_found(model: &str, body: &str) -> String {
    let detail = explain(404, body);
    let detail = detail
        .split_once("): ")
        .map(|(_, d)| format!(" The server said: {d}"))
        .unwrap_or_default();
    format!(
        "this server doesn't offer the model \"{model}\" to your key, or it can't chat \
         (HTTP 404). Pick another model in Settings; if none work, check the base URL.{detail}"
    )
}

/// Turn an HTTP error into a sentence a person can act on.
pub fn explain(status: u16, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        // Gemini wraps its error in a one-item array: `[{"error": {…}}]`.
        .map(|v| match v {
            Value::Array(mut a) if !a.is_empty() => a.swap_remove(0),
            v => v,
        })
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("message"))
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();
    let hint = match status {
        400 => "the provider rejected the request",
        401 | 403 => KEY_REJECTED,
        404 => "not found: check the base URL and model name",
        413 => "the request was too large (screenshot too big?)",
        429 => "rate limited or out of credit; try again in a moment",
        500..=599 => "the AI service is having trouble on its side (not Kairo); try again in a few minutes or pick another model",
        _ => "unexpected response",
    };
    if detail.is_empty() {
        format!("{hint} (HTTP {status})")
    } else {
        format!("{hint} (HTTP {status}): {detail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_that_cannot_chat_are_recognised() {
        for id in [
            "nvidia/nv-embedqa-mistral-7b-v2",
            "nvidia/llama-3.1-nemotron-safety-guard-8b-v3",
            "nvidia/llama-3.1-nemoguard-8b-topic-control",
            "fastino/gliner2-pii",
            "nvidia/nvclip",
            "text-embedding-3-small",
            "whisper-1",
        ] {
            assert!(!can_chat(id), "{id}");
        }
        for id in [
            "qwen/qwen4-35b-a3b",
            "google/gemma-3-12b-it",
            "gpt-5",
            "claude-opus-5-5",
        ] {
            assert!(can_chat(id), "{id}");
        }
    }

    #[test]
    fn a_missing_model_is_named() {
        let m = model_not_found(
            "google/gemma-3-12b-it",
            r#"{"message":"Function not found"}"#,
        );
        assert!(m.contains("\"google/gemma-3-12b-it\""), "{m}");
        assert!(m.contains("Function not found"), "{m}");
    }

    #[test]
    fn explains_errors_with_provider_detail() {
        let m = explain(
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
        );
        assert_eq!(m, "the API key was rejected (HTTP 401): invalid x-api-key");
        assert_eq!(
            explain(500, "oops"),
            "the AI service is having trouble on its side (not Kairo); try again in a few minutes or pick another model (HTTP 500)"
        );
    }

    /// Posts to a tiny server that answers each connection with the next status.
    async fn post_to(answers: &'static [&'static str]) -> Result<Value> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let profile = ProviderProfile {
            base_url: Some(format!("http://{}", l.local_addr().unwrap())),
            ..ProviderProfile::preset(ProviderKind::OpenAiCompatible)
        };
        let server = tokio::spawn(async move {
            for a in answers {
                let (mut s, _) = l.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                let head =
                    format!("HTTP/1.1 {a}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}");
                s.write_all(head.as_bytes()).await.unwrap();
                // Closing with unread data can reset the connection, so read
                // until the client hangs up.
                s.shutdown().await.unwrap();
                while matches!(s.read(&mut buf).await, Ok(1..)) {}
            }
        });
        let http = Http::new(&profile, None).unwrap();
        let r = http.post("/x", &serde_json::json!({}), &[]).await;
        server.abort();
        r
    }

    #[tokio::test]
    async fn a_hiccup_is_tried_again_but_a_bad_request_is_not() {
        let r = post_to(&["503 Unavailable", "200 OK"]).await;
        assert!(r.is_ok(), "{r:?}");
        let r = post_to(&["400 Bad Request", "200 OK"]).await;
        assert!(r.is_err());
        // Asked to wait a minute: say so now instead of hanging.
        let r = post_to(&["429 Slow\r\nretry-after: 60", "200 OK"]).await;
        assert!(r.is_err());
    }

    #[test]
    fn explains_gemini_array_errors() {
        let m = explain(
            400,
            r#"[{"error":{"code":400,"message":"models/gemini-4-live only supports real-time bidirectional streaming via WebSocket (bidiGenerateContent).","status":"INVALID_ARGUMENT"}}]"#,
        );
        assert_eq!(
            m,
            "the provider rejected the request (HTTP 400): models/gemini-4-live only supports real-time bidirectional streaming via WebSocket (bidiGenerateContent)."
        );
    }

    #[test]
    fn spots_gemini_live_only_ids() {
        for id in [
            "models/gemini-4-live",
            "models/gemini-3.5-transcribe-live",
            "models/gemini-transcribe-live-1",
            "gemini-2.5-flash-native-audio-preview",
        ] {
            assert!(looks_live_only(id), "{id}");
        }
        for id in [
            "models/gemini-pro-latest",
            "models/gemini-3.5-transcribe",
            "models/gemini-4-hydrogen",
            "olive-7b",
        ] {
            assert!(!looks_live_only(id), "{id}");
        }
        assert_eq!(
            gemini_model_name("gemini-pro-latest"),
            "models/gemini-pro-latest"
        );
        assert_eq!(gemini_model_name("models/x"), "models/x");
    }
}

/// Does this server address point at this computer or the local network?
pub(crate) fn is_local_url(base: &str) -> bool {
    let rest = base.split("://").nth(1).unwrap_or(base);
    if rest.starts_with("[::1]") {
        return true;
    }
    let host = rest.split(['/', ':']).next().unwrap_or("").to_lowercase();
    let private_172 = host.starts_with("172.")
        && host
            .split('.')
            .nth(1)
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (16..=31).contains(&n));
    host == "localhost"
        || host.ends_with(".local")
        || host.starts_with("127.")
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || private_172
}

#[cfg(test)]
mod local_tests {
    use super::is_local_url;

    #[test]
    fn local_servers_are_known_by_their_address() {
        assert!(is_local_url("http://localhost:11434/v1"));
        assert!(is_local_url("http://127.0.0.1:1234/v1"));
        assert!(is_local_url("http://192.168.1.20:8000/v1"));
        assert!(is_local_url("http://172.20.0.5:8000/v1"));
        assert!(is_local_url("http://gpu-box.local:8000/v1"));
        assert!(is_local_url("http://[::1]:8000/v1"));
        assert!(!is_local_url("https://integrate.api.nvidia.com/v1"));
        assert!(!is_local_url("https://api.172.example.com/v1"));
        assert!(!is_local_url("http://172.40.0.1/v1"));
    }
}
