//! # kairo-providers
//!
//! **Translators** between Kairo and each AI provider's computer-use API.
//! Each adapter turns the provider's replies into Kairo's single action
//! schema ([`kairo_core::action`]) and turns Kairo's observations (screenshot,
//! UI elements, step outcomes) back into the provider's format.
//!
//! | Module | Provider | Mechanism |
//! |---|---|---|
//! | [`anthropic`] | Claude | `computer_toolset_20260801` member tools, batches |
//! | [`openai`] | OpenAI | Responses API `computer` tool, `actions` batches |
//! | [`compat`] | Ollama, vLLM, LM Studio, OpenRouter… | JSON in Kairo's schema |
//!
//! Kairo Cloud (`kairo_cloud`) arrives in M7. OpenAI profiles in `streaming`
//! mode use the Realtime API (`realtime`).

pub mod anthropic;
pub mod compat;
pub mod http;
pub mod image;
pub mod openai;
pub mod pricing;
pub mod profile;
pub mod prompt;
pub mod realtime;
pub mod sse;
pub mod transcribe;

use kairo_core::ports::ModelProvider;
use kairo_core::{Error, Result};
use kairo_keys::ApiKey;

pub use profile::{ProviderKind, ProviderProfile};

/// Build the provider for a profile. `key` comes from `kairo-keys`.
pub fn build(profile: ProviderProfile, key: Option<ApiKey>) -> Result<Box<dyn ModelProvider>> {
    if profile.kind.needs_key() && key.is_none() {
        return Err(Error::Provider(format!(
            "no API key saved for \"{}\". Add one in Settings.",
            profile.name
        )));
    }
    Ok(match profile.kind {
        ProviderKind::Anthropic => Box::new(anthropic::Anthropic::new(profile, key)?),
        ProviderKind::OpenAi if profile.mode == kairo_core::ports::ProviderMode::Streaming => {
            Box::new(realtime::Realtime::new(profile, key)?)
        }
        ProviderKind::OpenAi => Box::new(openai::OpenAi::new(profile, key)?),
        ProviderKind::OpenAiCompatible => Box::new(compat::Compat::new(profile, key)?),
        ProviderKind::KairoCloud => {
            return Err(Error::Unsupported(
                "Kairo Cloud arrives in milestone M7".into(),
            ));
        }
    })
}

/// Did the provider refuse the key itself (HTTP 401/403)? Anything else
/// (no network, a server error) says nothing about the key.
pub fn key_rejected(e: &Error) -> bool {
    matches!(e, Error::Provider(m) if m.starts_with(http::KEY_REJECTED))
}

/// List the models a profile's key can use ("Test connection").
pub async fn list_models(profile: &ProviderProfile, key: Option<ApiKey>) -> Result<Vec<String>> {
    http::Http::new(profile, key)?.list_models().await
}

/// Check the key works and, if a model is set, that it exists.
pub(crate) async fn check_model(http: &http::Http, model: &str) -> Result<()> {
    let models = http.list_models().await?;
    if !model.is_empty() && !models.iter().any(|m| m == model) {
        return Err(Error::Provider(format!(
            "the key works, but model \"{model}\" was not found"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_key_is_a_friendly_error() {
        let p = ProviderProfile::preset(ProviderKind::Anthropic);
        let err = build(p, None).err().unwrap();
        assert!(err.to_string().contains("no API key"));
    }

    #[test]
    fn local_servers_need_no_key() {
        let p = ProviderProfile::preset(ProviderKind::OpenAiCompatible);
        assert!(build(p, None).is_ok());
    }
}
