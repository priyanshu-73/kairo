//! Helpers for Kairo's three windows (declared in `tauri.conf.json`).

pub mod badge;
pub mod onboarding;
pub mod overlay;
pub mod settings;

use tauri::{PhysicalPosition, WebviewWindow};

/// Centre a window on the **primary** monitor (not whichever one GTK picks).
pub fn center_on_primary(w: &WebviewWindow) {
    let (Ok(Some(m)), Ok(size)) = (w.primary_monitor(), w.outer_size()) else {
        let _ = w.center();
        return;
    };
    let (mp, ms) = (m.position(), m.size());
    let x = mp.x + (ms.width as i32 - size.width as i32) / 2;
    let y = mp.y + (ms.height as i32 - size.height as i32) / 3; // a bit above centre, like launchers
    let _ = w.set_position(PhysicalPosition::new(x, y.max(mp.y)));
}
