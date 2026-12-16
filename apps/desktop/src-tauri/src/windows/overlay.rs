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
    // Click-through must be set after showing (M3): on Linux a never-shown
    // window has no GDK window yet, and setting it here would crash the event loop.
    Ok(())
}

/// Hide the overlay (when idle).
pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}
