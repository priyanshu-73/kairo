//! Shared HTTP plumbing: one client with sane timeouts, auth headers per
//! provider, friendly error messages, and the "Test connection" call.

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
    pub async fn post(&self, path: &str, body: &Value, extra: &[(&str, String)]) -> Result<Value> {
        let url = self.url(path);
        let mut req = self.authed(self.client.post(&url)).json(body);
        for (k, v) in extra {
            req = req.header(*k, v);
        }
        let resp = req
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
        let mut ids: Vec<String> = list.data.into_iter().map(|m| m.id).collect();
        ids.sort();
        Ok(ids)
    }
}

/// Turn an HTTP error into a sentence a person can act on.
pub fn explain(status: u16, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("message"))
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();
    let hint = match status {
        400 => "the provider rejected the request",
        401 | 403 => "the API key was rejected",
        404 => "not found: check the base URL and model name",
        413 => "the request was too large (screenshot too big?)",
        429 => "rate limited or out of credit; try again in a moment",
        500..=599 => "the provider had a problem; try again",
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
    fn explains_errors_with_provider_detail() {
        let m = explain(
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
        );
        assert_eq!(m, "the API key was rejected (HTTP 401): invalid x-api-key");
        assert_eq!(
            explain(500, "oops"),
            "the provider had a problem; try again (HTTP 500)"
        );
    }
}
