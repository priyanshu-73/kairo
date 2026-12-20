//! # kairo-desktop
//!
//! The Tauri shell that wires Kairo together:
//! - a **tray icon** (menu: open command bar, settings, quit);
//! - **global hotkeys**: open the badge's panel, plus a kill switch that always stops Kairo;
//! - four **windows**: the jelly badge (click it to type), the see-through overlay, Settings
//!   and first-run setup (`onboarding.rs`);
//! - **commands** the web UI can call (save settings, store API keys, test a connection, run a task).

mod commands;
mod confirm;
mod error;
mod hotkeys;
mod memory;
mod onboarding;
mod settings;
mod speech_model;
mod state;
mod tray;
mod voice;
mod windows;

use tauri::Manager;

/// Bring up the right window: setup until it is finished, else the badge's panel.
fn show_main(app: &tauri::AppHandle) {
    let first_run = app
        .try_state::<state::AppState>()
        .and_then(|s| s.settings.try_lock().ok().map(|g| !g.onboarded))
        .unwrap_or(false);
    if first_run {
        windows::onboarding::show(app);
    } else {
        windows::badge::set_open(app, true, true);
    }
}

/// Start the app. Called from `main.rs`.
pub fn run() {
    kairo_input::init_platform();

    tauri::Builder::default()
        // Must be first: launching Kairo again just brings up its window.
        // `kairo-desktop --toggle` opens or closes the panel and
        // `kairo-desktop --stop` works like the kill switch, for desktops
        // where apps can't have global shortcuts (docs/WAYLAND.md).
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().skip(1).any(|a| a == "--stop") {
                commands::session::stop_now(app);
            } else if args.iter().skip(1).any(|a| a == "--toggle") {
                windows::badge::toggle(app);
            } else {
                show_main(app);
            }
        }))
        .plugin(hotkeys::plugin())
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::Moved(_) if window.label() == windows::badge::LABEL => {
                windows::badge::on_moved(window.app_handle());
            }
            // Never let a window really close: a closed (destroyed) window
            // can't be opened again, and without the badge Kairo would keep
            // running with nothing to click. Alt+F4 folds the badge's panel,
            // leaves the overlay alone, and hides Settings and setup. To quit
            // Kairo, use the tray.
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                match window.label() {
                    windows::badge::LABEL => windows::badge::fold(window.app_handle()),
                    windows::overlay::LABEL => {}
                    _ => {
                        let _ = window.hide();
                    }
                }
            }
            _ => {}
        })
        .setup(|app| {
            // `--stop` with no Kairo running: there is nothing to stop, so
            // don't start one either.
            if std::env::args().skip(1).any(|a| a == "--stop") {
                app.handle().exit(0);
                return Ok(());
            }
            // Here, not earlier: a second launch never gets this far, so it
            // can't move the running Kairo's log aside.
            // Timings and errors only: never screen contents, typed text or keys.
            match kairo_telemetry::default_log_file() {
                Some(f) => kairo_telemetry::init_with_file(&f),
                None => kairo_telemetry::init(kairo_telemetry::LogFormat::Pretty),
            }
            let config_dir = app.path().app_config_dir()?;
            let state = state::AppState::load(config_dir)?;
            // `setup` runs before the async runtime is busy, so a blocking read is fine here.
            let (hotkey, kill_switch, first_run) = {
                let s = state.settings.blocking_lock();
                (
                    s.hotkey.clone(),
                    s.kill_switch.clone(),
                    !s.onboarded,
                )
            };
            match kairo_input::start_watching(&state.human) {
                Ok(true) => tracing::info!(
                    "human-input watcher running: your mouse (and on X11 and Windows, keyboard) interrupts Kairo"
                ),
                Ok(false) => tracing::warn!(
                    "this desktop doesn't let apps watch input; use the kill switch to stop Kairo"
                ),
                Err(e) => tracing::warn!(error = %e, "could not start the human-input watcher"),
            }
            app.manage(state);
            app.manage(windows::badge::BadgeState::default());
            app.manage(voice::Voice::default());
            // Only now create the windows (`"create": false` in tauri.conf.json).
            // On Windows a page starts running while the windows are still being
            // made. If the state above didn't exist yet, its first calls would
            // fail and it would never hear about tasks: no glow, no folding.
            for config in &app.config().app.windows {
                tauri::WebviewWindowBuilder::from_config(app.handle(), config)?.build()?;
            }
            voice::warm_up(app.handle());

            tray::create(app.handle())?;
            windows::overlay::cover_all_monitors(app.handle())?;
            let failed = hotkeys::register(app.handle(), &hotkey, &kill_switch);
            #[cfg(target_os = "linux")]
            hotkeys::start_portal(app.handle(), &hotkey, &kill_switch);

            // The badge is always there; setup opens until it is finished.
            windows::badge::init(app.handle());
            if first_run {
                windows::onboarding::show(app.handle());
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
            commands::session::queued_count,
            commands::session::voice_start,
            commands::session::voice_stop,
            commands::session::voice_cancel,
            commands::session::speech_models,
            commands::session::download_speech_model,
            commands::windows::badge_set_open,
            commands::windows::badge_sync,
            commands::windows::badge_fit,
            commands::windows::badge_passthrough,
            commands::windows::badge_drag_start,
            commands::windows::badge_drag_move,
            commands::windows::open_settings,
            commands::windows::open_key_page,
            commands::onboarding::onboarding_info,
            commands::onboarding::set_onboarding_step,
            commands::onboarding::accept_consent,
            commands::onboarding::finish_onboarding,
            commands::onboarding::open_onboarding,
            commands::onboarding::check_and_save_key,
            commands::onboarding::cloud_speech_models,
            commands::onboarding::check_setup,
            commands::onboarding::play_test_reply,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Kairo");
}
