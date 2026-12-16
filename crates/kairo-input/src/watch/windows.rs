//! Windows: low-level mouse and keyboard hooks. Windows marks events created
//! with `SendInput` as *injected*; those are Kairo's own and are ignored.
//!
//! Hooks need a message loop on the thread that installed them, so this
//! runs its own thread. The hook procedures are C callbacks, hence `unsafe`.
#![allow(unsafe_code)]

use std::sync::OnceLock;
use std::time::Duration;

use kairo_core::ports::HumanInputEvent;
use kairo_core::{Error, Result};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL,
    WH_MOUSE_LL,
};

use crate::HumanWatcher;

static WATCHER: OnceLock<HumanWatcher> = OnceLock::new();

/// Make coordinates physical pixels on every monitor. Safe to call twice.
pub fn init_dpi_awareness() {
    // SAFETY: plain Win32 call with a constant argument; failure (already set) is harmless.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL, lparam points to a valid MSLLHOOKSTRUCT for the duration of the call.
        let info = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        if info.flags & LLMHF_INJECTED == 0 {
            if let Some(w) = WATCHER.get() {
                w.notify(HumanInputEvent::Mouse);
            }
        }
    }
    // SAFETY: forwarding the same arguments to the next hook, as required.
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn keyboard_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, lparam points to a valid KBDLLHOOKSTRUCT for the duration of the call.
        let info = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if info.flags.0 & LLKHF_INJECTED.0 == 0 {
            if let Some(w) = WATCHER.get() {
                w.notify(HumanInputEvent::Keyboard);
            }
        }
    }
    // SAFETY: as above.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Install the hooks on a background thread with its own message loop.
pub fn spawn(watcher: HumanWatcher) -> Result<()> {
    if WATCHER.set(watcher).is_err() {
        return Ok(()); // already running
    }
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
    std::thread::Builder::new()
        .name("kairo-win-watch".into())
        .spawn(move || {
            // SAFETY: installing global low-level hooks with valid callbacks; they live for the process.
            let hooks = unsafe {
                (
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0),
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0),
                )
            };
            match hooks {
                (Ok(_), Ok(_)) => {
                    let _ = ready_tx.send(Ok(()));
                }
                (Err(e), _) | (_, Err(e)) => {
                    let _ = ready_tx.send(Err(Error::Platform(format!(
                        "could not install input hooks: {e}"
                    ))));
                    return;
                }
            }
            let mut msg = MSG::default();
            // SAFETY: standard message loop on the hook thread.
            unsafe {
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .map_err(|e| Error::Platform(e.to_string()))?;
    ready_rx
        .recv_timeout(Duration::from_secs(3))
        .map_err(|_| Error::Platform("input hooks did not start".into()))?
}
