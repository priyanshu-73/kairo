//! Kairo desktop entry point. All the real setup lives in `lib.rs`.

// Hide the extra console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    kairo_desktop_lib::run();
}
