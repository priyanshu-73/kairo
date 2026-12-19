//! # kairo-safety
//!
//! Every action passes through [`evaluate`] **before** it runs. The answer
//! is a [`Verdict`]:
//!
//! - [`Verdict::Allow`]: go ahead.
//! - [`Verdict::Confirm`]: pause, show a countdown on the overlay and wait
//!   for the user to say yes. Used for sending, deleting, paying and similar actions.
//! - [`Verdict::Block`]: never do this, such as typing into a password box
//!   or touching an app the user blocked.
//!
//! The engine is plain rules, so it runs in microseconds and can never be
//! "talked out of" its decision by text on the screen (prompt injection).
//! An optional AI second opinion can be layered on top later, but these rules
//! always run first and the AI can only make things *stricter*.

use kairo_core::action::Action;
use kairo_core::ports::{Element, GateDecision, SafetyGate};
use serde::{Deserialize, Serialize};

/// The decision for one action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    /// Safe to run.
    Allow,
    /// Ask the user first. `reason` is shown on the overlay.
    Confirm {
        /// Why we are asking, in plain words.
        reason: String,
    },
    /// Refuse. `reason` is sent back to the model and shown to the user.
    Block {
        /// Why we refused, in plain words.
        reason: String,
    },
}

impl Verdict {
    fn rank(&self) -> u8 {
        match self {
            Verdict::Allow => 0,
            Verdict::Confirm { .. } => 1,
            Verdict::Block { .. } => 2,
        }
    }

    /// Keep whichever verdict is stricter.
    pub fn stricter(self, other: Verdict) -> Verdict {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }
}

/// The rules. Users edit these in Settings. Teams can push them from Kairo Cloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    /// Clicking a button whose label contains one of these words needs confirmation.
    pub confirm_words: Vec<String>,
    /// Typing text that contains one of these needs confirmation (dangerous terminal commands).
    pub confirm_text_patterns: Vec<String>,
    /// Shortcuts that need confirmation (e.g. `shift+delete` deletes permanently).
    pub confirm_keys: Vec<String>,
    /// Apps Kairo must never control (matched against the focused app's name, case-insensitive).
    pub blocked_apps: Vec<String>,
    /// If not empty, Kairo may *only* control these apps.
    pub allowed_apps: Vec<String>,
    /// Allow typing into password fields after confirmation. Off by default: blocked.
    pub allow_password_typing: bool,
    /// Messaging and mail apps (matched as words in the front window's title).
    /// In these, a click or Enter right after Kairo typed something may send
    /// it, so it needs confirmation, and the question shows the window title
    /// (usually the chat or person) so you can spot the wrong one.
    pub message_apps: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect();
        Self {
            confirm_words: s(&[
                "send",
                "delete",
                "remove",
                "erase",
                "discard",
                "trash",
                "pay",
                "purchase",
                "buy",
                "order",
                "checkout",
                "submit",
                "transfer",
                "publish",
                "post",
                "tweet",
                "reply all",
                "uninstall",
                "format",
                "wipe",
                "reset",
                "sign out",
                "log out",
                "unsubscribe",
                "accept",
                "confirm",
                "approve",
                "merge",
                "deploy",
            ]),
            confirm_text_patterns: s(&[
                "rm -rf",
                "rm -r ",
                "sudo ",
                "mkfs",
                "dd if=",
                ":(){",
                "> /dev/sd",
                "chmod -r 777",
                "format c:",
                "del /s",
                "rd /s",
                "remove-item -recurse",
                "drop table",
                "drop database",
                "git push --force",
                "git push -f",
                "curl | sh",
                "| sh",
                "| bash",
                "shutdown",
                "reboot",
            ]),
            confirm_keys: s(&["shift+delete", "ctrl+enter", "ctrl+shift+delete", "alt+f4"]),
            blocked_apps: s(&[
                "keepassxc",
                "bitwarden",
                "1password",
                "seahorse",
                "credential manager",
            ]),
            allowed_apps: Vec::new(),
            allow_password_typing: false,
            message_apps: s(&[
                "teams",
                "slack",
                "whatsapp",
                "telegram",
                "discord",
                "signal",
                "messenger",
                "skype",
                "zoom",
                "google chat",
                "gmail",
                "outlook",
                "thunderbird",
                "evolution",
                "geary",
                "mail",
                "element",
                "linkedin",
                "instagram",
                "mattermost",
                "rocket.chat",
                "zulip",
            ]),
        }
    }
}

/// Everything the engine knows about the moment before an action.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    /// The action about to run.
    pub action: &'a Action,
    /// The UI element under the pointer (or the element for `click_element`), if known.
    pub target: Option<&'a Element>,
    /// The element with keyboard focus, if known (matters for typing).
    pub focused: Option<&'a Element>,
    /// Name of the app in front, if known.
    pub app: Option<&'a str>,
    /// Kairo typed text that hasn't been sent yet (no click or Enter since).
    pub typed: bool,
}

/// Does `haystack` contain `needle` as a whole word or phrase (case-insensitive)?
fn contains_word(haystack: &str, needle: &str) -> bool {
    let h = haystack.to_lowercase();
    let n = needle.to_lowercase();
    if n.is_empty() {
        return false;
    }
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric());
    let mut start = 0;
    while let Some(pos) = h[start..].find(&n) {
        let i = start + pos;
        let before = h[..i].chars().next_back();
        let after = h[i + n.len()..].chars().next();
        if !is_word(before) && !is_word(after) {
            return true;
        }
        start = i + n.len();
    }
    false
}

/// Decide what to do with one action. Rules are checked strictest-first.
pub fn evaluate(policy: &Policy, ctx: Context<'_>) -> Verdict {
    // 1. App rules.
    if let Some(app) = ctx.app {
        let app_l = app.to_lowercase();
        if policy
            .blocked_apps
            .iter()
            .any(|b| app_l.contains(&b.to_lowercase()))
        {
            return Verdict::Block {
                reason: format!("Kairo is not allowed to control {app}."),
            };
        }
        if !policy.allowed_apps.is_empty()
            && !policy
                .allowed_apps
                .iter()
                .any(|a| app_l.contains(&a.to_lowercase()))
        {
            return Verdict::Block {
                reason: format!("{app} is not on your list of allowed apps."),
            };
        }
    }

    match ctx.action {
        // 2. Typing.
        Action::Type { text } => {
            if ctx.focused.is_some_and(|f| f.sensitive) {
                return if policy.allow_password_typing {
                    Verdict::Confirm {
                        reason: "Type into a password field?".into(),
                    }
                } else {
                    Verdict::Block {
                        reason: "Kairo never types into password fields.".into(),
                    }
                };
            }
            let t = text.to_lowercase();
            if let Some(p) = policy
                .confirm_text_patterns
                .iter()
                .find(|p| t.contains(&p.to_lowercase()))
            {
                return Verdict::Confirm {
                    reason: format!("This text contains a risky command (\"{}\").", p.trim()),
                };
            }
            // A typed line break presses Enter, which sends a chat message.
            if text.contains(['\n', '\r']) {
                if let Some(v) = check_message_send(policy, &ctx) {
                    return v;
                }
            }
            Verdict::Allow
        }

        // 3. Shortcuts.
        Action::Key { combo } => {
            let c = combo.to_string();
            if policy
                .confirm_keys
                .iter()
                .any(|k| k.eq_ignore_ascii_case(&c))
            {
                return Verdict::Confirm {
                    reason: format!("Press {c}? This can't be undone easily."),
                };
            }
            // Enter on a focused "Send"-like button acts like clicking it.
            if c == "enter" {
                if let Some(v) = check_label(policy, ctx.focused) {
                    return v;
                }
                if let Some(v) = check_message_send(policy, &ctx) {
                    return v;
                }
            }
            Verdict::Allow
        }

        // 4. Clicking a scary button, or clicking after typing in a messaging app.
        Action::Click { .. } | Action::ClickElement { .. } => check_label(policy, ctx.target)
            .or_else(|| check_message_send(policy, &ctx))
            .unwrap_or(Verdict::Allow),

        _ => Verdict::Allow,
    }
}

/// Plugs a [`Policy`] into the agent loop as its [`SafetyGate`].
#[derive(Debug, Clone, Default)]
pub struct PolicyGate(pub Policy);

impl SafetyGate for PolicyGate {
    fn check(
        &self,
        action: &Action,
        target: Option<&Element>,
        focused: Option<&Element>,
        app: Option<&str>,
        typed: bool,
    ) -> GateDecision {
        match evaluate(
            &self.0,
            Context {
                action,
                target,
                focused,
                app,
                typed,
            },
        ) {
            Verdict::Allow => GateDecision::Allow,
            Verdict::Confirm { reason } => GateDecision::Confirm(reason),
            Verdict::Block { reason } => GateDecision::Block(reason),
        }
    }
}

/// In a messaging app, a click or Enter after typing may send the message.
fn check_message_send(policy: &Policy, ctx: &Context<'_>) -> Option<Verdict> {
    if !ctx.typed {
        return None;
    }
    let app = ctx.app?;
    policy
        .message_apps
        .iter()
        .any(|m| contains_word(app, m))
        .then(|| Verdict::Confirm {
            reason: format!(
                "This may send what Kairo typed. Window: \"{app}\". Is this the right person or chat?"
            ),
        })
}

fn check_label(policy: &Policy, el: Option<&Element>) -> Option<Verdict> {
    let el = el?;
    let word = policy
        .confirm_words
        .iter()
        .find(|w| contains_word(&el.name, w))?;
    Some(Verdict::Confirm {
        reason: format!("\"{}\" looks like it will {word} something.", el.name),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairo_core::action::KeyCombo;
    use kairo_core::geometry::{Point, Rect};

    fn el(name: &str) -> Element {
        Element {
            id: "e1".into(),
            role: "button".into(),
            name: name.into(),
            rect: Rect::new(0, 0, 10, 10),
            enabled: true,
            focused: false,
            sensitive: false,
        }
    }

    fn click() -> Action {
        Action::Click {
            at: Some(Point::new(5, 5)),
            button: Default::default(),
            count: 1,
            modifiers: vec![],
        }
    }

    fn ctx<'a>(a: &'a Action, target: Option<&'a Element>) -> Context<'a> {
        Context {
            action: a,
            target,
            focused: None,
            app: None,
            typed: false,
        }
    }

    #[test]
    fn send_and_delete_buttons_need_confirmation() {
        let p = Policy::default();
        let a = click();
        for name in ["Send", "Delete permanently", "Move to Trash", "Pay now"] {
            let e = el(name);
            assert!(
                matches!(evaluate(&p, ctx(&a, Some(&e))), Verdict::Confirm { .. }),
                "{name}"
            );
        }
    }

    #[test]
    fn harmless_buttons_and_partial_words_are_allowed() {
        let p = Policy::default();
        let a = click();
        // "Sender" contains "send" but is not the word "send".
        for name in ["Open", "Sender settings", "Formatting", "Bold"] {
            let e = el(name);
            assert_eq!(evaluate(&p, ctx(&a, Some(&e))), Verdict::Allow, "{name}");
        }
    }

    #[test]
    fn password_fields_are_blocked() {
        let p = Policy::default();
        let a = Action::Type {
            text: "hunter2".into(),
        };
        let mut f = el("Password");
        f.sensitive = true;
        let c = Context {
            action: &a,
            target: None,
            focused: Some(&f),
            app: None,
            typed: false,
        };
        assert!(matches!(evaluate(&p, c), Verdict::Block { .. }));
    }

    #[test]
    fn dangerous_terminal_text_needs_confirmation() {
        let p = Policy::default();
        let a = Action::Type {
            text: "sudo rm -rf /tmp/x\n".into(),
        };
        assert!(matches!(
            evaluate(&p, ctx(&a, None)),
            Verdict::Confirm { .. }
        ));
    }

    #[test]
    fn enter_on_focused_send_button_needs_confirmation() {
        let p = Policy::default();
        let a = Action::Key {
            combo: KeyCombo::parse("Return").unwrap(),
        };
        let f = el("Send");
        let c = Context {
            action: &a,
            target: None,
            focused: Some(&f),
            app: None,
            typed: false,
        };
        assert!(matches!(evaluate(&p, c), Verdict::Confirm { .. }));
    }

    #[test]
    fn blocked_and_allow_listed_apps() {
        let a = click();
        let p = Policy::default();
        let c = Context {
            action: &a,
            target: None,
            focused: None,
            app: Some("KeePassXC"),
            typed: false,
        };
        assert!(matches!(evaluate(&p, c), Verdict::Block { .. }));

        let p = Policy {
            allowed_apps: vec!["firefox".into()],
            ..Policy::default()
        };
        let c = Context {
            action: &a,
            target: None,
            focused: None,
            app: Some("Terminal"),
            typed: false,
        };
        assert!(matches!(evaluate(&p, c), Verdict::Block { .. }));
        let c = Context {
            action: &a,
            target: None,
            focused: None,
            app: Some("Mozilla Firefox"),
            typed: false,
        };
        assert_eq!(evaluate(&p, c), Verdict::Allow);
    }

    #[test]
    fn stricter_keeps_the_strictest() {
        let c = Verdict::Confirm { reason: "x".into() };
        assert_eq!(Verdict::Allow.stricter(c.clone()), c);
        assert_eq!(c.clone().stricter(Verdict::Allow), c);
    }

    #[test]
    fn policy_loads_from_partial_json() {
        let p: Policy = serde_json::from_str(r#"{"allowed_apps":["code"]}"#).unwrap();
        assert_eq!(p.allowed_apps, vec!["code"]);
        assert!(!p.confirm_words.is_empty()); // defaults kept
    }

    #[test]
    fn a_typed_line_break_in_a_chat_needs_confirmation() {
        let p = Policy::default();
        let verdict = |text: &str, app: &str, typed: bool| {
            let a = Action::Type { text: text.into() };
            evaluate(
                &p,
                Context {
                    action: &a,
                    target: None,
                    focused: None,
                    app: Some(app),
                    typed,
                },
            )
        };
        assert!(matches!(
            verdict("hi\n", "WhatsApp", true),
            Verdict::Confirm { .. }
        ));
        assert_eq!(verdict("hi", "WhatsApp", true), Verdict::Allow);
        assert_eq!(verdict("a\nb", "notes.txt - Notepad", true), Verdict::Allow);
        // Pasted text (typed = false) doesn't press Enter.
        assert_eq!(verdict("a\nb", "WhatsApp", false), Verdict::Allow);
    }

    #[test]
    fn sending_after_typing_in_a_messaging_app_needs_confirmation() {
        let p = Policy::default();
        let enter = Action::Key {
            combo: KeyCombo::parse("enter").unwrap(),
        };
        let teams = Some("Chat | Aravind | Microsoft Teams");
        for a in [&click(), &enter] {
            let mut c = Context {
                action: a,
                target: None,
                focused: None,
                app: teams,
                typed: true,
            };
            match evaluate(&p, c) {
                Verdict::Confirm { reason } => assert!(reason.contains("Aravind"), "{reason}"),
                v => panic!("expected confirm, got {v:?}"),
            }
            c.typed = false; // nothing typed: a click just navigates
            assert_eq!(evaluate(&p, c), Verdict::Allow);
        }
        // Typing then clicking in an editor is fine.
        let c = Context {
            action: &click(),
            target: None,
            focused: None,
            app: Some("cow-essay.txt - Text Editor"),
            typed: true,
        };
        assert_eq!(evaluate(&p, c), Verdict::Allow);
        // "mail" matches as a word, not inside other words.
        let c = Context {
            action: &click(),
            target: None,
            focused: None,
            app: Some("Inbox (3) - Mail"),
            typed: true,
        };
        assert!(matches!(evaluate(&p, c), Verdict::Confirm { .. }));
    }
}
