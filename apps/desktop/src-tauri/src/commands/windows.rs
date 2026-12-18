//! Window commands for the UI.

use tauri::AppHandle;

use crate::windows::badge;

/// Open or close the badge's type-in panel.
#[tauri::command]
pub fn badge_set_open(app: AppHandle, open: bool, focus: bool) {
    badge::set_open(&app, open, focus);
}

/// The page saw a window size that doesn't match the panel state: fix it.
#[tauri::command]
pub fn badge_sync(app: AppHandle) {
    badge::sync(&app);
}

/// The open panel needs this much height (logical pixels).
#[tauri::command]
pub fn badge_fit(app: AppHandle, height: f64) {
    badge::fit(&app, height);
}

/// A drag of the badge starts. `false` means the system must move it (Wayland).
#[tauri::command]
pub fn badge_drag_start(app: AppHandle) -> bool {
    badge::drag_start(&app)
}

/// Move the badge to follow the pointer.
#[tauri::command]
pub fn badge_drag_move(app: AppHandle) {
    badge::drag_move(&app);
}

/// Let clicks pass through the badge (while Kairo works) or not.
#[tauri::command]
pub fn badge_passthrough(app: AppHandle, on: bool) {
    badge::set_passthrough(&app, on);
}

/// Open Settings (gear button).
#[tauri::command]
pub fn open_settings(app: AppHandle) {
    crate::windows::settings::show(&app);
}

/// Key pages the setup guide may open in the browser. Only these: the page
/// can't be talked into opening anything else.
const KEY_PAGES: &[&str] = &[
    "https://build.nvidia.com/settings/api-keys",
    "https://console.anthropic.com/settings/keys",
    "https://platform.openai.com/api-keys",
    "https://aistudio.google.com/apikey",
    "https://openrouter.ai/keys",
    "https://console.groq.com/keys",
    "https://console.x.ai",
    "https://console.mistral.ai/api-keys",
    "https://platform.deepseek.com/api_keys",
    "https://api.together.ai/settings/api-keys",
    "https://fireworks.ai/account/api-keys",
    "https://ollama.com/download",
    "https://lmstudio.ai",
];

/// Open one of the known key pages in the default browser.
#[tauri::command]
pub fn open_key_page(url: String) -> Result<(), String> {
    if !KEY_PAGES.contains(&url.as_str()) {
        return Err("Kairo only opens the API key pages it knows.".into());
    }
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(&url).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&url).spawn();
    r.map(|_| ())
        .map_err(|e| format!("Couldn't open the browser: {e}. Go to {url} yourself."))
}
