//! The **action schema**: the small, fixed list of things Kairo is allowed
//! to do. Every AI provider speaks a different "language" (Anthropic's
//! `computer` tool, OpenAI's `computer_call`, plain JSON from local models).
//! Provider adapters translate all of them into these types, so the executor,
//! the safety engine and the overlay only ever need to understand one language.
//!
//! The JSON form (see `schemas/action.schema.json`) looks like:
//! ```json
//! {"type": "click", "at": {"x": 10, "y": 20}}
//! {"type": "type",  "text": "hello"}
//! {"type": "key",   "combo": "ctrl+s"}
//! ```

use serde::{Deserialize, Serialize};

use crate::geometry::{Point, Rect};

/// Which mouse button to press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    /// The normal button.
    #[default]
    Left,
    /// Opens context menus.
    Right,
    /// The wheel button.
    Middle,
}

fn one() -> u8 {
    1
}

/// One thing Kairo does with the mouse or keyboard.
///
/// All points are **physical virtual-desktop pixels** (see [`crate::geometry`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Move the pointer without clicking.
    Move {
        /// Destination.
        to: Point,
    },
    /// Click (or double/triple click). If `at` is missing, click where the pointer is.
    Click {
        /// Where to click.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Point>,
        /// Which button.
        #[serde(default)]
        button: MouseButton,
        /// 1 = click, 2 = double-click, 3 = triple-click.
        #[serde(default = "one")]
        count: u8,
        /// Modifier keys held during the action (e.g. ctrl for ctrl+click).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        modifiers: Vec<Modifier>,
    },
    /// Press at `from`, move to `to`, release.
    Drag {
        /// Start point.
        from: Point,
        /// End point.
        to: Point,
        /// Modifier keys held during the action (e.g. ctrl for ctrl+click).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        modifiers: Vec<Modifier>,
    },
    /// Scroll the wheel. Positive `dy` scrolls down, positive `dx` scrolls right.
    Scroll {
        /// Where to scroll (pointer moves there first).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Point>,
        /// Horizontal wheel "clicks".
        #[serde(default)]
        dx: i32,
        /// Vertical wheel "clicks".
        #[serde(default)]
        dy: i32,
        /// Modifier keys held during the action (e.g. ctrl for ctrl+click).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        modifiers: Vec<Modifier>,
    },
    /// Type text, as if typed on a keyboard.
    Type {
        /// The text to type.
        text: String,
    },
    /// Press a key or a shortcut such as `ctrl+shift+t`.
    Key {
        /// The keys to press together.
        combo: KeyCombo,
    },
    /// Do nothing for a moment (let an app finish loading).
    Wait {
        /// How long, in milliseconds.
        ms: u32,
    },
    /// Click a UI element found in the accessibility tree, by its id.
    /// Cheaper and more accurate than guessing pixels.
    ClickElement {
        /// Element id from the latest accessibility snapshot.
        id: String,
    },
    /// Open an installed app by name ("Text Editor", "Firefox"), without clicking around.
    OpenApp {
        /// App name as the user or model says it; common names are mapped
        /// ("notepad" → the system text editor).
        name: String,
    },
}

impl Action {
    /// The screen point this action touches, if any. The safety engine
    /// uses it to look up *what* is under the pointer.
    pub fn target_point(&self) -> Option<Point> {
        match self {
            Action::Move { to } => Some(*to),
            Action::Click { at, .. } | Action::Scroll { at, .. } => *at,
            Action::Drag { to, .. } => Some(*to),
            _ => None,
        }
    }

    /// Short human-readable description for the overlay and logs.
    /// Never includes typed text verbatim (it might be a password).
    pub fn describe(&self) -> String {
        match self {
            Action::Move { to } => format!("move to ({}, {})", to.x, to.y),
            Action::Click {
                at, button, count, ..
            } => {
                let what = match count {
                    2 => "double-click",
                    3 => "triple-click",
                    _ => "click",
                };
                let btn = match button {
                    MouseButton::Left => "",
                    MouseButton::Right => " (right)",
                    MouseButton::Middle => " (middle)",
                };
                match at {
                    Some(p) => format!("{what}{btn} at ({}, {})", p.x, p.y),
                    None => format!("{what}{btn}"),
                }
            }
            Action::Drag { from, to, .. } => {
                format!("drag ({}, {}) → ({}, {})", from.x, from.y, to.x, to.y)
            }
            Action::Scroll { dx, dy, .. } => format!("scroll dx={dx} dy={dy}"),
            Action::Type { text } => format!("type {} characters", text.chars().count()),
            Action::Key { combo } => format!("press {combo}"),
            Action::Wait { ms } => format!("wait {ms} ms"),
            Action::ClickElement { id } => format!("click element {id}"),
            Action::OpenApp { name } => format!("open the app \"{name}\""),
        }
    }
}

/// A keyboard shortcut: zero or more modifiers plus one key.
///
/// Written as text like `"ctrl+shift+t"`, `"enter"` or `"super"`. Names are
/// lower-case. Accepted aliases: `cmd`/`meta`/`win` → `super`,
/// `control` → `ctrl`, `option` → `alt`, `return` → `enter`, `esc` → `escape`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    /// Modifiers, in canonical order: ctrl, alt, shift, super.
    pub modifiers: Vec<Modifier>,
    /// The main key (`"t"`, `"enter"`, `"f5"`…). Empty if the combo is only modifiers.
    pub key: String,
}

/// A modifier key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    /// Control.
    Ctrl,
    /// Alt / Option.
    Alt,
    /// Shift.
    Shift,
    /// Windows key / Super / Command.
    Super,
}

impl Modifier {
    fn name(self) -> &'static str {
        match self {
            Modifier::Ctrl => "ctrl",
            Modifier::Alt => "alt",
            Modifier::Shift => "shift",
            Modifier::Super => "super",
        }
    }

    /// Parse a modifier name (`ctrl`, `control`, `cmd`, `win`…), lower-case.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "ctrl" | "control" => Modifier::Ctrl,
            "alt" | "option" => Modifier::Alt,
            "shift" => Modifier::Shift,
            "super" | "cmd" | "meta" | "win" | "windows" => Modifier::Super,
            _ => return None,
        })
    }
}

impl KeyCombo {
    /// Parse `"Ctrl+Shift+T"` style text. Returns `None` for empty input or
    /// more than one non-modifier key.
    pub fn parse(s: &str) -> Option<Self> {
        let mut modifiers = Vec::new();
        let mut key: Option<String> = None;
        for part in s.split('+').map(|p| p.trim().to_ascii_lowercase()) {
            if part.is_empty() {
                return None;
            }
            if let Some(m) = Modifier::parse(&part) {
                if !modifiers.contains(&m) {
                    modifiers.push(m);
                }
            } else if key.is_some() {
                return None;
            } else {
                key = Some(normalize_key(&part).to_string());
            }
        }
        modifiers.sort();
        let key = match key {
            Some(k) => k,
            // A combo of only modifiers (e.g. "super" to open a launcher):
            // the last modifier becomes the key.
            None => modifiers.pop()?.name().to_string(),
        };
        Some(Self { modifiers, key })
    }
}

fn normalize_key(k: &str) -> &str {
    match k {
        "return" => "enter",
        "esc" => "escape",
        "del" => "delete",
        "pgup" | "page_up" => "pageup",
        "pgdn" | "page_down" => "pagedown",
        "spacebar" => "space",
        "arrowleft" => "left",
        "arrowright" => "right",
        "arrowup" => "up",
        "arrowdown" => "down",
        "backspace" | "back_space" => "backspace",
        other => other,
    }
}

impl std::fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for m in &self.modifiers {
            write!(f, "{}+", m.name())?;
        }
        f.write_str(&self.key)
    }
}

impl Serialize for KeyCombo {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for KeyCombo {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        KeyCombo::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("bad key combo: {s:?}")))
    }
}

/// Shapes Kairo can draw on the see-through overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// An ellipse around `rect`: "click here".
    Circle,
    /// A box around `rect`.
    Rect,
    /// An arrow from the top-left of `rect` to its bottom-right.
    Arrow,
    /// Just the label, placed at `rect`.
    Text,
}

/// Something drawn or said on the overlay. Never touches your apps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Overlay {
    /// Draw a shape, optionally with a label, for `ttl_ms` milliseconds.
    Annotate {
        /// What to draw.
        shape: Shape,
        /// Where, in physical pixels.
        rect: Rect,
        /// An element from the "Visible UI elements" list (`e12`): when set,
        /// the shape goes around that element's real bounds instead of `rect`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element: Option<String>,
        /// Optional caption.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// How long it stays visible.
        #[serde(default = "default_ttl")]
        ttl_ms: u32,
    },
    /// Show a short message bubble (and speak it if voice is on).
    Say {
        /// The message.
        text: String,
    },
    /// Remove everything from the overlay.
    Clear,
}

fn default_ttl() -> u32 {
    4000
}

/// One step of a plan: either do something to your apps, or show something on the overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Step {
    /// Touch the mouse or keyboard.
    Action(Action),
    /// Draw or say something.
    Overlay(Overlay),
}

/// What a model returns in one turn: a batch of steps plus optional chat.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelTurn {
    /// Steps to run in order, locally, without asking the model in between.
    #[serde(default)]
    pub steps: Vec<Step>,
    /// Text the model wants to tell the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The model believes the task is finished.
    #[serde(default)]
    pub finished: bool,
    /// The provider itself flagged this batch as risky (e.g. OpenAI's
    /// `pending_safety_checks`). The agent asks the user before running it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// A web address, if `name` is one ("youtube.com", "https://x.org/a"),
/// with `https://` added when it has no scheme. App names ("Text Editor",
/// "org.gnome.Nautilus", "YouTube") are not.
pub fn web_address(name: &str) -> Option<String> {
    let n = name.trim();
    if n.is_empty() || n.contains(char::is_whitespace) {
        return None;
    }
    let lower = n.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(n.to_string());
    }
    let host = n.split('/').next().unwrap_or(n);
    let tld = host.rsplit_once('.')?.1;
    let looks_like_a_site = (2..=6).contains(&tld.len())
        && tld.chars().all(|c| c.is_ascii_alphabetic())
        && host.split('.').all(|p| !p.is_empty());
    looks_like_a_site.then(|| format!("https://{n}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn web_addresses_are_told_from_app_names() {
        assert_eq!(
            web_address("youtube.com").as_deref(),
            Some("https://youtube.com")
        );
        assert_eq!(
            web_address("www.youtube.com/results?search_query=x").as_deref(),
            Some("https://www.youtube.com/results?search_query=x")
        );
        assert_eq!(web_address("http://a.org").as_deref(), Some("http://a.org"));
        assert_eq!(web_address("Text Editor"), None);
        assert_eq!(web_address("Google Chrome"), None);
        assert_eq!(web_address("org.gnome.Nautilus"), None);
        assert_eq!(web_address("YouTube"), None);
    }

    #[test]
    fn click_defaults() {
        let a: Action = serde_json::from_value(json!({"type":"click","at":{"x":1,"y":2}})).unwrap();
        assert_eq!(
            a,
            Action::Click {
                at: Some(Point::new(1, 2)),
                button: MouseButton::Left,
                count: 1,
                modifiers: vec![]
            }
        );
    }

    #[test]
    fn key_combo_parse_normalizes() {
        let k = KeyCombo::parse("Shift + CMD + t").unwrap();
        assert_eq!(k.to_string(), "shift+super+t");
        assert_eq!(
            KeyCombo::parse("ctrl+shift+t").unwrap().to_string(),
            "ctrl+shift+t"
        );
        assert_eq!(KeyCombo::parse("Return").unwrap().to_string(), "enter");
        assert_eq!(KeyCombo::parse("super").unwrap().to_string(), "super");
        assert!(KeyCombo::parse("a+b").is_none());
        assert!(KeyCombo::parse("").is_none());
    }

    #[test]
    fn key_action_round_trips_as_string() {
        let a = Action::Key {
            combo: KeyCombo::parse("ctrl+s").unwrap(),
        };
        let v = serde_json::to_value(&a).unwrap();
        assert_eq!(v, json!({"type":"key","combo":"ctrl+s"}));
        assert_eq!(serde_json::from_value::<Action>(v).unwrap(), a);
    }

    #[test]
    fn step_untagged_picks_action_or_overlay() {
        let s: Step = serde_json::from_value(json!({"type":"say","text":"hi"})).unwrap();
        assert_eq!(s, Step::Overlay(Overlay::Say { text: "hi".into() }));
        let s: Step = serde_json::from_value(json!({"type":"wait","ms":5})).unwrap();
        assert_eq!(s, Step::Action(Action::Wait { ms: 5 }));
    }

    #[test]
    fn describe_hides_typed_text() {
        let d = Action::Type {
            text: "hunter2".into(),
        }
        .describe();
        assert!(!d.contains("hunter2"));
    }
}
