//! # kairo-a11y
//!
//! Reads the **accessibility tree**: the hidden list of buttons, text boxes
//! and links that apps publish for screen readers used by blind people.
//! Kairo uses it to:
//! 1. give the AI a numbered list ("e3: list item Asha, e5: button Send"),
//!    so it can say *click e3* instead of guessing pixels;
//! 2. check, right before clicking e3, that e3 is still Asha (a chat list
//!    that reordered can't make Kairo click Aravind instead);
//! 3. tell the safety engine what is really being clicked ("Send", a
//!    password field…).
//!
//! It also knows **the title of the window in front** (X11 and Windows),
//! e.g. "Chat | Asha | Microsoft Teams", which the safety rules and the
//! question card use.
//!
//! Backends:
//! - **Linux X11**: AT-SPI over D-Bus ([`atspi`], walk rules in [`walk`]).
//! - **Linux Wayland**: the same AT-SPI list. Apps running through XWayland
//!   report real positions. Native Wayland apps only know positions inside
//!   their own window, so their elements are listed without a position and
//!   pressed by id through AT-SPI's own "click" action
//!   ([`A11yTree::activate`]), with no pointer at all.
//! - **Windows**: UI Automation on its own thread ([`uia`] rules, `win.rs`):
//!   the whole foreground window is read in one call.
//!
//! Windows apps (Teams, Chrome, Office) publish UI Automation by default,
//! so nothing needs switching on there.
//!
//! Turning the element list off ([`A11yOptions::read_elements`]) gives
//! pixels only, like before.

use async_trait::async_trait;
use kairo_core::geometry::Rect;
use kairo_core::ports::{A11yTree, Element};
use kairo_core::Result;

#[cfg(target_os = "linux")]
pub mod atspi;
pub mod uia;
pub mod walk;
#[cfg(windows)]
mod win;

/// Choices for [`tree_with`].
#[derive(Debug, Clone, Copy)]
pub struct A11yOptions {
    /// Read buttons and labels from the accessibility tree. On Linux this
    /// also tells the desktop an assistive technology is running, so Chrome,
    /// Electron and GTK 4 apps publish theirs.
    pub read_elements: bool,
}

impl Default for A11yOptions {
    fn default() -> Self {
        Self {
            read_elements: true,
        }
    }
}

/// Pick the accessibility backend for this machine, with default options.
pub fn default_tree() -> Box<dyn A11yTree> {
    tree_with(A11yOptions::default())
}

/// Pick the accessibility backend for this machine.
pub fn tree_with(opts: A11yOptions) -> Box<dyn A11yTree> {
    #[cfg(target_os = "linux")]
    let x11 = x11_title::ActiveWindow::connect();
    #[cfg(target_os = "linux")]
    let wayland = kairo_core::platform::DisplayServer::detect()
        == kairo_core::platform::DisplayServer::Wayland;
    Box::new(Desktop {
        #[cfg(target_os = "linux")]
        elements: (opts.read_elements && (x11.is_some() || wayland))
            .then(|| linux::Elements::new(wayland)),
        #[cfg(target_os = "linux")]
        x11,
        #[cfg(windows)]
        elements: opts.read_elements.then(win_elements).flatten(),
        #[cfg(not(any(target_os = "linux", windows)))]
        _opts: opts,
    })
}

/// The window title everywhere, and the element list where supported.
struct Desktop {
    #[cfg(target_os = "linux")]
    x11: Option<x11_title::ActiveWindow>,
    #[cfg(target_os = "linux")]
    elements: Option<linux::Elements>,
    #[cfg(windows)]
    elements: Option<&'static win::Elements>,
    #[cfg(not(any(target_os = "linux", windows)))]
    _opts: A11yOptions,
}

/// Windows: one UI Automation thread for the whole app, started on first use.
#[cfg(windows)]
fn win_elements() -> Option<&'static win::Elements> {
    static UIA: std::sync::OnceLock<Option<win::Elements>> = std::sync::OnceLock::new();
    UIA.get_or_init(win::Elements::start).as_ref()
}

#[async_trait]
impl A11yTree for Desktop {
    async fn snapshot(&self) -> Result<Vec<Element>> {
        #[cfg(target_os = "linux")]
        if let Some(els) = &self.elements {
            let width = self.x11.as_ref().and_then(|w| w.size()).map(|s| s.0);
            return Ok(els.snapshot(width).await);
        }
        #[cfg(windows)]
        if let Some(els) = self.elements {
            return Ok(els.snapshot().await);
        }
        Ok(Vec::new())
    }

    async fn focused_app(&self) -> Result<Option<String>> {
        #[cfg(target_os = "linux")]
        let title = self
            .x11
            .as_ref()
            .and_then(|w| w.title())
            .or_else(|| self.elements.as_ref().and_then(|e| e.title()));
        #[cfg(windows)]
        let title = win_title::foreground();
        #[cfg(not(any(target_os = "linux", windows)))]
        let title = None;
        Ok(title)
    }

    #[cfg(windows)]
    async fn password_focused(&self) -> Option<bool> {
        self.elements?.password_focused().await
    }

    async fn activate(&self, id: &str) -> Result<bool> {
        #[cfg(target_os = "linux")]
        if let Some(els) = &self.elements {
            return els.activate(id).await;
        }
        let _ = id;
        Ok(false)
    }

    async fn locate(&self, id: &str) -> Result<Option<Rect>> {
        #[cfg(target_os = "linux")]
        if let Some(els) = &self.elements {
            return els.locate(id).await;
        }
        #[cfg(windows)]
        if let Some(els) = self.elements {
            return els.locate(id).await;
        }
        let _ = id;
        Ok(None)
    }
}

/// Linux: AT-SPI, connected on first use, remembering the last list.
#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use kairo_core::geometry::Rect;
    use kairo_core::ports::Element;
    use kairo_core::{Error, Result};
    use tokio::sync::OnceCell;

    use crate::atspi::Dbus;
    use crate::walk::{self, Limits, Remembered};

    pub struct Elements {
        bus: OnceCell<Option<Dbus>>,
        /// The last list: id → object, scale, positions known.
        last: Mutex<(HashMap<String, Remembered>, f64, bool)>,
        /// Front window's name from the last walk.
        title: Mutex<Option<String>>,
        wayland: bool,
    }

    impl Elements {
        pub fn new(wayland: bool) -> Self {
            Self {
                bus: OnceCell::new(),
                last: Mutex::new((HashMap::new(), 1.0, true)),
                title: Mutex::new(None),
                wayland,
            }
        }

        async fn bus(&self) -> Option<&Dbus> {
            self.bus
                .get_or_init(|| async {
                    match Dbus::connect(true).await {
                        Ok(b) => Some(b),
                        Err(err) => {
                            tracing::warn!(error = %err, "no accessibility bus: using pixels only");
                            None
                        }
                    }
                })
                .await
                .as_ref()
        }

        pub async fn snapshot(&self, window_width: Option<u32>) -> Vec<Element> {
            let Some(bus) = self.bus().await else {
                return Vec::new();
            };
            let started = std::time::Instant::now();
            let snap = walk::snapshot_on(bus, Limits::default(), window_width, self.wayland).await;
            tracing::debug!(
                elements = snap.elements.len(),
                ms = started.elapsed().as_millis() as u64,
                "read the accessibility tree"
            );
            *self.last.lock().expect("a11y state") = (snap.remembered, snap.scale, snap.placed);
            *self.title.lock().expect("a11y state") = snap.title;
            snap.elements
        }

        pub async fn locate(&self, id: &str) -> Result<Option<Rect>> {
            let (remembered, scale, placed) = {
                let g = self.last.lock().expect("a11y state");
                (g.0.get(id).cloned(), g.1, g.2)
            };
            if !placed {
                // No positions: it will be pressed by id (which checks it again).
                return Ok(None);
            }
            let (Some(r), Some(bus)) = (remembered, self.bus().await) else {
                return Ok(None);
            };
            walk::locate(bus, &r, scale)
                .await
                .map(Some)
                .map_err(Error::Other)
        }

        /// The front window's name from the last walk.
        pub fn title(&self) -> Option<String> {
            self.title.lock().expect("a11y state").clone()
        }

        pub async fn activate(&self, id: &str) -> Result<bool> {
            let remembered = self.last.lock().expect("a11y state").0.get(id).cloned();
            let (Some(r), Some(bus)) = (remembered, self.bus().await) else {
                return Ok(false);
            };
            walk::activate(bus, &r)
                .await
                .map(|()| true)
                .map_err(|e| Error::Other(format!("element {id} was not pressed: {e}")))
        }
    }
}

/// X11: read `_NET_ACTIVE_WINDOW` from the root window, then its `_NET_WM_NAME`.
#[cfg(target_os = "linux")]
mod x11_title {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, Window};
    use x11rb::rust_connection::RustConnection;

    pub struct ActiveWindow {
        conn: RustConnection,
        root: Window,
        active: u32,
        name: u32,
        utf8: u32,
    }

    impl ActiveWindow {
        /// `None` on Wayland (apps can't see other windows there) or without a display.
        pub fn connect() -> Option<Self> {
            use kairo_core::platform::DisplayServer;
            if DisplayServer::detect() != DisplayServer::X11 {
                return None;
            }
            let (conn, screen) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(screen)?.root;
            let atom = |n: &[u8]| -> Option<u32> {
                Some(conn.intern_atom(false, n).ok()?.reply().ok()?.atom)
            };
            let (active, name, utf8) = (
                atom(b"_NET_ACTIVE_WINDOW")?,
                atom(b"_NET_WM_NAME")?,
                atom(b"UTF8_STRING")?,
            );
            Some(Self {
                conn,
                root,
                active,
                name,
                utf8,
            })
        }

        /// The window in front.
        fn active(&self) -> Option<Window> {
            let r = self
                .conn
                .get_property(false, self.root, self.active, AtomEnum::WINDOW, 0, 1)
                .ok()?
                .reply()
                .ok()?;
            let win = r.value32()?.next().filter(|w| *w != 0);
            win
        }

        /// Width and height of the window in front (physical pixels).
        pub fn size(&self) -> Option<(u32, u32)> {
            let g = self.conn.get_geometry(self.active()?).ok()?.reply().ok()?;
            Some((g.width as u32, g.height as u32))
        }

        pub fn title(&self) -> Option<String> {
            let win = self.active()?;
            let read = |prop: u32, ty: u32| -> Option<String> {
                let p = self
                    .conn
                    .get_property(false, win, prop, ty, 0, 1024)
                    .ok()?
                    .reply()
                    .ok()?;
                let s = String::from_utf8_lossy(&p.value).trim().to_string();
                (!s.is_empty()).then_some(s)
            };
            read(self.name, self.utf8)
                .or_else(|| read(AtomEnum::WM_NAME.into(), AtomEnum::STRING.into()))
        }
    }
}

/// Windows: the title of the foreground window.
#[cfg(windows)]
#[allow(unsafe_code)] // two Win32 calls, see below
mod win_title {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

    pub fn foreground() -> Option<String> {
        // SAFETY: plain Win32 calls with a buffer we own.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_invalid() {
                return None;
            }
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, &mut buf);
            let s = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
            let s = s.trim().to_string();
            (!s.is_empty()).then_some(s)
        }
    }
}

/// The element under a point (smallest wins). Re-exported from `kairo-core`.
pub use kairo_core::ports::element_at;

/// Compact one-line-per-element text for the model prompt:
/// `[e12] button "Save" (100,40 80x24)`.
pub fn to_prompt(elements: &[Element], to_model: impl Fn(Rect) -> Rect) -> String {
    let mut out = String::new();
    for e in elements.iter().filter(|e| e.enabled) {
        if !e.placed() {
            out.push_str(&format!(
                "[{}] {} {:?} (position unknown){}\n",
                e.id,
                e.role,
                e.name,
                if e.focused { " *focused*" } else { "" }
            ));
            continue;
        }
        let r = to_model(e.rect);
        out.push_str(&format!(
            "[{}] {} {:?} ({},{} {}x{}){}\n",
            e.id,
            e.role,
            e.name,
            r.x,
            r.y,
            r.width,
            r.height,
            if e.focused { " *focused*" } else { "" }
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(id: &str, rect: Rect) -> Element {
        Element {
            id: id.into(),
            role: "button".into(),
            name: id.into(),
            rect,
            enabled: true,
            focused: false,
            sensitive: false,
        }
    }

    #[test]
    fn prompt_format() {
        let s = to_prompt(&[el("e1", Rect::new(1, 2, 3, 4))], |r| r);
        assert_eq!(s, "[e1] button \"e1\" (1,2 3x4)\n");
    }
}
