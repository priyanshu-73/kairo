//! The **overlay**: a see-through window over all your monitors, where
//! Kairo draws circles, arrows, its "ghost" pointer and confirmation countdowns.
//!
//! Mouse clicks pass straight through it to your apps ("click-through"),
//! so it can never get in your way.
//!
//! Wayland note: on GNOME a normal window can't be forced above everything
//! or placed across monitors. KDE, Sway and Hyprland support "layer-shell",
//! used in M3. See docs/WAYLAND.md.

use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize};

/// Window label from `tauri.conf.json`.
pub const LABEL: &str = "overlay";

/// Stretch the overlay over the bounding box of every monitor.
pub fn cover_all_monitors(app: &AppHandle) -> tauri::Result<()> {
    let Some(w) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    let monitors = w.available_monitors()?;
    if monitors.is_empty() {
        return Ok(());
    }
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for m in &monitors {
        let p = m.position();
        let s = m.size();
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x + s.width as i32);
        y1 = y1.max(p.y + s.height as i32);
    }
    w.set_position(PhysicalPosition::new(x0, y0))?;
    w.set_size(PhysicalSize::new((x1 - x0) as u32, (y1 - y0) as u32))?;
    // Click-through must be set after showing: on Linux a never-shown
    // window has no GDK window yet, and setting it here would crash the event loop.
    Ok(())
}

/// Show the overlay over every monitor, click-through and never focused,
/// so typing still goes to your app. Called when a task starts.
pub fn show(app: &AppHandle) {
    let app2 = app.clone();
    // GTK must be asked from the main thread.
    let _ = app.run_on_main_thread(move || show_now(&app2));
}

fn show_now(app: &AppHandle) {
    let Some(w) = app.get_webview_window(LABEL) else {
        return;
    };
    if !can_be_see_through(&w) {
        // Without a compositor a "transparent" window paints black over the
        // whole screen. Kairo then shows its words in the badge only.
        tracing::warn!("no desktop compositor: overlay drawings are off");
        return;
    }
    if let Err(e) = cover_all_monitors(app) {
        tracing::warn!(error = %e, "overlay: could not cover the monitors");
    }
    let _ = w.set_focusable(false);
    if w.show().is_err() {
        return;
    }
    let _ = w.set_ignore_cursor_events(true);
    let _ = w.set_always_on_top(true);
    // Showing can raise the window above the badge: put the badge back on top.
    if let Some(b) = app.get_webview_window(super::badge::LABEL) {
        let _ = b.set_always_on_top(true);
    }
}

/// Can windows be see-through here? Always on Windows and Wayland; on X11
/// only with a compositor (GNOME, KDE and most desktops run one).
#[cfg(target_os = "linux")]
fn can_be_see_through(w: &tauri::WebviewWindow) -> bool {
    use gtk::prelude::WidgetExt;
    w.gtk_window()
        .ok()
        .and_then(|g| g.screen())
        .is_none_or(|s| s.is_composited())
}

#[cfg(not(target_os = "linux"))]
fn can_be_see_through(_w: &tauri::WebviewWindow) -> bool {
    true
}

/// Hide the overlay (kill switch, or nothing left to show).
pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}
