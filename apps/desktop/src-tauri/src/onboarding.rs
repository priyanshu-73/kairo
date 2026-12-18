//! **First-run setup**: the rules behind the setup window.
//!
//! Imagine the safety talk before a fairground ride: you hear what will
//! happen, you say "yes", and only then does the ride start. Setup has three
//! steps (AI, Permissions, Voice) and an optional practice run. Between the
//! first two sits a page that says plainly **what is sent, and to whom**.
//! Nothing leaves this computer until the user agrees to that page for every
//! company that would receive something.
//!
//! This file holds only the rules (who receives data, does the consent still
//! cover them), so they are tested; the window lives in
//! `ui/src/routes/onboarding/`, the commands in `commands/onboarding.rs`.
//! The flow follows freefall's first run (github.com/walidboulanouar/freefall).

use kairo_providers::{ProviderKind, ProviderProfile};

use crate::settings::Settings;

/// Who receives data with these settings, in a stable order: the AI that
/// plans each step (screenshots, the task, the buttons and labels of the
/// window in front), then the cloud speech-to-text, if voice uses one.
/// A server on this computer receives nothing that leaves it, so it is not
/// listed. Empty: nothing leaves this computer.
pub fn recipients(s: &Settings) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |name: Option<String>| {
        if let Some(n) = name {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    };
    add(s.active().and_then(company));
    if s.voice_enabled && s.voice_engine == "provider" {
        add(s.voice_profile().and_then(company));
    }
    out
}

/// The company behind a profile ("Anthropic", "OpenRouter", "the server at
/// 10.0.0.5"), or `None` for a server on this computer.
pub fn company(p: &ProviderProfile) -> Option<String> {
    match p.kind {
        ProviderKind::Anthropic => Some("Anthropic".into()),
        ProviderKind::OpenAi => Some("OpenAI".into()),
        ProviderKind::KairoCloud => Some("Kairo Cloud".into()),
        ProviderKind::OpenAiCompatible => {
            let host = host(&p.base_url());
            if is_this_computer(&host) {
                return None;
            }
            let known = [
                ("openrouter.ai", "OpenRouter"),
                ("api.groq.com", "Groq"),
                ("api.openai.com", "OpenAI"),
                ("api.deepseek.com", "DeepSeek"),
                ("generativelanguage.googleapis.com", "Google"),
                ("api.together.xyz", "Together AI"),
                ("api.mistral.ai", "Mistral"),
                ("api.x.ai", "xAI"),
                ("api.fireworks.ai", "Fireworks"),
                ("dashscope", "Alibaba Cloud"),
            ];
            Some(
                known
                    .iter()
                    .find(|(h, _)| {
                        host == *h || host.ends_with(&format!(".{h}")) || host.starts_with(h)
                    })
                    .map(|(_, name)| (*name).to_string())
                    .unwrap_or_else(|| format!("the server at {host}")),
            )
        }
    }
}

/// The host of a base URL, lower-case, without port or brackets.
fn host(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let authority = rest.split('/').next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or_default();
    let h = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    h.to_ascii_lowercase()
}

/// localhost, 127.x.x.x or ::1: the data never leaves this computer.
fn is_this_computer(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host == "::1"
        || host.split('.').next() == Some("127") && host.split('.').count() == 4
}

/// Companies that would receive data but are not in the consent yet.
pub fn unaccepted(s: &Settings) -> Vec<String> {
    recipients(s)
        .into_iter()
        .filter(|r| !s.consent.contains(r))
        .collect()
}

/// `None` when everything may be sent; else who is missing, as one phrase
/// ("Anthropic", "OpenAI and Groq") for a message. Before setup is finished
/// nothing may be sent at all.
pub fn not_agreed(s: &Settings) -> Option<String> {
    if !s.onboarded {
        return Some("your AI provider (setup isn't finished)".into());
    }
    let missing = unaccepted(s);
    (!missing.is_empty()).then(|| list(&missing))
}

/// "A", "A and B", "A, B and C".
pub fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// The disclosure, word for word as the setup page shows it.
pub fn disclosure(s: &Settings) -> String {
    let who = recipients(s);
    let voice = if !s.voice_enabled {
        String::new()
    } else if s.voice_engine == "provider" {
        match s.voice_profile().and_then(company) {
            Some(c) => format!(" When you talk, your voice goes to {c} to become text."),
            None => " When you talk, your voice becomes text on this computer.".into(),
        }
    } else {
        " Your voice becomes text on this computer and never leaves it.".into()
    };
    let elements = if s.read_screen_elements {
        ", the names of the buttons and labels in the window in front"
    } else {
        ""
    };
    let sent = if who.is_empty() {
        "Your AI runs on this computer: screenshots and your words never leave it.".to_string()
    } else {
        format!(
            "When you give Kairo a task, it sends {} your words, screenshots of your screen{elements} and what it did so far, so the AI can plan the next step.",
            list(&who)
        )
    };
    format!(
        "{sent}{voice} Screenshots and audio stay in memory and are never saved. Password fields are never read."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, kind: ProviderKind, base: Option<&str>) -> ProviderProfile {
        let mut p = ProviderProfile::preset(kind);
        p.id = id.into();
        p.base_url = base.map(str::to_string);
        p
    }

    fn settings(active: ProviderProfile) -> Settings {
        Settings {
            active_profile: Some(active.id.clone()),
            profiles: vec![active],
            onboarded: true,
            ..Settings::default()
        }
    }

    #[test]
    fn a_server_on_this_computer_receives_nothing_that_leaves_it() {
        for base in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:8000/v1",
            "http://[::1]:1234/v1",
        ] {
            let s = settings(profile("l", ProviderKind::OpenAiCompatible, Some(base)));
            assert!(recipients(&s).is_empty(), "{base}");
            assert!(disclosure(&s).contains("never leave it"));
        }
    }

    #[test]
    fn names_the_company_or_the_server() {
        let s = settings(profile("a", ProviderKind::Anthropic, None));
        assert_eq!(recipients(&s), ["Anthropic"]);
        let s = settings(profile(
            "o",
            ProviderKind::OpenAiCompatible,
            Some("https://openrouter.ai/api/v1"),
        ));
        assert_eq!(recipients(&s), ["OpenRouter"]);
        let s = settings(profile(
            "g",
            ProviderKind::OpenAiCompatible,
            Some("http://10.10.110.24:8000/v1"),
        ));
        assert_eq!(recipients(&s), ["the server at 10.10.110.24"]);
    }

    #[test]
    fn cloud_voice_adds_its_company_local_voice_adds_none() {
        let mut s = settings(profile("a", ProviderKind::Anthropic, None));
        s.profiles.push(profile("oa", ProviderKind::OpenAi, None));
        s.voice_enabled = true;
        s.voice_engine = "local".into();
        assert_eq!(recipients(&s), ["Anthropic"]);
        s.voice_engine = "provider".into();
        assert_eq!(recipients(&s), ["Anthropic", "OpenAI"]);
        assert!(disclosure(&s).contains("your voice goes to OpenAI"));
    }

    #[test]
    fn nothing_is_sent_before_setup_or_to_someone_new() {
        let mut s = settings(profile("a", ProviderKind::Anthropic, None));
        s.onboarded = false;
        assert!(not_agreed(&s).is_some());
        s.onboarded = true;
        assert_eq!(not_agreed(&s).as_deref(), Some("Anthropic"));
        s.consent = vec!["Anthropic".into()];
        assert_eq!(not_agreed(&s), None);
        // Switching provider needs a new yes.
        s.profiles.push(profile("o", ProviderKind::OpenAi, None));
        s.active_profile = Some("o".into());
        assert_eq!(not_agreed(&s).as_deref(), Some("OpenAI"));
    }

    #[test]
    fn lists_read_like_a_sentence() {
        let n = |v: &[&str]| list(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(n(&["A"]), "A");
        assert_eq!(n(&["A", "B"]), "A and B");
        assert_eq!(n(&["A", "B", "C"]), "A, B and C");
    }

    #[test]
    fn a_window_saving_an_old_copy_keeps_setup_and_consent() {
        let current = Settings {
            onboarded: true,
            consent: vec!["Anthropic".into()],
            ..Settings::default()
        };
        let stale = Settings::default().keep_owned(&current);
        assert!(stale.onboarded);
        assert_eq!(stale.consent, ["Anthropic"]);
    }
}
