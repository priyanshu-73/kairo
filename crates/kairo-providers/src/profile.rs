//! Provider **profiles**: what the user picks in Settings. Saved as JSON in
//! the settings file. The API key isn't part of the profile: it lives in the OS keyring
//! under the profile's `id`.

use kairo_core::budget::Pricing;
use kairo_core::geometry::Size;
use kairo_core::ports::ProviderMode;
use serde::{Deserialize, Serialize};

/// Which API family a profile talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// api.openai.com: Responses computer-use tool, or the Realtime API.
    OpenAi,
    /// api.anthropic.com: Claude with the computer-use tool.
    Anthropic,
    /// Anything that speaks the OpenAI Chat Completions format: Ollama, vLLM, LM Studio, OpenRouter…
    OpenAiCompatible,
    /// Kairo Cloud (paid): no key of your own needed, sign in instead.
    KairoCloud,
}

impl ProviderKind {
    /// Default API address.
    pub fn default_base_url(self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "https://api.openai.com/v1",
            ProviderKind::Anthropic => "https://api.anthropic.com/v1",
            ProviderKind::OpenAiCompatible => "http://localhost:11434/v1",
            ProviderKind::KairoCloud => "https://api.kairo.dev/v1",
        }
    }

    /// Does this kind need an API key? (Local servers often don't. Kairo Cloud uses sign-in instead.)
    pub fn needs_key(self) -> bool {
        matches!(self, ProviderKind::OpenAi | ProviderKind::Anthropic)
    }

    /// Modes this kind can run in.
    pub fn supported_modes(self) -> &'static [ProviderMode] {
        match self {
            ProviderKind::OpenAi | ProviderKind::KairoCloud => {
                &[ProviderMode::Turn, ProviderMode::Streaming]
            }
            ProviderKind::Anthropic | ProviderKind::OpenAiCompatible => &[ProviderMode::Turn],
        }
    }
}

/// How a model writes screen positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoordSpace {
    /// Decide from the model name (Qwen3-VL and Gemini → grid, others → pixels).
    #[default]
    Auto,
    /// Pixels of the screenshot it was sent.
    Pixels,
    /// A 0–1000 grid over the screenshot (Qwen3-VL's and Gemini's native format).
    Grid1000,
}

impl CoordSpace {
    /// Resolve `Auto` for a model.
    pub fn resolve(self, model: &str) -> CoordSpace {
        match self {
            CoordSpace::Auto => {
                let m = model.to_ascii_lowercase().replace(['_', ' '], "-");
                // Both are trained to point on a 0–1000 grid; asked for
                // pixels they land noticeably off.
                if m.contains("qwen3-vl")
                    || m.contains("qwen3vl")
                    || m.contains("qwen3.5-vl")
                    || m.contains("gemini")
                {
                    CoordSpace::Grid1000
                } else {
                    CoordSpace::Pixels
                }
            }
            other => other,
        }
    }
}

/// One saved provider configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderProfile {
    /// Stable id (also the keyring entry name).
    pub id: String,
    /// Name shown in the UI ("My Claude", "Local Qwen").
    pub name: String,
    /// API family.
    pub kind: ProviderKind,
    /// Override the API address (needed for OpenAI-compatible servers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// Model id, exactly as the provider names it. Use "Test connection" to list them.
    pub model: String,
    /// Turn or streaming.
    pub mode: ProviderMode,
    /// Largest screenshot to send. Smaller is faster and cheaper; too small hurts accuracy.
    pub max_image: Size,
    /// Stop a session after spending this much, in US dollars.
    pub session_budget_usd: f64,
    /// How the model writes coordinates (local/compatible models only).
    #[serde(default)]
    pub coordinates: CoordSpace,
    /// Prices for the budget, when Kairo doesn't know this model's prices
    /// (micro-USD per million tokens). `None` = use Kairo's built-in table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<Pricing>,
}

impl ProviderProfile {
    /// A sensible starting profile for a provider kind. Anthropic starts on
    /// Claude Opus 5.5; for the others the user picks from the live model
    /// list ("Test connection"), because their model names change often.
    pub fn preset(kind: ProviderKind) -> Self {
        let (id, name) = match kind {
            ProviderKind::OpenAi => ("openai", "OpenAI"),
            ProviderKind::Anthropic => ("anthropic", "Anthropic"),
            ProviderKind::OpenAiCompatible => ("local", "Local / OpenAI-compatible"),
            ProviderKind::KairoCloud => ("kairo-cloud", "Kairo Cloud"),
        };
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            base_url: None,
            model: match kind {
                ProviderKind::Anthropic => "claude-opus-5-5".into(),
                _ => String::new(),
            },
            mode: ProviderMode::Turn,
            max_image: Size::new(1280, 800),
            session_budget_usd: 2.0,
            coordinates: CoordSpace::Auto,
            pricing: None,
        }
    }

    /// The address to call, without a trailing slash.
    pub fn base_url(&self) -> String {
        self.base_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(self.kind.default_base_url())
            .trim_end_matches('/')
            .to_string()
    }

    /// The budget in micro-USD, for `kairo_core::budget::Budget`.
    pub fn budget_micro_usd(&self) -> u64 {
        (self.session_budget_usd.max(0.0) * 1_000_000.0).round() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url_override_and_trailing_slash() {
        let mut p = ProviderProfile::preset(ProviderKind::OpenAiCompatible);
        assert_eq!(p.base_url(), "http://localhost:11434/v1");
        p.base_url = Some("https://openrouter.ai/api/v1/".into());
        assert_eq!(p.base_url(), "https://openrouter.ai/api/v1");
        p.base_url = Some("  ".into());
        assert_eq!(p.base_url(), "http://localhost:11434/v1");
    }

    #[test]
    fn qwen3_vl_uses_the_grid_others_pixels() {
        assert_eq!(
            CoordSpace::Auto.resolve("Qwen/Qwen3-VL-32B-Instruct"),
            CoordSpace::Grid1000
        );
        assert_eq!(
            CoordSpace::Auto.resolve("qwen3-vl:8b"),
            CoordSpace::Grid1000
        );
        assert_eq!(CoordSpace::Auto.resolve("qwen2.5vl:7b"), CoordSpace::Pixels);
        assert_eq!(
            CoordSpace::Auto.resolve("models/gemini-2.5-flash"),
            CoordSpace::Grid1000
        );
        assert_eq!(
            CoordSpace::Pixels.resolve("Qwen/Qwen3-VL-32B-Instruct"),
            CoordSpace::Pixels
        );
    }

    #[test]
    fn budget_conversion() {
        let mut p = ProviderProfile::preset(ProviderKind::Anthropic);
        p.session_budget_usd = 1.25;
        assert_eq!(p.budget_micro_usd(), 1_250_000);
    }

    #[test]
    fn only_streaming_capable_kinds_offer_streaming() {
        assert!(ProviderKind::OpenAi
            .supported_modes()
            .contains(&ProviderMode::Streaming));
        assert!(!ProviderKind::Anthropic
            .supported_modes()
            .contains(&ProviderMode::Streaming));
    }
}
