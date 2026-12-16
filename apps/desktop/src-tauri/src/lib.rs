//! # kairo-desktop
//!
//! The Tauri shell that wires Kairo together:
//! - a **tray icon** (menu: open command bar, settings, quit);
//! - **global hotkeys**: open the badge's panel, plus a kill switch that always stops Kairo;
//! - three **windows**: the jelly badge (click it to type), the see-through overlay and Settings;
//! - **commands** the web UI can call (save settings, store API keys, test a connection, run a task).

mod commands;
mod confirm;
mod error;
mod hotkeys;
mod settings;
mod state;
mod tray;
mod windows;

use tauri::Manager;

/// Bring up the right window: Settings until a provider is set up, else the badge's panel.
fn show_main(app: &tauri::AppHandle) {
    let first_run = app
        .try_state::<state::AppState>()
        .and_then(|s| s.settings.try_lock().ok().map(|g| g.profiles.is_empty()))
        .unwrap_or(false);
    if first_run {
        windows::settings::show(app);
    } else {
        windows::badge::set_open(app, true, true);
    }
}

/// Start the app. Called from `main.rs`.
pub fn run() {
    kairo_telemetry::init(kairo_telemetry::LogFormat::Pretty);
    kairo_input::init_platform();

    tauri::Builder::default()
        // Must be first: launching Kairo again just brings up its window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(hotkeys::plugin())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Moved(_) = event {
                if window.label() == windows::badge::LABEL {
                    windows::badge::on_moved(window.app_handle());
                }
            }
        })
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let state = state::AppState::load(config_dir)?;
            // `setup` runs before the async runtime is busy, so a blocking read is fine here.
            let (hotkey, kill_switch, first_run) = {
                let s = state.settings.blocking_lock();
                (
                    s.hotkey.clone(),
                    s.kill_switch.clone(),
                    s.profiles.is_empty(),
                )
            };
            match kairo_input::start_watching(&state.human) {
                Ok(true) => tracing::info!(
                    "human-input watcher running: your mouse/keyboard interrupts Kairo"
                ),
                Ok(false) => tracing::warn!(
                    "this desktop doesn't let apps watch input; use the kill switch to stop Kairo"
                ),
                Err(e) => tracing::warn!(error = %e, "could not start the human-input watcher"),
            }
            app.manage(state);
            app.manage(windows::badge::BadgeState::default());

            tray::create(app.handle())?;
            windows::overlay::cover_all_monitors(app.handle())?;
            let failed = hotkeys::register(app.handle(), &hotkey, &kill_switch)?;

            // The badge is always there; Settings opens on first run.
            windows::badge::init(app.handle());
            if first_run {
                windows::settings::show(app.handle());
            }
            if !failed.is_empty() {
                use tauri::Emitter;
                let msg = format!(
                    "Another app already uses the shortcut for: {}. Pick a different one in Settings → Shortcuts.",
                    failed.join(", ")
                );
                let handle = app.handle().clone();
                // Give the windows a moment to load before telling them.
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                    let _ = handle.emit(commands::session::MESSAGE_EVENT, msg);
                });
            }
            tracing::info!("Kairo is ready");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::set_api_key,
            commands::settings::delete_api_key,
            commands::settings::has_api_key,
            commands::settings::test_connection,
            commands::settings::get_active_model,
            commands::session::submit_command,
            commands::session::kill_switch,
            commands::session::answer_confirm,
            commands::session::get_session_state,
            commands::windows::badge_set_open,
            commands::windows::badge_sync,
            commands::windows::badge_passthrough,
            commands::windows::badge_drag_start,
            commands::windows::badge_drag_move,
            commands::windows::open_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Kairo");
}
