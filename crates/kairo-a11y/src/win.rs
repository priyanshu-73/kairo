//! Windows: UI Automation on its own thread.
//!
//! UI Automation objects belong to the thread that made them, so one
//! thread owns them all and the async side sends it requests:
//! - **snapshot**: read the foreground window in one call
//!   (`ElementFromHandleBuildCache`, control view, whole subtree) and number
//!   it with the shared rules in [`crate::uia`];
//! - **locate**: read one listed element again, live, right before a click.
//!
//! Kairo runs DPI-aware, so UI Automation rectangles are physical pixels,
//! the same as screenshots and clicks. Adapted from freefall's `win/ax.rs`
//! (<https://github.com/walidboulanouar/freefall>, MIT License,
//! Copyright (c) 2026 Freefall contributors).
#![allow(unsafe_code)] // COM calls; each block says why it's sound.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

use kairo_core::geometry::Rect;
use kairo_core::ports::Element;
use kairo_core::{Error, Result};
use tokio::sync::oneshot;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement,
    TreeScope_Subtree, UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_EditControlTypeId, UIA_HasKeyboardFocusPropertyId,
    UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId,
    UIA_ListItemControlTypeId, UIA_NamePropertyId, UIA_TextControlTypeId, UIA_WindowControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::uia::{self, control, UiaNode};

// The shared module's ids are the SDK's: checked when this compiles.
const _: () = {
    assert!(UIA_ButtonControlTypeId.0 == control::BUTTON);
    assert!(UIA_EditControlTypeId.0 == control::EDIT);
    assert!(UIA_ListItemControlTypeId.0 == control::LIST_ITEM);
    assert!(UIA_TextControlTypeId.0 == control::TEXT);
    assert!(UIA_WindowControlTypeId.0 == control::WINDOW);
};

/// Bounds of one read, so a huge window can't stall Kairo.
const MAX_NODES: usize = 3000;
const MAX_DEPTH: usize = 40;
const MAX_LISTED: usize = 150;
/// How long the async side waits for the UI Automation thread.
const WAIT: Duration = Duration::from_millis(2500);

enum Req {
    Snapshot(oneshot::Sender<Vec<Element>>),
    Locate(
        String,
        oneshot::Sender<std::result::Result<Option<Rect>, String>>,
    ),
    PasswordFocused(oneshot::Sender<Option<bool>>),
}

/// Handle to the UI Automation thread.
pub struct Elements {
    tx: mpsc::Sender<Req>,
}

impl Elements {
    /// Start the thread. `None` if UI Automation isn't available.
    pub fn start() -> Option<Self> {
        let (tx, rx) = mpsc::channel::<Req>();
        let (ready_tx, ready_rx) = mpsc::channel::<bool>();
        std::thread::Builder::new()
            .name("kairo-uia".into())
            .spawn(move || match Worker::new() {
                Ok(mut w) => {
                    let _ = ready_tx.send(true);
                    for req in rx {
                        w.handle(req);
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e, "no UI Automation: using pixels only");
                    let _ = ready_tx.send(false);
                }
            })
            .ok()?;
        ready_rx.recv().ok()?.then_some(Self { tx })
    }

    /// The foreground window's numbered elements.
    pub async fn snapshot(&self) -> Vec<Element> {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Req::Snapshot(tx)).is_err() {
            return Vec::new();
        }
        tokio::time::timeout(WAIT, rx)
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or_default()
    }

    /// Does a password field have the keyboard right now?
    pub async fn password_focused(&self) -> Option<bool> {
        let (tx, rx) = oneshot::channel();
        self.tx.send(Req::PasswordFocused(tx)).ok()?;
        tokio::time::timeout(WAIT, rx).await.ok()?.ok()?
    }

    /// Where a listed element is now, if it's still the same element.
    pub async fn locate(&self, id: &str) -> Result<Option<Rect>> {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Req::Locate(id.to_string(), tx)).is_err() {
            return Ok(None);
        }
        match tokio::time::timeout(WAIT, rx).await {
            Ok(Ok(r)) => r.map_err(Error::Other),
            // No answer in time: fall back to the snapshot's rect.
            _ => Ok(None),
        }
    }
}

/// What was listed, to find it again.
struct Listed {
    element: IUIAutomationElement,
    control_type: i32,
    name: String,
}

struct Worker {
    uia: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    store: Vec<IUIAutomationElement>,
    last: HashMap<String, Listed>,
}

fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("uia: {what}: {e}")
}

impl Worker {
    fn new() -> std::result::Result<Self, String> {
        // SAFETY: COM is initialized once on this thread, which owns every
        // UI Automation object made below and never hands them to another.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(err("COM"))?;
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .map_err(err("CUIAutomation"))?;
            let cache = uia.CreateCacheRequest().map_err(err("cache request"))?;
            for id in [
                UIA_BoundingRectanglePropertyId,
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_HasKeyboardFocusPropertyId,
            ] {
                cache.AddProperty(id).map_err(err("cache property"))?;
            }
            cache
                .SetTreeScope(TreeScope_Subtree)
                .map_err(err("tree scope"))?;
            cache
                .SetTreeFilter(&uia.ControlViewCondition().map_err(err("control view"))?)
                .map_err(err("tree filter"))?;
            Ok(Self {
                uia,
                cache,
                store: Vec::new(),
                last: HashMap::new(),
            })
        }
    }

    fn handle(&mut self, req: Req) {
        match req {
            Req::Snapshot(reply) => {
                let started = std::time::Instant::now();
                let els = self.snapshot().unwrap_or_else(|e| {
                    tracing::debug!(error = %e, "could not read the foreground window");
                    Vec::new()
                });
                tracing::debug!(
                    elements = els.len(),
                    ms = started.elapsed().as_millis() as u64,
                    "read UI Automation"
                );
                let _ = reply.send(els);
            }
            Req::Locate(id, reply) => {
                let _ = reply.send(self.locate(&id));
            }
            Req::PasswordFocused(reply) => {
                // SAFETY: live reads on an element made on this thread.
                let password = unsafe {
                    self.uia
                        .GetFocusedElement()
                        .and_then(|e| e.CurrentIsPassword())
                };
                let _ = reply.send(password.ok().map(|b| b.as_bool()));
            }
        }
    }

    fn snapshot(&mut self) -> std::result::Result<Vec<Element>, String> {
        self.store.clear();
        self.last.clear();
        // SAFETY: plain Win32/UIA calls on this thread's own objects.
        let root = unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_invalid() {
                return Ok(Vec::new());
            }
            self.uia
                .ElementFromHandleBuildCache(hwnd, &self.cache)
                .map_err(err("foreground window"))?
        };
        let tree = self.read(&root, 0);
        let listed = uia::list(&tree, MAX_LISTED);
        let mut out = Vec::with_capacity(listed.len());
        for (handle, el) in listed {
            if let Some(e) = self.store.get(handle) {
                // The role word may say "password field"; keep the SDK id.
                let control_type = find(&tree, handle).map_or(0, |n| n.control_type);
                self.last.insert(
                    el.id.clone(),
                    Listed {
                        element: e.clone(),
                        control_type,
                        name: find(&tree, handle)
                            .map(|n| n.name.clone())
                            .unwrap_or_default(),
                    },
                );
            }
            out.push(el);
        }
        Ok(out)
    }

    /// Copy one cached element (and its children) into a [`UiaNode`].
    fn read(&mut self, e: &IUIAutomationElement, depth: usize) -> UiaNode {
        // SAFETY: cached reads on an element made on this thread.
        unsafe {
            let r = e.CachedBoundingRectangle().unwrap_or_default();
            let password = e.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(true);
            let mut node = UiaNode {
                handle: self.store.len(),
                control_type: e.CachedControlType().map(|c| c.0).unwrap_or(0),
                name: e.CachedName().map(|s| s.to_string()).unwrap_or_default(),
                enabled: e.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(false),
                password,
                offscreen: e.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false),
                focused: e
                    .CachedHasKeyboardFocus()
                    .map(|b| b.as_bool())
                    .unwrap_or(false),
                rect: [r.left, r.top, r.right - r.left, r.bottom - r.top],
                children: Vec::new(),
            };
            self.store.push(e.clone());
            // Nothing inside a password field is read.
            if password || depth >= MAX_DEPTH {
                return node;
            }
            if let Ok(kids) = e.GetCachedChildren() {
                for i in 0..kids.Length().unwrap_or(0) {
                    if self.store.len() >= MAX_NODES {
                        break;
                    }
                    if let Ok(c) = kids.GetElement(i) {
                        node.children.push(self.read(&c, depth + 1));
                    }
                }
            }
            node
        }
    }

    fn locate(&self, id: &str) -> std::result::Result<Option<Rect>, String> {
        let Some(l) = self.last.get(id) else {
            return Ok(None);
        };
        let gone = |_| "it is no longer on screen".to_string();
        // SAFETY: live reads on an element made on this thread.
        let now = unsafe {
            let r = l.element.CurrentBoundingRectangle().map_err(gone)?;
            (
                l.element.CurrentControlType().map_err(gone)?.0,
                l.element.CurrentName().map_err(gone)?.to_string(),
                l.element
                    .CurrentIsOffscreen()
                    .map(|b| b.as_bool())
                    .unwrap_or(false),
                [r.left, r.top, r.right - r.left, r.bottom - r.top],
            )
        };
        uia::same((l.control_type, &l.name), (now.0, &now.1, now.2, now.3)).map(Some)
    }
}

fn find(n: &UiaNode, handle: usize) -> Option<&UiaNode> {
    if n.handle == handle {
        return Some(n);
    }
    n.children.iter().find_map(|c| find(c, handle))
}
