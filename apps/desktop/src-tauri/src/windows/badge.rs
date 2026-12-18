//! The **badge**: Kairo's little jelly blob that floats above your apps.
//!
//! - Drag it anywhere. Kairo remembers where you left it (`badge.json`).
//! - Click it (or press the hotkey) and it opens a small panel to type into.
//!   The panel always opens toward the middle of the screen, so it never
//!   falls off an edge.
//! - While Kairo works the badge folds back into a blob and lets clicks pass
//!   through it, so it can't block what Kairo (or you) is clicking.
//!
//! There is no glowing frame around the screen: the badge alone shows that
//! Kairo is busy.
//!
//! Wayland note: apps can't place their own windows there, so the badge
//! starts wherever the compositor puts it and the panel always opens to the
//! right and down. Dragging still works.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow};

/// Window label from `tauri.conf.json`.
pub const LABEL: &str = "badge";
/// Event telling the badge UI whether its panel is open, and which way.
pub const OPEN_EVENT: &str = "badge://open";

/// Size of the blob's square (logical pixels), including room to wobble.
/// Keep in step with `.cell` in `Badge.svelte`.
const BLOB: f64 = 80.0;
/// Width of the open panel (logical pixels), blob included.
const PANEL_W: f64 = 500.0;
/// Height of the panel when it opens. The page then asks for what it needs
/// (see [`fit`]): empty window space would block clicks on the app below.
const PANEL_H: f64 = 104.0;
const PANEL_MAX_H: f64 = 320.0;
/// Gap from the screen edge for the default spot.
const EDGE: f64 = 28.0;

/// Which way the panel opens from the blob. Sent to the UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Layout {
    /// The panel opens to the left of the blob (blob on the right).
    pub toward_left: bool,
    /// The panel opens upward (blob at the bottom).
    pub toward_up: bool,
}

/// Payload of [`OPEN_EVENT`].
#[derive(Debug, Clone, Serialize)]
pub struct OpenPayload {
    /// Panel open?
    pub open: bool,
    /// Which way it opens.
    #[serde(flatten)]
    pub layout: Layout,
    /// Grows with every change, so the page can ignore one that arrives late.
    pub seq: u64,
}

/// Where the blob is, and whether the panel is open. Managed by Tauri.
#[derive(Default)]
pub struct BadgeState {
    inner: Mutex<Inner>,
    /// Counts window moves, so only the last one of a drag gets saved.
    moves: AtomicU64,
}

#[derive(Default)]
struct Inner {
    /// Top-left corner of the blob's square, in physical pixels.
    anchor: Option<PhysicalPosition<i32>>,
    /// `Some` while the panel is open.
    open: Option<Layout>,
    /// Height of the open panel (logical pixels).
    panel_h: f64,
    /// Window and cursor positions when the current drag started.
    drag_origin: Option<(PhysicalPosition<i32>, PhysicalPosition<f64>)>,
    /// Number of the last state sent to the page.
    seq: u64,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    x: i32,
    y: i32,
}

fn saved_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|d| d.join("badge.json"))
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

fn contains(m: &Monitor, x: i32, y: i32) -> bool {
    let (p, s) = (m.position(), m.size());
    x >= p.x && y >= p.y && x < p.x + s.width as i32 && y < p.y + s.height as i32
}

/// The monitor under a point, else the primary one.
fn monitor_at(w: &WebviewWindow, x: i32, y: i32) -> Option<Monitor> {
    w.available_monitors()
        .ok()
        .and_then(|ms| ms.into_iter().find(|m| contains(m, x, y)))
        .or_else(|| w.primary_monitor().ok().flatten())
}

fn scale(w: &WebviewWindow) -> f64 {
    w.scale_factor().unwrap_or(1.0)
}

fn px(logical: f64, scale: f64) -> i32 {
    (logical * scale).round() as i32
}

/// Default spot: right edge of the primary monitor, a bit below the middle.
fn default_anchor(w: &WebviewWindow) -> PhysicalPosition<i32> {
    let s = scale(w);
    match w.primary_monitor() {
        Ok(Some(m)) => {
            let (p, size) = (m.position(), m.size());
            PhysicalPosition::new(
                p.x + size.width as i32 - px(BLOB + EDGE, s),
                p.y + (size.height as f64 * 0.62) as i32,
            )
        }
        _ => PhysicalPosition::new(200, 200),
    }
}

/// Which way to open so the panel lands toward the middle of the blob's monitor.
fn layout_for(w: &WebviewWindow, anchor: PhysicalPosition<i32>) -> Layout {
    let half = px(BLOB / 2.0, scale(w));
    let (cx, cy) = (anchor.x + half, anchor.y + half);
    let Some(m) = monitor_at(w, cx, cy) else {
        return Layout::default();
    };
    let (p, s) = (m.position(), m.size());
    Layout {
        toward_left: cx > p.x + s.width as i32 / 2,
        toward_up: cy > p.y + s.height as i32 / 2,
    }
}

/// Size and position of the window for a blob at `anchor`.
fn frame(
    w: &WebviewWindow,
    anchor: PhysicalPosition<i32>,
    open: Option<Layout>,
    panel_h: f64,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let s = scale(w);
    let blob = px(BLOB, s);
    match open {
        None => (anchor, PhysicalSize::new(blob as u32, blob as u32)),
        Some(l) => {
            let (pw, ph) = (px(PANEL_W, s), px(panel_h, s));
            let x = if l.toward_left {
                anchor.x + blob - pw
            } else {
                anchor.x
            };
            let y = if l.toward_up {
                anchor.y + blob - ph
            } else {
                anchor.y
            };
            (
                PhysicalPosition::new(x, y),
                PhysicalSize::new(pw as u32, ph as u32),
            )
        }
    }
}

fn apply(w: &WebviewWindow, anchor: PhysicalPosition<i32>, open: Option<Layout>, panel_h: f64) {
    let (pos, size) = frame(w, anchor, open, panel_h);
    let _ = w.set_size(size);
    let _ = w.set_position(pos);
}

/// GTK sizes a window from what its contents ask for, and a web page asks
/// for nothing, so GTK falls back to 200×200 and won't go smaller. Asking
/// for 1×1 lets the badge be its real size (80×80).
#[cfg(target_os = "linux")]
fn allow_small(w: &WebviewWindow) {
    use gtk::prelude::{BinExt, WidgetExt};
    if let Ok(win) = w.gtk_window() {
        if let Some(child) = win.child() {
            child.set_size_request(1, 1);
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn allow_small(_: &WebviewWindow) {}

/// Put the badge where the user last left it (if that spot is still on a
/// screen) and show it. Call once at startup.
pub fn init(app: &AppHandle) {
    let Some(w) = window(app) else { return };
    allow_small(&w);
    let saved = saved_path(app)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
        .map(|s| PhysicalPosition::new(s.x, s.y));
    let half = px(BLOB / 2.0, scale(&w));
    let on_screen = |a: &PhysicalPosition<i32>| {
        w.available_monitors()
            .map(|ms| ms.iter().any(|m| contains(m, a.x + half, a.y + half)))
            .unwrap_or(false)
    };
    let anchor = saved
        .filter(on_screen)
        .unwrap_or_else(|| default_anchor(&w));
    if let Some(st) = app.try_state::<BadgeState>() {
        let mut g = st.inner.lock().expect("badge state");
        g.anchor = Some(anchor);
        g.open = None;
    }
    apply(&w, anchor, None, PANEL_H);
    let _ = w.show();
}

/// Open or close the panel. `focus` puts the keyboard in the text box
/// (don't when just showing a result, so it doesn't steal your typing).
///
/// Runs on the main thread, like everything that holds the badge's lock while
/// asking the window something: the window answers only from that thread, so
/// holding the lock anywhere else could freeze the app.
pub fn set_open(app: &AppHandle, open: bool, focus: bool) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || set_open_now(&app2, open, focus));
}

/// Fold the panel away if it is open. A hidden badge stays hidden.
pub fn fold(app: &AppHandle) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if is_open(&app2) {
            set_open_now(&app2, false, false);
        }
    });
}

fn is_open(app: &AppHandle) -> bool {
    app.try_state::<BadgeState>()
        .is_some_and(|s| s.inner.lock().expect("badge state").open.is_some())
}

fn set_open_now(app: &AppHandle, open: bool, focus: bool) {
    let Some(w) = window(app) else { return };
    let Some(st) = app.try_state::<BadgeState>() else {
        return;
    };
    {
        let mut g = st.inner.lock().expect("badge state");
        // While closed, the window *is* the blob: trust where it is right now
        // (a drag may have just ended, before its spot was saved).
        let live = g
            .open
            .is_none()
            .then(|| w.outer_position().ok())
            .flatten()
            .filter(|p| p.x != 0 || p.y != 0); // Wayland reports 0,0
        let anchor = live.or(g.anchor).unwrap_or_else(|| default_anchor(&w));
        g.anchor = Some(anchor);
        if g.open.is_none() {
            g.panel_h = PANEL_H;
        }
        g.open = open.then(|| layout_for(&w, anchor));
        if open {
            // An open panel must take clicks, even if Kairo is busy.
            let _ = w.set_ignore_cursor_events(false);
        }
        // Resize *and* tell the page while still holding the lock. Two calls
        // at once (a click and "show the result") must reach the window and
        // the page in the same order, or the page can draw the open panel
        // inside the small blob-sized window.
        publish(app, &w, &mut g, anchor);
    }
    let _ = w.show();
    if open && focus {
        let _ = w.set_focus();
    }
}

/// Size the window for the current state and tell the page. Call with the lock held.
fn publish(app: &AppHandle, w: &WebviewWindow, g: &mut Inner, anchor: PhysicalPosition<i32>) {
    apply(w, anchor, g.open, g.panel_h);
    g.seq += 1;
    let layout = g.open.unwrap_or_else(|| layout_for(w, anchor));
    let _ = app.emit_to(
        LABEL,
        OPEN_EVENT,
        OpenPayload {
            open: g.open.is_some(),
            layout,
            seq: g.seq,
        },
    );
}

/// The page saw a window size that doesn't match the panel state: size the
/// window again and resend the state, so the two agree.
pub fn sync(app: &AppHandle) {
    let (Some(w), Some(st)) = (window(app), app.try_state::<BadgeState>()) else {
        return;
    };
    let mut g = st.inner.lock().expect("badge state");
    let Some(anchor) = g.anchor else { return };
    tracing::debug!(open = g.open.is_some(), "badge resynced");
    publish(app, &w, &mut g, anchor);
}

/// The page measured its open panel: make the window just as tall.
pub fn fit(app: &AppHandle, height: f64) {
    let (Some(w), Some(st)) = (window(app), app.try_state::<BadgeState>()) else {
        return;
    };
    let mut g = st.inner.lock().expect("badge state");
    let height = height.clamp(BLOB, PANEL_MAX_H);
    let (Some(anchor), Some(layout)) = (g.anchor, g.open) else {
        return;
    };
    if (g.panel_h - height).abs() >= 1.0 {
        g.panel_h = height;
        apply(&w, anchor, Some(layout), height);
    }
}

/// Hotkey: open the panel (and focus it), or close it if it's open.
pub fn toggle(app: &AppHandle) {
    let open = is_open(app);
    let visible = window(app)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    set_open(app, !(open && visible), true);
}

/// Tray: show the badge if hidden, hide it if shown.
pub fn toggle_visible(app: &AppHandle) {
    let Some(w) = window(app) else { return };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
    } else {
        set_open(app, false, false);
    }
}

/// The window moved (a drag, or the panel opening). Once it has been still
/// for a moment, remember where the blob is.
pub fn on_moved(app: &AppHandle) {
    let Some(st) = app.try_state::<BadgeState>() else {
        return;
    };
    let id = st.moves.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let last = app
            .try_state::<BadgeState>()
            .map(|s| s.moves.load(Ordering::Relaxed));
        if last == Some(id) {
            let app2 = app.clone();
            let _ = app.run_on_main_thread(move || moved(&app2));
        }
    });
}

/// Remember where the blob is now.
fn moved(app: &AppHandle) {
    let Some(w) = window(app) else { return };
    let Ok(pos) = w.outer_position() else { return };
    let Some(st) = app.try_state::<BadgeState>() else {
        return;
    };
    let anchor = {
        let mut g = st.inner.lock().expect("badge state");
        let s = scale(&w);
        let blob = px(BLOB, s);
        // Undo the panel offset to find the blob's own corner.
        let anchor = match g.open {
            None => pos,
            Some(l) => PhysicalPosition::new(
                if l.toward_left {
                    pos.x + px(PANEL_W, s) - blob
                } else {
                    pos.x
                },
                if l.toward_up {
                    pos.y + px(g.panel_h, s) - blob
                } else {
                    pos.y
                },
            ),
        };
        g.anchor = Some(anchor);
        anchor
    };
    if let Some(path) = saved_path(app) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec(&Saved {
            x: anchor.x,
            y: anchor.y,
        }) {
            match std::fs::write(&path, json) {
                Ok(()) => tracing::info!(x = anchor.x, y = anchor.y, "badge spot saved"),
                Err(e) => tracing::warn!(error = %e, "could not save the badge spot"),
            }
        }
    }
}

/// A drag starts. Returns `false` on Wayland, where apps can't place their
/// own windows and the system drag must be used instead.
pub fn drag_start(app: &AppHandle) -> bool {
    use kairo_core::platform::DisplayServer;
    if DisplayServer::detect() == DisplayServer::Wayland {
        return false;
    }
    let (Some(w), Some(st)) = (window(app), app.try_state::<BadgeState>()) else {
        return false;
    };
    let (Ok(pos), Ok(cursor)) = (w.outer_position(), app.cursor_position()) else {
        return false;
    };
    st.inner.lock().expect("badge state").drag_origin = Some((pos, cursor));
    true
}

/// Follow the pointer. The real cursor position comes from the system:
/// the page's own coordinates go stale while its window is moving.
pub fn drag_move(app: &AppHandle) {
    let (Some(w), Some(st)) = (window(app), app.try_state::<BadgeState>()) else {
        return;
    };
    let origin = st.inner.lock().expect("badge state").drag_origin;
    if let (Some((pos, start)), Ok(now)) = (origin, app.cursor_position()) {
        let _ = w.set_position(PhysicalPosition::new(
            pos.x + (now.x - start.x).round() as i32,
            pos.y + (now.y - start.y).round() as i32,
        ));
    }
}

/// Let clicks pass through the blob (while Kairo works) or not.
pub fn set_passthrough(app: &AppHandle, on: bool) {
    if let Some(w) = window(app) {
        let _ = w.set_ignore_cursor_events(on);
    }
}
