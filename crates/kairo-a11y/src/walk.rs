//! Turns an accessibility tree into Kairo's numbered element list.
//!
//! Imagine the window in front is a big box of toys. This module opens the
//! box, looks at every toy that is showing, and writes a short list:
//! "e1: button Send", "e2: text field Message", "e3: list item Asha".
//! The AI can then say "click e3" instead of guessing where Asha is.
//!
//! It is written against a small [`Source`] trait, so the real D-Bus code
//! (AT-SPI on Linux) and the fake used in tests go through the same rules:
//!
//! - only the window in front is read (plus its open menus and dialogs,
//!   which are listed first, because they sit on top);
//! - hidden parts (other tabs, closed menus) are skipped;
//! - password fields are listed (the safety rules need to know they are
//!   there) but their text is never read, and nothing inside them is walked;
//! - the walk stops after a node limit and a time budget, so a huge or
//!   frozen app can't stall Kairo.
//!
//! The walk rules are adapted from freefall's AT-SPI client
//! (<https://github.com/walidboulanouar/freefall>, MIT License,
//! Copyright (c) 2026 Freefall contributors).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_util::future::join_all;
use kairo_core::geometry::Rect;
use kairo_core::ports::Element;

/// One accessible object: the D-Bus name of its app plus its object path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ObjRef {
    /// Unique D-Bus name of the app's connection, e.g. `:1.42`.
    pub bus: String,
    /// Object path inside that app.
    pub path: String,
}

/// What one object says about itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    /// AT-SPI role number (see [`role`]).
    pub role: u32,
    /// Its label, e.g. "Send".
    pub name: String,
    /// AT-SPI state bits, 32 per word (see [`state`]).
    pub states: Vec<u32>,
    /// Its children.
    pub children: Vec<ObjRef>,
}

impl Node {
    /// Is `bit` set in this node's states?
    pub fn has(&self, bit: u32) -> bool {
        self.states
            .get((bit / 32) as usize)
            .is_some_and(|w| w & (1 << (bit % 32)) != 0)
    }
}

/// The accessibility bus, as the walk sees it.
#[async_trait]
pub trait Source: Send + Sync {
    /// Root objects of every app that registered with the accessibility bus.
    async fn apps(&self) -> Result<Vec<ObjRef>, String>;
    /// Role, name, states and children of one object.
    async fn node(&self, obj: &ObjRef) -> Result<Node, String>;
    /// Where it is on screen: `[x, y, width, height]` (the toolkit's pixels).
    async fn extents(&self, obj: &ObjRef) -> Option<[i32; 4]>;
    /// Press it through the accessibility API (its click/press action, or
    /// focus when it has none), without the pointer.
    async fn activate(&self, _obj: &ObjRef) -> Result<(), String> {
        Err("pressing by id isn't supported here".into())
    }
}

/// AT-SPI role numbers (`AtspiRole` in at-spi2-core) used here.
#[allow(missing_docs)]
pub mod role {
    pub const ALERT: u32 = 2;
    pub const CHECK_BOX: u32 = 7;
    pub const CHECK_MENU_ITEM: u32 = 8;
    pub const COMBO_BOX: u32 = 11;
    pub const DIALOG: u32 = 16;
    pub const FRAME: u32 = 23;
    pub const LABEL: u32 = 29;
    pub const LIST_ITEM: u32 = 32;
    pub const MENU: u32 = 33;
    pub const MENU_ITEM: u32 = 35;
    pub const PAGE_TAB: u32 = 37;
    pub const PANEL: u32 = 39;
    pub const PASSWORD_TEXT: u32 = 40;
    pub const POPUP_MENU: u32 = 41;
    pub const PUSH_BUTTON: u32 = 43;
    pub const RADIO_BUTTON: u32 = 44;
    pub const RADIO_MENU_ITEM: u32 = 45;
    pub const SLIDER: u32 = 51;
    pub const SPIN_BUTTON: u32 = 52;
    pub const TABLE_CELL: u32 = 56;
    pub const TERMINAL: u32 = 60;
    pub const TEXT: u32 = 61;
    pub const TOGGLE_BUTTON: u32 = 62;
    pub const WINDOW: u32 = 69;
    pub const PARAGRAPH: u32 = 73;
    pub const APPLICATION: u32 = 75;
    pub const AUTOCOMPLETE: u32 = 76;
    pub const EDITBAR: u32 = 77;
    pub const ENTRY: u32 = 79;
    pub const CAPTION: u32 = 81;
    pub const HEADING: u32 = 83;
    pub const LINK: u32 = 88;
    pub const TABLE_ROW: u32 = 90;
    pub const TREE_ITEM: u32 = 91;
    pub const STATIC: u32 = 116;
}

/// AT-SPI state bits (`AtspiStateType`) used here.
#[allow(missing_docs)]
pub mod state {
    pub const ACTIVE: u32 = 1;
    pub const CHECKED: u32 = 4;
    pub const EDITABLE: u32 = 7;
    pub const ENABLED: u32 = 8;
    pub const FOCUSED: u32 = 12;
    pub const SELECTED: u32 = 23;
    pub const SENSITIVE: u32 = 24;
    pub const SHOWING: u32 = 25;
}

/// How useful an element is to the AI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Tier {
    /// Something you can click or type into, or a heading (e.g. the name at
    /// the top of a chat).
    Control,
    /// Plain text on screen. Listed only if there is room left.
    Context,
}

/// Kairo's word for a role, and how useful it is. `None`: not listed
/// (panels, scroll areas and other containers).
fn kind(n: &Node) -> Option<(&'static str, Tier)> {
    use role::*;
    use Tier::*;
    Some(match n.role {
        PUSH_BUTTON | TOGGLE_BUTTON => ("button", Control),
        CHECK_BOX => ("checkbox", Control),
        RADIO_BUTTON => ("radio button", Control),
        COMBO_BOX => ("combo box", Control),
        ENTRY | EDITBAR | AUTOCOMPLETE => ("text field", Control),
        TEXT if n.has(state::EDITABLE) => ("text field", Control),
        PASSWORD_TEXT => ("password field", Control),
        TERMINAL => ("terminal", Control),
        LINK => ("link", Control),
        PAGE_TAB => ("tab", Control),
        MENU => ("menu", Control),
        MENU_ITEM | CHECK_MENU_ITEM | RADIO_MENU_ITEM => ("menu item", Control),
        LIST_ITEM => ("list item", Control),
        TREE_ITEM => ("tree item", Control),
        TABLE_ROW => ("row", Control),
        TABLE_CELL => ("cell", Control),
        SLIDER => ("slider", Control),
        SPIN_BUTTON => ("spin button", Control),
        HEADING => ("heading", Control),
        TEXT | LABEL | STATIC | PARAGRAPH | CAPTION => ("text", Context),
        _ => return None,
    })
}

/// Roles of separate windows that pop up over the window in front.
fn is_layer(role: u32) -> bool {
    matches!(
        role,
        role::MENU | role::POPUP_MENU | role::DIALOG | role::ALERT | role::WINDOW
    )
}

/// Limits for one walk.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Most objects read in total.
    pub max_nodes: usize,
    /// How deep to go.
    pub max_depth: usize,
    /// Give up after this long and use what was found.
    pub budget: Duration,
    /// Most elements given to the AI.
    pub max_listed: usize,
    /// Calls in flight at once.
    pub parallel: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_nodes: 2500,
            max_depth: 40,
            budget: Duration::from_millis(1200),
            max_listed: 150,
            parallel: 64,
        }
    }
}

/// What Kairo remembers about a listed element, to find it again before clicking.
#[derive(Debug, Clone, PartialEq)]
pub struct Remembered {
    /// The object behind the element.
    pub obj: ObjRef,
    /// Its role number when listed.
    pub role: u32,
    /// Its name when listed.
    pub name: String,
}

/// The result of one walk.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// The numbered list (rects in physical screen pixels).
    pub elements: Vec<Element>,
    /// Element id → the object behind it.
    pub remembered: HashMap<String, Remembered>,
    /// Toolkit pixels → physical pixels (2.0 on a HiDPI screen).
    pub scale: f64,
    /// Are positions on screen known? Not for native Wayland apps: they
    /// report positions inside their own window, and Wayland doesn't say
    /// where that window is. Their elements get an empty rect and are
    /// pressed by id ([`activate`]).
    pub placed: bool,
    /// The front window's name ("Chat | Asha"), for Wayland where the
    /// window system won't tell.
    pub title: Option<String>,
}

/// Toolkit pixels → physical pixels, from the front window's width as the
/// toolkit reports it and as the window system does. Snaps to quarter steps
/// and ignores small differences (window shadows, borders).
pub fn scale_from(toolkit_width: i32, physical_width: Option<u32>) -> f64 {
    match physical_width {
        Some(w) if toolkit_width > 0 => {
            let r = w as f64 / toolkit_width as f64;
            if r < 1.2 {
                1.0
            } else {
                (r * 4.0).round() / 4.0
            }
        }
        _ => 1.0,
    }
}

fn to_rect(e: [i32; 4], scale: f64) -> Rect {
    let s = |v: i32| (v as f64 * scale).round();
    Rect::new(
        s(e[0]) as i32,
        s(e[1]) as i32,
        s(e[2]) as u32,
        s(e[3]) as u32,
    )
}

/// Read many nodes, `parallel` at a time, stopping at `deadline`.
async fn nodes(
    src: &dyn Source,
    objs: &[ObjRef],
    parallel: usize,
    deadline: Instant,
) -> Vec<Option<Node>> {
    let mut out = Vec::with_capacity(objs.len());
    for chunk in objs.chunks(parallel.max(1)) {
        if Instant::now() >= deadline {
            out.extend(chunk.iter().map(|_| None));
            continue;
        }
        let got = join_all(chunk.iter().map(|o| src.node(o))).await;
        out.extend(got.into_iter().map(Result::ok));
    }
    out
}

/// The app with the active window: that window, plus its other showing
/// windows that pop up over it (menus, dialogs), layers first.
async fn front(src: &dyn Source, limits: &Limits, deadline: Instant) -> Vec<(ObjRef, Node, bool)> {
    let Ok(apps) = src.apps().await else {
        return Vec::new();
    };
    let app_nodes = nodes(src, &apps, limits.parallel, deadline).await;
    // Every top-level window of every app, remembering whose it is.
    let mut owner = Vec::new();
    let mut tops = Vec::new();
    for (i, n) in app_nodes.iter().enumerate() {
        for c in n.iter().flat_map(|n| n.children.iter().take(24)) {
            owner.push(i);
            tops.push(c.clone());
        }
    }
    let top_nodes = nodes(src, &tops, limits.parallel, deadline).await;
    let Some(active) = top_nodes
        .iter()
        .position(|n| n.as_ref().is_some_and(|n| n.has(state::ACTIVE)))
    else {
        return Vec::new();
    };
    let app = owner[active];
    let mut roots: Vec<(ObjRef, Node, bool)> = tops
        .iter()
        .zip(top_nodes.iter())
        .zip(owner.iter())
        .enumerate()
        .filter_map(|(i, ((o, n), &own))| {
            let n = n.as_ref()?;
            (i != active && own == app && n.has(state::SHOWING) && is_layer(n.role))
                .then(|| (o.clone(), n.clone(), true))
        })
        .collect();
    if let Some(n) = top_nodes[active].clone() {
        roots.push((tops[active].clone(), n, false));
    }
    roots
}

struct Found {
    obj: ObjRef,
    node: Node,
    word: &'static str,
    tier: Tier,
    layer: bool,
}

/// Walk the window in front and number what's on it.
///
/// `physical_width` is the front window's width from the window system
/// (X11), used to correct HiDPI scaling. `None` keeps the toolkit's pixels.
pub async fn snapshot(src: &dyn Source, limits: Limits, physical_width: Option<u32>) -> Snapshot {
    snapshot_on(src, limits, physical_width, false).await
}

/// Does a window at these extents report real screen positions? On
/// Wayland, native apps put their own window at (0, 0) whatever its real
/// place (X11 apps under XWayland report real positions).
pub fn positions_known(wayland: bool, window: Option<[i32; 4]>) -> bool {
    !wayland || window.is_some_and(|e| e[0] != 0 || e[1] != 0)
}

/// [`snapshot`], saying whether the desktop is Wayland.
pub async fn snapshot_on(
    src: &dyn Source,
    limits: Limits,
    physical_width: Option<u32>,
    wayland: bool,
) -> Snapshot {
    let deadline = Instant::now() + limits.budget;
    let roots = front(src, &limits, deadline).await;
    let Some((window_obj, window_node, _)) = roots.iter().find(|r| !r.2) else {
        return Snapshot {
            scale: 1.0,
            placed: true,
            ..Default::default()
        };
    };
    let window_extents = src.extents(window_obj).await;
    let scale = scale_from(window_extents.map_or(0, |e| e[2]), physical_width);
    let placed = positions_known(wayland, window_extents);
    let title = Some(window_node.name.trim().to_string()).filter(|t| !t.is_empty());

    // Breadth-first, one level at a time, many calls in flight.
    let mut found: Vec<Found> = Vec::new();
    let mut level = roots;
    let mut read = 0usize;
    for depth in 0..=limits.max_depth {
        let mut next: Vec<(ObjRef, bool)> = Vec::new();
        for (obj, node, layer) in level {
            // Top-level windows were picked for showing already; below them,
            // hidden parts (other tabs, closed menus) are skipped.
            if depth > 0 && !node.has(state::SHOWING) {
                continue;
            }
            if let Some((word, tier)) = kind(&node) {
                if tier == Tier::Control || !node.name.trim().is_empty() {
                    found.push(Found {
                        obj: obj.clone(),
                        node: node.clone(),
                        word,
                        tier,
                        layer,
                    });
                }
            }
            // Nothing inside a password field is read.
            if node.role == role::PASSWORD_TEXT {
                continue;
            }
            for c in &node.children {
                if read >= limits.max_nodes {
                    break;
                }
                read += 1;
                next.push((c.clone(), layer));
            }
        }
        if next.is_empty() || Instant::now() >= deadline {
            break;
        }
        let objs: Vec<ObjRef> = next.iter().map(|(o, _)| o.clone()).collect();
        let got = nodes(src, &objs, limits.parallel, deadline).await;
        level = next
            .into_iter()
            .zip(got)
            .filter_map(|((o, layer), n)| Some((o, n?, layer)))
            .collect();
    }

    // Open menus and dialogs first, then controls, then plain text.
    found.sort_by_key(|f| (!f.layer, f.tier));
    found.truncate(limits.max_listed + limits.max_listed / 2);

    // Positions, only for what may be listed.
    let mut extents = Vec::with_capacity(found.len());
    for chunk in found.chunks(limits.parallel.max(1)) {
        extents.extend(join_all(chunk.iter().map(|f| src.extents(&f.obj))).await);
    }

    let mut snap = Snapshot {
        scale,
        placed,
        title,
        ..Default::default()
    };
    for (f, ext) in found.into_iter().zip(extents) {
        let Some(ext) = ext.filter(|e| e[2] > 0 && e[3] > 0) else {
            continue;
        };
        if snap.elements.len() >= limits.max_listed {
            break;
        }
        let id = format!("e{}", snap.elements.len() + 1);
        snap.elements.push(Element {
            id: id.clone(),
            role: describe(f.word, &f.node),
            name: short(&f.node.name),
            rect: if placed {
                to_rect(ext, scale)
            } else {
                Rect::new(0, 0, 0, 0)
            },
            enabled: f.node.has(state::ENABLED) || f.node.has(state::SENSITIVE),
            focused: f.node.has(state::FOCUSED),
            sensitive: f.node.role == role::PASSWORD_TEXT,
        });
        snap.remembered.insert(
            id,
            Remembered {
                obj: f.obj,
                role: f.node.role,
                name: f.node.name,
            },
        );
    }
    snap
}

/// "list item (selected)", "checkbox (checked)".
fn describe(word: &'static str, n: &Node) -> String {
    let mut s = word.to_string();
    if n.has(state::CHECKED) {
        s.push_str(" (checked)");
    }
    if n.has(state::SELECTED) && matches!(word, "list item" | "tree item" | "row" | "cell" | "tab")
    {
        s.push_str(" (selected)");
    }
    s
}

/// Names are trimmed to 80 characters: enough to recognise, cheap to send.
pub(crate) fn short(name: &str) -> String {
    let t = name.trim();
    match t.char_indices().nth(80) {
        Some((i, _)) => format!("{}…", &t[..i]),
        None => t.to_string(),
    }
}

/// Where a listed element is now, if it is still the same element and
/// still showing. Kairo checks this right before clicking, so a list that
/// changed (a new chat moved to the top, a dialog closed) can't make it
/// click the wrong thing.
pub async fn locate(src: &dyn Source, r: &Remembered, scale: f64) -> Result<Rect, String> {
    still_there(src, r).await?;
    let e = src
        .extents(&r.obj)
        .await
        .filter(|e| e[2] > 0 && e[3] > 0)
        .ok_or_else(|| "it is no longer on screen".to_string())?;
    Ok(to_rect(e, scale))
}

/// Press a listed element by id, after checking it is still the same one.
pub async fn activate(src: &dyn Source, r: &Remembered) -> Result<(), String> {
    still_there(src, r).await?;
    src.activate(&r.obj).await
}

/// Is a listed element still the same one, and showing?
async fn still_there(src: &dyn Source, r: &Remembered) -> Result<(), String> {
    let n = src
        .node(&r.obj)
        .await
        .map_err(|_| "it is no longer on screen".to_string())?;
    if n.role != r.role || n.name != r.name {
        return Err(format!(
            "it changed (it was {:?}, now it is {:?})",
            short(&r.name),
            short(&n.name)
        ));
    }
    if !n.has(state::SHOWING) {
        return Err("it is no longer showing".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A scripted accessibility bus.
    #[derive(Default)]
    struct FakeBus {
        apps: Vec<ObjRef>,
        nodes: Mutex<HashMap<ObjRef, (Node, [i32; 4])>>,
        reads: Mutex<Vec<ObjRef>>,
    }

    fn o(bus: &str, path: &str) -> ObjRef {
        ObjRef {
            bus: bus.into(),
            path: path.into(),
        }
    }

    fn states(bits: &[u32]) -> Vec<u32> {
        let mut w = vec![0u32, 0u32];
        for b in bits {
            w[(b / 32) as usize] |= 1 << (b % 32);
        }
        w
    }

    const SHOW: &[u32] = &[state::SHOWING, state::ENABLED, state::SENSITIVE];

    impl FakeBus {
        fn add(
            &mut self,
            obj: ObjRef,
            role: u32,
            name: &str,
            st: &[u32],
            kids: Vec<ObjRef>,
            ext: [i32; 4],
        ) {
            self.nodes.get_mut().unwrap().insert(
                obj,
                (
                    Node {
                        role,
                        name: name.into(),
                        states: states(st),
                        children: kids,
                    },
                    ext,
                ),
            );
        }

        // Chat app `:1.5`: active window with a heading, a chat list (Aravind;
        // Asha, selected), a message field, a password field (with a label
        // inside), a hidden panel, a Send button, and an open menu window.
        // Editor `:1.9`: an inactive window.
        fn chat() -> Self {
            let mut b = FakeBus::default();
            let root = "/org/a11y/atspi/accessible/root";
            b.apps = vec![o(":1.5", root), o(":1.9", root)];
            b.add(
                o(":1.5", root),
                role::APPLICATION,
                "chat",
                &[],
                vec![o(":1.5", "/w"), o(":1.5", "/menu"), o(":1.5", "/closed")],
                [0, 0, 0, 0],
            );
            b.add(
                o(":1.5", "/w"),
                role::FRAME,
                "Chat | Asha",
                &[state::ACTIVE, state::SHOWING],
                vec![
                    o(":1.5", "/head"),
                    o(":1.5", "/list"),
                    o(":1.5", "/msg"),
                    o(":1.5", "/pw"),
                    o(":1.5", "/hidden"),
                    o(":1.5", "/send"),
                    o(":1.5", "/blank"),
                ],
                [100, 50, 800, 600],
            );
            b.add(
                o(":1.5", "/head"),
                role::HEADING,
                "Asha",
                SHOW,
                vec![],
                [300, 60, 200, 30],
            );
            b.add(
                o(":1.5", "/list"),
                role::PANEL,
                "",
                SHOW,
                vec![o(":1.5", "/i1"), o(":1.5", "/i2")],
                [100, 100, 200, 400],
            );
            b.add(
                o(":1.5", "/i1"),
                role::LIST_ITEM,
                "Aravind",
                SHOW,
                vec![],
                [100, 100, 200, 40],
            );
            let mut sel = SHOW.to_vec();
            sel.push(state::SELECTED);
            b.add(
                o(":1.5", "/i2"),
                role::LIST_ITEM,
                "Asha",
                &sel,
                vec![],
                [100, 140, 200, 40],
            );
            let mut edit = SHOW.to_vec();
            edit.extend([state::EDITABLE, state::FOCUSED]);
            b.add(
                o(":1.5", "/msg"),
                role::TEXT,
                "Message",
                &edit,
                vec![],
                [300, 600, 400, 30],
            );
            b.add(
                o(":1.5", "/pw"),
                role::PASSWORD_TEXT,
                "PIN",
                SHOW,
                vec![o(":1.5", "/pw/in")],
                [300, 500, 100, 30],
            );
            b.add(
                o(":1.5", "/pw/in"),
                role::LABEL,
                "1234",
                SHOW,
                vec![],
                [300, 500, 10, 10],
            );
            b.add(
                o(":1.5", "/hidden"),
                role::PANEL,
                "",
                &[state::ENABLED],
                vec![o(":1.5", "/secret")],
                [0, 0, 10, 10],
            );
            b.add(
                o(":1.5", "/secret"),
                role::PUSH_BUTTON,
                "Delete all",
                SHOW,
                vec![],
                [0, 0, 10, 10],
            );
            b.add(
                o(":1.5", "/send"),
                role::PUSH_BUTTON,
                "Send",
                SHOW,
                vec![],
                [720, 600, 60, 30],
            );
            b.add(
                o(":1.5", "/blank"),
                role::LABEL,
                "  ",
                SHOW,
                vec![],
                [10, 10, 10, 10],
            );
            b.add(
                o(":1.5", "/menu"),
                role::POPUP_MENU,
                "",
                &[state::SHOWING],
                vec![o(":1.5", "/mi")],
                [400, 300, 100, 50],
            );
            b.add(
                o(":1.5", "/mi"),
                role::MENU_ITEM,
                "Copy",
                SHOW,
                vec![],
                [400, 300, 100, 20],
            );
            b.add(
                o(":1.5", "/closed"),
                role::DIALOG,
                "Old",
                &[],
                vec![o(":1.5", "/old")],
                [0, 0, 1, 1],
            );
            b.add(
                o(":1.5", "/old"),
                role::PUSH_BUTTON,
                "OK",
                SHOW,
                vec![],
                [0, 0, 10, 10],
            );
            b.add(
                o(":1.9", root),
                role::APPLICATION,
                "editor",
                &[],
                vec![o(":1.9", "/w")],
                [0, 0, 0, 0],
            );
            b.add(
                o(":1.9", "/w"),
                role::FRAME,
                "Notes",
                &[state::SHOWING],
                vec![o(":1.9", "/b")],
                [0, 0, 500, 500],
            );
            b.add(
                o(":1.9", "/b"),
                role::PUSH_BUTTON,
                "Save",
                SHOW,
                vec![],
                [0, 0, 50, 20],
            );
            b
        }
    }

    #[async_trait]
    impl Source for FakeBus {
        async fn apps(&self) -> Result<Vec<ObjRef>, String> {
            Ok(self.apps.clone())
        }
        async fn node(&self, obj: &ObjRef) -> Result<Node, String> {
            self.reads.lock().unwrap().push(obj.clone());
            self.nodes
                .lock()
                .unwrap()
                .get(obj)
                .map(|n| n.0.clone())
                .ok_or_else(|| "gone".into())
        }
        async fn extents(&self, obj: &ObjRef) -> Option<[i32; 4]> {
            self.nodes.lock().unwrap().get(obj).map(|n| n.1)
        }
        async fn activate(&self, obj: &ObjRef) -> Result<(), String> {
            self.reads.lock().unwrap().push(ObjRef {
                bus: "pressed".into(),
                path: obj.path.clone(),
            });
            Ok(())
        }
    }

    #[tokio::test]
    async fn native_wayland_windows_list_elements_without_positions() {
        let bus = FakeBus::chat();
        // The chat window is at (100, 50): real positions even on Wayland (XWayland).
        let s = snapshot_on(&bus, Limits::default(), None, true).await;
        assert!(s.placed && s.elements.iter().all(|e| e.placed()));
        assert_eq!(s.title.as_deref(), Some("Chat | Asha"));

        // A native Wayland window says it is at (0, 0).
        bus.nodes
            .lock()
            .unwrap()
            .get_mut(&o(":1.5", "/w"))
            .unwrap()
            .1 = [0, 0, 800, 600];
        let s = snapshot_on(&bus, Limits::default(), None, true).await;
        assert!(!s.placed);
        assert!(!s.elements.is_empty() && s.elements.iter().all(|e| !e.placed()));
        // X11 always trusts positions.
        assert!(
            snapshot_on(&bus, Limits::default(), None, false)
                .await
                .placed
        );

        // Pressed by id, after checking it's still the same element.
        let (id, send) = s
            .remembered
            .iter()
            .find(|(_, r)| r.name == "Send")
            .map(|(k, v)| (k.clone(), v.clone()))
            .unwrap();
        activate(&bus, &send).await.unwrap();
        assert!(bus
            .reads
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.bus == "pressed" && r.path == "/send"));
        let mut changed = send.clone();
        changed.name = "Delete".into();
        assert!(activate(&bus, &changed).await.is_err(), "{id}");
    }

    fn rows(s: &Snapshot) -> Vec<(String, String, String)> {
        s.elements
            .iter()
            .map(|e| (e.id.clone(), e.role.clone(), e.name.clone()))
            .collect()
    }

    fn row(id: &str, role: &str, name: &str) -> (String, String, String) {
        (id.into(), role.into(), name.into())
    }

    #[tokio::test]
    async fn lists_the_front_window_with_open_menus_first() {
        let bus = FakeBus::chat();
        let s = snapshot(&bus, Limits::default(), None).await;
        assert_eq!(
            rows(&s),
            vec![
                row("e1", "menu item", "Copy"),
                row("e2", "heading", "Asha"),
                row("e3", "text field", "Message"),
                row("e4", "password field", "PIN"),
                row("e5", "button", "Send"),
                row("e6", "list item", "Aravind"),
                row("e7", "list item (selected)", "Asha"),
            ]
        );
        let msg = &s.elements[2];
        assert!(msg.focused && msg.enabled && !msg.sensitive);
        assert!(s.elements[3].sensitive);
        assert_eq!(s.elements[4].rect, Rect::new(720, 600, 60, 30));
        let reads = bus.reads.lock().unwrap();
        assert!(
            !reads.contains(&o(":1.5", "/pw/in")),
            "nothing inside a password field is read"
        );
        assert!(
            !reads.contains(&o(":1.5", "/secret")),
            "hidden parts are skipped"
        );
        assert!(
            !reads.contains(&o(":1.5", "/old")),
            "closed dialogs are skipped"
        );
        assert!(
            !reads.contains(&o(":1.9", "/b")),
            "other apps' windows are not walked"
        );
        assert_eq!(s.remembered["e5"].obj, o(":1.5", "/send"));
    }

    #[tokio::test]
    async fn hidpi_rects_are_scaled_to_physical_pixels() {
        let bus = FakeBus::chat();
        // The window is 800 toolkit pixels wide and 1600 physical ones.
        let s = snapshot(&bus, Limits::default(), Some(1600)).await;
        assert_eq!(s.scale, 2.0);
        let send = s.elements.iter().find(|e| e.name == "Send").unwrap();
        assert_eq!(send.rect, Rect::new(1440, 1200, 120, 60));
    }

    #[tokio::test]
    async fn no_active_window_means_no_list() {
        let mut bus = FakeBus::chat();
        bus.nodes
            .get_mut()
            .unwrap()
            .get_mut(&o(":1.5", "/w"))
            .unwrap()
            .0
            .states = states(&[state::SHOWING]);
        let s = snapshot(&bus, Limits::default(), None).await;
        assert!(s.elements.is_empty());
    }

    #[tokio::test]
    async fn the_list_is_capped() {
        let bus = FakeBus::chat();
        let s = snapshot(
            &bus,
            Limits {
                max_listed: 2,
                ..Limits::default()
            },
            None,
        )
        .await;
        assert_eq!(
            rows(&s),
            vec![row("e1", "menu item", "Copy"), row("e2", "heading", "Asha")]
        );
    }

    #[tokio::test]
    async fn locate_refuses_an_element_that_changed() {
        let bus = FakeBus::chat();
        let s = snapshot(&bus, Limits::default(), None).await;
        let asha = &s.remembered["e7"];
        assert_eq!(
            locate(&bus, asha, 1.0).await,
            Ok(Rect::new(100, 140, 200, 40))
        );
        // The list reorders: the same row now shows someone else.
        bus.nodes
            .lock()
            .unwrap()
            .get_mut(&o(":1.5", "/i2"))
            .unwrap()
            .0
            .name = "Aravind".into();
        let err = locate(&bus, asha, 1.0).await.unwrap_err();
        assert!(err.contains("changed"), "{err}");
        // It moved but is the same: use the new spot.
        bus.nodes
            .lock()
            .unwrap()
            .get_mut(&o(":1.5", "/i2"))
            .unwrap()
            .0
            .name = "Asha".into();
        bus.nodes
            .lock()
            .unwrap()
            .get_mut(&o(":1.5", "/i2"))
            .unwrap()
            .1 = [100, 180, 200, 40];
        assert_eq!(
            locate(&bus, asha, 1.0).await,
            Ok(Rect::new(100, 180, 200, 40))
        );
        // Gone.
        bus.nodes.lock().unwrap().remove(&o(":1.5", "/i2"));
        assert!(locate(&bus, asha, 1.0).await.is_err());
    }

    #[test]
    fn scale_snaps_and_ignores_shadows() {
        assert_eq!(scale_from(800, Some(852)), 1.0);
        assert_eq!(scale_from(800, Some(1600)), 2.0);
        assert_eq!(scale_from(800, Some(1210)), 1.5);
        assert_eq!(scale_from(0, Some(1600)), 1.0);
        assert_eq!(scale_from(800, None), 1.0);
    }

    #[test]
    fn long_names_are_trimmed() {
        let long = "x".repeat(100);
        assert_eq!(short(&long).chars().count(), 81);
        assert_eq!(short("  Send "), "Send");
    }
}
