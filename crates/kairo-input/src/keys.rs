//! Key names → platform keys.
//!
//! Kairo's [`KeyCombo`] uses lower-case names (`enter`, `ctrl`, `f5`, `a`…).
//! This module maps them to `enigo` keys (X11/Windows) and to X keysyms
//! (Wayland portal, which takes keysyms).

use kairo_core::action::Modifier;

/// X keysym for a named key or single character.
pub fn keysym(name: &str) -> Option<u32> {
    Some(match name {
        "enter" => 0xff0d,
        "tab" => 0xff09,
        "escape" => 0xff1b,
        "backspace" => 0xff08,
        "delete" => 0xffff,
        "insert" => 0xff63,
        "home" => 0xff50,
        "left" => 0xff51,
        "up" => 0xff52,
        "right" => 0xff53,
        "down" => 0xff54,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "end" => 0xff57,
        "space" => 0x20,
        "capslock" => 0xffe5,
        "print" | "printscreen" => 0xff61,
        "menu" => 0xff67,
        "ctrl" => 0xffe3,
        "shift" => 0xffe1,
        "alt" => 0xffe9,
        "super" => 0xffeb,
        f if f.len() >= 2
            && f.starts_with('f')
            && f[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) =>
        {
            0xffbe + f[1..].parse::<u32>().ok()? - 1
        }
        other => {
            let mut chars = other.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            char_keysym(c)
        }
    })
}

/// X keysym for one character: Latin-1 maps directly, everything else uses
/// the Unicode keysym range (0x0100_0000 + code point).
pub fn char_keysym(c: char) -> u32 {
    match c {
        '\n' | '\r' => 0xff0d,
        '\t' => 0xff09,
        c if (' '..='~').contains(&c) || ('\u{a0}'..='\u{ff}').contains(&c) => c as u32,
        c => 0x0100_0000 + c as u32,
    }
}

/// Keysym for a modifier.
pub fn modifier_keysym(m: Modifier) -> u32 {
    match m {
        Modifier::Ctrl => 0xffe3,
        Modifier::Alt => 0xffe9,
        Modifier::Shift => 0xffe1,
        Modifier::Super => 0xffeb,
    }
}

#[cfg(any(windows, target_os = "linux"))]
pub use self::enigo_keys::*;

#[cfg(any(windows, target_os = "linux"))]
mod enigo_keys {
    use enigo::Key;
    use kairo_core::action::Modifier;

    /// `enigo` key for a named key or single character.
    pub fn enigo_key(name: &str) -> Option<Key> {
        Some(match name {
            "enter" => Key::Return,
            "tab" => Key::Tab,
            "escape" => Key::Escape,
            "backspace" => Key::Backspace,
            "delete" => Key::Delete,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "left" => Key::LeftArrow,
            "right" => Key::RightArrow,
            "up" => Key::UpArrow,
            "down" => Key::DownArrow,
            "space" => Key::Space,
            "capslock" => Key::CapsLock,
            "ctrl" => Key::Control,
            "shift" => Key::Shift,
            "alt" => Key::Alt,
            "super" => Key::Meta,
            "f1" => Key::F1,
            "f2" => Key::F2,
            "f3" => Key::F3,
            "f4" => Key::F4,
            "f5" => Key::F5,
            "f6" => Key::F6,
            "f7" => Key::F7,
            "f8" => Key::F8,
            "f9" => Key::F9,
            "f10" => Key::F10,
            "f11" => Key::F11,
            "f12" => Key::F12,
            other => {
                let mut chars = other.chars();
                let c = chars.next()?;
                if chars.next().is_some() {
                    return None;
                }
                Key::Unicode(c)
            }
        })
    }

    /// `enigo` key for a modifier.
    pub fn enigo_modifier(m: Modifier) -> Key {
        match m {
            Modifier::Ctrl => Key::Control,
            Modifier::Alt => Key::Alt,
            Modifier::Shift => Key::Shift,
            Modifier::Super => Key::Meta,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keysyms() {
        assert_eq!(keysym("enter"), Some(0xff0d));
        assert_eq!(keysym("f1"), Some(0xffbe));
        assert_eq!(keysym("f12"), Some(0xffc9));
        assert_eq!(keysym("a"), Some(0x61));
        assert_eq!(keysym("é"), Some(0xe9));
        assert_eq!(keysym("€"), Some(0x0100_20ac));
        assert_eq!(keysym("nonsense"), None);
        assert_eq!(char_keysym('\n'), 0xff0d);
    }
}
