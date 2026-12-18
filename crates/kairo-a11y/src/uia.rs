//! Windows UI Automation tree → Kairo's numbered element list.
//!
//! Windows reads the whole front window in one call (a "cache request"),
//! so there is no slow walk here: the Windows code (`win.rs`) copies what it
//! read into [`UiaNode`]s and this module applies the same rules as the
//! Linux walk:
//! - only the window in front;
//! - parts marked off-screen (scrolled away, other tabs) are skipped;
//! - password fields are listed (the safety rules need them) but nothing
//!   inside them is read;
//! - controls first, plain text after, at most 150.
//!
//! Pure Rust, so it is tested on any OS. Control ids come from the Windows
//! SDK (`UIA_*ControlTypeId`); `win.rs` checks they match when it compiles.
//! The mapping is adapted from freefall's `uia.rs`
//! (<https://github.com/walidboulanouar/freefall>, MIT License,
//! Copyright (c) 2026 Freefall contributors).

use std::collections::VecDeque;

use kairo_core::geometry::Rect;
use kairo_core::ports::Element;

use crate::walk::{short, Tier};

/// `UIA_*ControlTypeId` values used here.
#[allow(missing_docs)]
pub mod control {
    pub const BUTTON: i32 = 50000;
    pub const CHECK_BOX: i32 = 50002;
    pub const COMBO_BOX: i32 = 50003;
    pub const EDIT: i32 = 50004;
    pub const HYPERLINK: i32 = 50005;
    pub const LIST_ITEM: i32 = 50007;
    pub const MENU_ITEM: i32 = 50011;
    pub const RADIO_BUTTON: i32 = 50013;
    pub const SLIDER: i32 = 50015;
    pub const SPINNER: i32 = 50016;
    pub const TAB_ITEM: i32 = 50019;
    pub const TEXT: i32 = 50020;
    pub const TREE_ITEM: i32 = 50024;
    pub const DATA_ITEM: i32 = 50029;
    pub const SPLIT_BUTTON: i32 = 50031;
    pub const WINDOW: i32 = 50032;
    pub const HEADER_ITEM: i32 = 50035;
}

/// One element as Windows reported it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UiaNode {
    /// Index of the live element in the Windows code's store.
    pub handle: usize,
    /// `UIA_*ControlTypeId`.
    pub control_type: i32,
    /// Its label.
    pub name: String,
    /// Can it be used right now?
    pub enabled: bool,
    /// A password field.
    pub password: bool,
    /// Scrolled away, on a hidden tab…
    pub offscreen: bool,
    /// Has the keyboard focus.
    pub focused: bool,
    /// `[x, y, width, height]` in physical screen pixels.
    pub rect: [i32; 4],
    /// Its children.
    pub children: Vec<UiaNode>,
}

/// Kairo's word for a control type, and how useful it is to the AI.
pub(crate) fn kind(control_type: i32) -> Option<(&'static str, Tier)> {
    use control::*;
    use Tier::*;
    Some(match control_type {
        BUTTON | SPLIT_BUTTON => ("button", Control),
        CHECK_BOX => ("checkbox", Control),
        RADIO_BUTTON => ("radio button", Control),
        COMBO_BOX => ("combo box", Control),
        EDIT => ("text field", Control),
        HYPERLINK => ("link", Control),
        TAB_ITEM => ("tab", Control),
        MENU_ITEM => ("menu item", Control),
        LIST_ITEM => ("list item", Control),
        TREE_ITEM => ("tree item", Control),
        DATA_ITEM => ("cell", Control),
        HEADER_ITEM => ("column header", Control),
        SLIDER => ("slider", Control),
        SPINNER => ("spin button", Control),
        TEXT => ("text", Context),
        _ => return None,
    })
}

/// Number what's on the window: `(handle, element)` pairs, ids `e1…`.
pub fn list(root: &UiaNode, max_listed: usize) -> Vec<(usize, Element)> {
    struct Found<'a> {
        node: &'a UiaNode,
        word: &'static str,
        tier: Tier,
    }
    let mut found = Vec::new();
    // Breadth-first, like the Linux walk, so the list starts near the top
    // of the window's structure.
    let mut queue = VecDeque::from([(root, 0usize)]);
    while let Some((n, depth)) = queue.pop_front() {
        if depth > 0 && n.offscreen {
            continue;
        }
        if let Some((word, tier)) = kind(n.control_type) {
            let named = !n.name.trim().is_empty();
            if (tier == Tier::Control || named) && n.rect[2] > 0 && n.rect[3] > 0 {
                found.push(Found {
                    node: n,
                    word,
                    tier,
                });
            }
        }
        if n.password {
            continue; // nothing inside a password field is read
        }
        queue.extend(n.children.iter().map(|c| (c, depth + 1)));
    }
    found.sort_by_key(|f| f.tier);
    found
        .into_iter()
        .take(max_listed)
        .enumerate()
        .map(|(i, f)| {
            let n = f.node;
            (
                n.handle,
                Element {
                    id: format!("e{}", i + 1),
                    role: if n.password { "password field" } else { f.word }.to_string(),
                    name: short(&n.name),
                    rect: Rect::new(n.rect[0], n.rect[1], n.rect[2] as u32, n.rect[3] as u32),
                    enabled: n.enabled,
                    focused: n.focused,
                    sensitive: n.password,
                },
            )
        })
        .collect()
}

/// Is a live element still the one that was listed? `Ok(rect)` if so.
pub fn same(listed: (i32, &str), now: (i32, &str, bool, [i32; 4])) -> Result<Rect, String> {
    let (control_type, name, offscreen, r) = now;
    if control_type != listed.0 || name != listed.1 {
        return Err(format!(
            "it changed (it was {:?}, now it is {:?})",
            short(listed.1),
            short(name)
        ));
    }
    if offscreen || r[2] <= 0 || r[3] <= 0 {
        return Err("it is no longer showing".into());
    }
    Ok(Rect::new(r[0], r[1], r[2] as u32, r[3] as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(handle: usize, control_type: i32, name: &str, rect: [i32; 4]) -> UiaNode {
        UiaNode {
            handle,
            control_type,
            name: name.into(),
            enabled: true,
            rect,
            ..Default::default()
        }
    }

    fn chat() -> UiaNode {
        let mut pw = n(4, control::EDIT, "PIN", [300, 500, 100, 30]);
        pw.password = true;
        pw.children = vec![n(5, control::TEXT, "1234", [300, 500, 10, 10])];
        let mut hidden = n(6, control::BUTTON, "Delete all", [0, 0, 10, 10]);
        hidden.offscreen = true;
        let mut msg = n(7, control::EDIT, "Type a message", [300, 600, 400, 30]);
        msg.focused = true;
        let mut list = n(1, 50008, "Chats", [100, 100, 200, 400]);
        list.children = vec![
            n(2, control::LIST_ITEM, "Aravind", [100, 100, 200, 40]),
            n(3, control::LIST_ITEM, "Asha", [100, 140, 200, 40]),
        ];
        let mut w = n(
            0,
            control::WINDOW,
            "Chat | Asha | Microsoft Teams",
            [0, 0, 1000, 700],
        );
        w.children = vec![
            n(8, control::TEXT, "Asha", [300, 60, 200, 30]),
            list,
            msg,
            pw,
            hidden,
            n(9, control::BUTTON, "Send", [720, 600, 60, 30]),
            n(10, control::BUTTON, "", [0, 0, 0, 0]),
        ];
        w
    }

    #[test]
    fn lists_controls_first_and_skips_hidden_and_password_insides() {
        let got: Vec<_> = list(&chat(), 150)
            .into_iter()
            .map(|(h, e)| (h, e.id, e.role, e.name))
            .collect();
        let row = |h: usize, id: &str, role: &str, name: &str| {
            (h, id.to_string(), role.to_string(), name.to_string())
        };
        assert_eq!(
            got,
            vec![
                row(7, "e1", "text field", "Type a message"),
                row(4, "e2", "password field", "PIN"),
                row(9, "e3", "button", "Send"),
                row(2, "e4", "list item", "Aravind"),
                row(3, "e5", "list item", "Asha"),
                row(8, "e6", "text", "Asha"),
            ]
        );
        let els = list(&chat(), 150);
        assert!(els[0].1.focused);
        assert!(els[1].1.sensitive);
        assert_eq!(els[2].1.rect, Rect::new(720, 600, 60, 30));
        assert_eq!(list(&chat(), 2).len(), 2);
    }

    #[test]
    fn same_refuses_a_changed_or_hidden_element() {
        let listed = (control::LIST_ITEM, "Asha");
        assert_eq!(
            same(
                listed,
                (control::LIST_ITEM, "Asha", false, [100, 180, 200, 40])
            ),
            Ok(Rect::new(100, 180, 200, 40))
        );
        assert!(same(
            listed,
            (control::LIST_ITEM, "Aravind", false, [100, 140, 200, 40])
        )
        .unwrap_err()
        .contains("changed"));
        assert!(same(
            listed,
            (control::LIST_ITEM, "Asha", true, [100, 140, 200, 40])
        )
        .is_err());
        assert!(same(
            listed,
            (control::BUTTON, "Asha", false, [100, 140, 200, 40])
        )
        .is_err());
    }
}
