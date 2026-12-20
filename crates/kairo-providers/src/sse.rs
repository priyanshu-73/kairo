//! Reading a streamed chat reply (OpenAI-compatible "server-sent events").
//!
//! With `"stream": true` the server sends the reply in small pieces as it is
//! written: `data: {json}` lines, each with a bit of text in
//! `choices[0].delta.content`, then `data: [DONE]`. Streaming lets Kairo
//! tell a request stuck in the provider's queue (nothing arrives) from a
//! model that is simply thinking for a long time (pieces keep arriving).
//! [`ChatStream`] puts the pieces back together into the same shape as a
//! normal, non-streamed reply.

use kairo_core::{Error, Result};
use serde_json::{json, Value};

/// Collects a streamed reply, one network chunk at a time.
#[derive(Debug, Default)]
pub struct ChatStream {
    /// Bytes of a line that hasn't ended yet.
    partial: Vec<u8>,
    text: String,
    usage: Option<Value>,
    done: bool,
    /// At least one `data:` event arrived.
    any: bool,
}

impl ChatStream {
    /// Take the next chunk of bytes from the network.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<()> {
        self.partial.extend_from_slice(bytes);
        while let Some(end) = self.partial.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.partial.drain(..=end).collect();
            self.line(&String::from_utf8_lossy(&line))?;
        }
        Ok(())
    }

    /// Has the server said the reply is complete?
    pub fn is_done(&self) -> bool {
        self.done
    }

    fn line(&mut self, line: &str) -> Result<()> {
        let line = line.trim();
        // Blank lines end an event; lines starting with ':' are keep-alives.
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(());
        };
        let data = data.trim();
        if data == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return Ok(()); // a piece we don't understand: skip it
        };
        self.any = true;
        if let Some(e) = v.get("error") {
            let msg = e
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            return Err(Error::Provider(format!(
                "the AI service stopped with an error while answering: {msg}"
            )));
        }
        if let Some(t) = v
            .pointer("/choices/0/delta/content")
            .and_then(Value::as_str)
        {
            self.text.push_str(t);
        }
        if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
            self.usage = Some(u.clone());
        }
        Ok(())
    }

    /// The whole reply, shaped like a non-streamed one
    /// (`choices[0].message.content` and `usage`).
    pub fn finish(mut self) -> Result<Value> {
        if !self.partial.is_empty() {
            let rest = std::mem::take(&mut self.partial);
            self.line(&String::from_utf8_lossy(&rest))?;
        }
        if !self.any {
            return Err(Error::Provider(
                "the AI service sent an empty streamed reply".into(),
            ));
        }
        let mut reply = json!({
            "choices": [{ "message": { "role": "assistant", "content": self.text } }]
        });
        if let Some(u) = self.usage {
            reply["usage"] = u;
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(text: &str) -> String {
        format!(
            "data: {}\n\n",
            json!({ "choices": [{ "delta": { "content": text } }] })
        )
    }

    #[test]
    fn pieces_are_put_back_together() {
        let mut s = ChatStream::default();
        s.feed(event("{\"steps\": [").as_bytes()).unwrap();
        s.feed(event("]}").as_bytes()).unwrap();
        s.feed(
            b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3}}\n\n",
        )
        .unwrap();
        s.feed(b"data: [DONE]\n\n").unwrap();
        assert!(s.is_done());
        let r = s.finish().unwrap();
        assert_eq!(r["choices"][0]["message"]["content"], "{\"steps\": []}");
        assert_eq!(r["usage"]["completion_tokens"], 3);
    }

    #[test]
    fn a_line_split_across_chunks_and_multibyte_text_survive() {
        let whole = event("नमस्ते hello");
        let bytes = whole.as_bytes();
        let mut s = ChatStream::default();
        // Split inside a multi-byte letter.
        s.feed(&bytes[..12]).unwrap();
        s.feed(&bytes[12..]).unwrap();
        let r = s.finish().unwrap();
        assert_eq!(r["choices"][0]["message"]["content"], "नमस्ते hello");
    }

    #[test]
    fn keep_alives_thinking_and_crlf_are_ignored() {
        let mut s = ChatStream::default();
        s.feed(b": keep-alive\r\n\r\n").unwrap();
        s.feed(b"data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"hmm\"}}]}\r\n\r\n")
            .unwrap();
        s.feed(event("ok").replace('\n', "\r\n").as_bytes())
            .unwrap();
        let r = s.finish().unwrap();
        assert_eq!(r["choices"][0]["message"]["content"], "ok");
    }

    #[test]
    fn an_error_in_the_stream_is_reported() {
        let mut s = ChatStream::default();
        let e = s
            .feed(b"data: {\"error\":{\"message\":\"overloaded\"}}\n\n")
            .unwrap_err();
        assert!(e.to_string().contains("overloaded"));
    }

    #[test]
    fn nothing_useful_is_an_error() {
        let mut s = ChatStream::default();
        s.feed(b": just a keep-alive\n\n").unwrap();
        assert!(s.finish().is_err());
    }
}
