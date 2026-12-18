//! The tray icon (system tray on Windows, status area on Linux desktops that support it).

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::AppHandle;

use crate::windows;

/// Add Kairo's icon and menu to the tray.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Ask Kairo…", true, None::<&str>)?;
    let badge = MenuItem::with_id(app, "badge", "Show / hide the badge", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop Kairo", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let setup = MenuItem::with_id(app, "setup", "Run setup again…", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Kairo", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &badge, &stop, &settings, &setup, &sep, &quit])?;

    let mut tray = TrayIconBuilder::with_id("kairo")
        .tooltip("Kairo")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => windows::badge::set_open(app, true, true),
            "badge" => windows::badge::toggle_visible(app),
            "stop" => crate::commands::session::stop_now(app),
            "settings" => windows::settings::show(app),
            "setup" => windows::onboarding::show(app),
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
