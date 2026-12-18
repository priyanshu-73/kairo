//! **Speech to text**: turn a recording of your voice into words.
//!
//! Imagine handing a tape to a typist and getting the page back. The typist
//! is any server that speaks OpenAI's `/audio/transcriptions` API: OpenAI
//! itself, Groq, or a Whisper server on your own machine (for example
//! Speaches or faster-whisper-server). Google Gemini has no such endpoint,
//! so for Gemini the recording goes to its chat endpoint as audio with
//! "write down what was said". The recording goes there in memory and is
//! never saved to disk.

use kairo_core::{Error, Result};
use kairo_keys::ApiKey;

use crate::http::Http;
use crate::profile::{ProviderKind, ProviderProfile};

/// The model used when the user didn't choose one.
pub fn default_model(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::OpenAi => "gpt-4o-mini-transcribe",
        _ => "whisper-1",
    }
}

/// Can this kind of profile turn speech into text?
pub fn can_transcribe(kind: ProviderKind) -> bool {
    matches!(kind, ProviderKind::OpenAi | ProviderKind::OpenAiCompatible)
}

/// Is this model id a speech-to-text model? Servers list every model they
/// have in one list; only these can turn a recording into words: OpenAI's
/// `whisper-1` and `gpt-4o(-mini)-transcribe`, Groq's `whisper-large-v3`,
/// Speaches' `Systran/faster-whisper-small`, NVIDIA's Parakeet and Canary,
/// Alibaba's SenseVoice.
pub fn is_speech_model(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    [
        "whisper",
        "transcribe",
        "parakeet",
        "canary",
        "sensevoice",
        "speech-to-text",
    ]
    .iter()
    .any(|w| id.contains(w))
}

/// The speech-to-text models this profile's key can use: its model list,
/// keeping only [`is_speech_model`] ones. Empty when the server has none.
/// Cloud voice offers exactly these, so Kairo never asks a server for a model
/// it doesn't have.
pub async fn speech_models(profile: &ProviderProfile, key: Option<ApiKey>) -> Result<Vec<String>> {
    if !can_transcribe(profile.kind) {
        return Ok(Vec::new());
    }
    let mut models: Vec<String> = Http::new(profile, key)?
        .list_models()
        .await?
        .into_iter()
        .filter(|m| is_speech_model(m))
        .collect();
    models.sort();
    models.dedup();
    Ok(models)
}

/// Send a WAV recording, get the words back. `language` is an optional
/// ISO-639-1 hint such as "en" or "hi".
pub async fn transcribe(
    profile: &ProviderProfile,
    key: Option<ApiKey>,
    model: &str,
    language: Option<&str>,
    wav: Vec<u8>,
) -> Result<String> {
    if !can_transcribe(profile.kind) {
        return Err(Error::Provider(
            "this provider can't turn speech into text; choose an OpenAI or OpenAI-compatible profile for voice"
                .into(),
        ));
    }
    let model = if model.trim().is_empty() {
        default_model(profile.kind)
    } else {
        model.trim()
    };
    let http = Http::new(profile, key)?;
    if http.is_gemini() {
        return transcribe_by_chat(&http, model, language, &wav).await;
    }
    let (content_type, body) = multipart(model, language, wav);
    let v = http
        .post_bytes("/audio/transcriptions", &content_type, body)
        .await
        .map_err(|e| match e {
            Error::Provider(m) if m.contains("(HTTP 404)") => Error::Provider(format!(
                "{m}. This server may not offer speech to text (/audio/transcriptions); choose \"On this PC\" in Settings → Voice"
            )),
            e => e,
        })?;
    let text = v
        .get("text")
        .and_then(|t| t.as_str())
        .ok_or_else(|| Error::Provider("the speech-to-text reply had no text".into()))?;
    Ok(text.trim().to_string())
}

/// Gemini's OpenAI-compatible API has no `/audio/transcriptions`, but its
/// chat endpoint accepts audio (`input_audio`). Hand it the recording with
/// an instruction to write down exactly what was said.
async fn transcribe_by_chat(
    http: &Http,
    model: &str,
    language: Option<&str>,
    wav: &[u8],
) -> Result<String> {
    let body = chat_body(model, language, wav);
    let v = http.post("/chat/completions", &body, &[]).await?;
    // No content means nothing was said (silence), not an error.
    Ok(v.pointer("/choices/0/message/content")
        .and_then(|t| t.as_str())
        .unwrap_or_default()
        .trim()
        .to_string())
}

fn chat_body(model: &str, language: Option<&str>, wav: &[u8]) -> serde_json::Value {
    use base64::engine::general_purpose::STANDARD as B64;
    use base64::Engine as _;
    let mut instruction = String::from(
        "Transcribe this recording verbatim. Reply with only the words spoken, \
         no quotes, labels or commentary. If nothing is said, reply with nothing.",
    );
    if let Some(l) = language.map(str::trim).filter(|l| !l.is_empty()) {
        instruction.push_str(&format!(" The speaker uses: {l}."));
    }
    serde_json::json!({
        "model": model,
        "temperature": 0,
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": instruction },
                { "type": "input_audio", "input_audio": { "data": B64.encode(wav), "format": "wav" } }
            ]
        }]
    })
}

/// Build a `multipart/form-data` body: `model`, optional `language`, then the file.
fn multipart(model: &str, language: Option<&str>, wav: Vec<u8>) -> (String, Vec<u8>) {
    let boundary = format!("kairo-{:016x}", boundary_seed(&wav));
    let mut b = Vec::with_capacity(wav.len() + 512);
    let mut field = |name: &str, value: &str| {
        b.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    };
    field("model", model);
    field("response_format", "json");
    if let Some(l) = language.map(str::trim).filter(|l| !l.is_empty()) {
        field("language", l);
    }
    b.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    b.extend_from_slice(&wav);
    b.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), b)
}

/// A boundary that won't appear in the audio: derived from its bytes and the clock.
fn boundary_seed(data: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    data.len().hash(&mut h);
    data.iter().take(4096).for_each(|b| b.hash(&mut h));
    std::time::SystemTime::now().hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipart_has_fields_and_file() {
        let (ct, body) = multipart("whisper-1", Some("en"), b"RIFFdata".to_vec());
        let boundary = ct.split("boundary=").nth(1).unwrap();
        let s = String::from_utf8_lossy(&body);
        assert!(s.starts_with(&format!("--{boundary}\r\n")));
        assert!(s.contains("name=\"model\"\r\n\r\nwhisper-1\r\n"));
        assert!(s.contains("name=\"language\"\r\n\r\nen\r\n"));
        assert!(
            s.contains("filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFFdata\r\n")
        );
        assert!(s.ends_with(&format!("--{boundary}--\r\n")));
    }

    #[test]
    fn empty_language_is_left_out() {
        let (_, body) = multipart("m", Some(" "), vec![]);
        assert!(!String::from_utf8_lossy(&body).contains("language"));
    }

    #[test]
    fn only_speech_models_are_offered_for_cloud_voice() {
        for m in [
            "whisper-1",
            "gpt-4o-transcribe",
            "gpt-4o-mini-transcribe",
            "whisper-large-v3-turbo",
            "Systran/faster-whisper-small",
            "nvidia/parakeet-tdt-0.6b-v2",
        ] {
            assert!(is_speech_model(m), "{m}");
        }
        for m in [
            "gpt-4o",
            "gpt-4o-mini-tts",
            "Qwen3-VL-32B-Instruct",
            "claude-opus-5-5",
            "text-embedding-3-small",
        ] {
            assert!(!is_speech_model(m), "{m}");
        }
    }

    #[test]
    fn gemini_transcription_goes_through_chat_with_audio() {
        let b = super::chat_body("models/gemini-3.5-transcribe", Some("en, hi"), b"RIFF");
        assert_eq!(b["model"], "models/gemini-3.5-transcribe");
        let parts = &b["messages"][0]["content"];
        assert!(parts[0]["text"].as_str().unwrap().contains("en, hi"));
        assert_eq!(parts[1]["type"], "input_audio");
        assert_eq!(parts[1]["input_audio"]["format"], "wav");
        assert_eq!(parts[1]["input_audio"]["data"], "UklGRg==");
    }

    #[test]
    fn only_openai_style_profiles_transcribe() {
        assert!(can_transcribe(ProviderKind::OpenAi));
        assert!(can_transcribe(ProviderKind::OpenAiCompatible));
        assert!(!can_transcribe(ProviderKind::Anthropic));
    }
}
