//! # kairo-input
//!
//! Kairo's **hands**, and its **ears for your hands**.
//!
//! - [`default_sink`] returns a [`kairo_core::ports::InputSink`] that moves the mouse and types.
//! - [`HumanWatcher`] tells Kairo when *you* touch the mouse or keyboard, so it
//!   can stop right away. [`start_watching`] plugs in the platform hook.
//!
//! | Platform | Sending input | Watching for human input |
//! |---|---|---|
//! | Windows | `enigo` (SendInput) | low-level hooks, skipping events flagged *injected* |
//! | X11 | `enigo` (XTest) | XInput2 raw events, skipping the XTEST devices |
//! | Wayland | RemoteDesktop portal (`kairo-portal`) | the mouse only: the screen-sharing portal reports the pointer, and a pointer Kairo didn't move means you did |

pub mod keys;

#[cfg(any(windows, target_os = "linux"))]
mod enigo_sink;
#[cfg(any(windows, target_os = "linux"))]
pub use enigo_sink::EnigoSink;

#[cfg(all(target_os = "linux", feature = "wayland"))]
mod portal_sink;
#[cfg(all(target_os = "linux", feature = "wayland"))]
pub use portal_sink::PortalSink;

mod watch;

use std::time::Duration;

use kairo_core::platform::DisplayServer;
use kairo_core::ports::{HumanInputEvent, HumanInputWatcher, InputSink};
use kairo_core::{Error, Result};
use tokio::sync::broadcast;

/// How Kairo moves the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputOptions {
    /// Time a pointer move takes, so you can follow it. Zero = jump.
    pub move_duration: Duration,
}

impl Default for InputOptions {
    fn default() -> Self {
        Self {
            move_duration: Duration::from_millis(110),
        }
    }
}

/// Pick the input backend for this machine, with default options.
pub fn default_sink() -> Result<Box<dyn InputSink>> {
    sink_with(InputOptions::default())
}

/// Pick the input backend for this machine.
pub fn sink_with(opts: InputOptions) -> Result<Box<dyn InputSink>> {
    match DisplayServer::detect() {
        #[cfg(any(windows, target_os = "linux"))]
        DisplayServer::Windows | DisplayServer::X11 => Ok(Box::new(EnigoSink::start(opts)?)),
        #[cfg(all(target_os = "linux", feature = "wayland"))]
        DisplayServer::Wayland => Ok(Box::new(PortalSink::new(opts))),
        DisplayServer::Headless => Err(Error::Unsupported(
            "no graphical session found (are you on SSH?)".into(),
        )),
        #[allow(unreachable_patterns)]
        other => Err(Error::Unsupported(format!(
            "input on {other:?} (this build has no backend for it)"
        ))),
    }
}

/// Call once at startup. On Windows this makes coordinates physical pixels
/// (per-monitor DPI awareness). Elsewhere it does nothing.
pub fn init_platform() {
    #[cfg(windows)]
    watch::windows::init_dpi_awareness();
}

/// Start the platform hook that feeds `watcher`. Returns `Ok(false)` where
/// the platform doesn't allow it: Kairo then relies on the kill switch. On
/// Wayland only the mouse is noticed, and only once the portal session is
/// open and reports the pointer (GNOME and KDE do).
pub fn start_watching(watcher: &HumanWatcher) -> Result<bool> {
    match DisplayServer::detect() {
        #[cfg(target_os = "linux")]
        DisplayServer::X11 => watch::x11::spawn(watcher.clone()).map(|()| true),
        #[cfg(all(target_os = "linux", feature = "wayland"))]
        DisplayServer::Wayland => watch::wayland::spawn(watcher.clone()).map(|()| true),
        #[cfg(windows)]
        DisplayServer::Windows => watch::windows::spawn(watcher.clone()).map(|()| true),
        _ => Ok(false),
    }
}

/// Broadcasts [`HumanInputEvent`]s. Platform hooks call [`HumanWatcher::notify`];
/// the agent loop calls `subscribe()`.
#[derive(Debug, Clone)]
pub struct HumanWatcher {
    tx: broadcast::Sender<HumanInputEvent>,
}

impl Default for HumanWatcher {
    fn default() -> Self {
        let (tx, _) = broadcast::channel(64);
        Self { tx }
    }
}

impl HumanWatcher {
    /// Report that the human did something. Ignored if nobody is listening.
    /// Keys are ignored while you hold the talk shortcut, and just after you
    /// let go (see [`talk_key`]): Kairo starts working while you still hold
    /// it, and holding or releasing it isn't you taking over.
    ///
    /// A key press counts only after [`KEY_SETTLE`]: pressing the talk
    /// shortcut (Alt, then Space) reaches this watcher a moment *before*
    /// Kairo knows it is the shortcut, and must not stop the running task.
    pub fn notify(&self, e: HumanInputEvent) {
        if e != HumanInputEvent::Keyboard {
            let _ = self.tx.send(e);
            return;
        }
        if talk_key_active(std::time::Instant::now()) {
            return;
        }
        // One check at a time: held keys repeat.
        if KEY_PENDING.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(KEY_SETTLE);
            KEY_PENDING.store(false, std::sync::atomic::Ordering::SeqCst);
            if !talk_key_active(std::time::Instant::now()) {
                let _ = tx.send(HumanInputEvent::Keyboard);
            }
        });
    }
}

/// How long a key press waits before it counts as you taking over, in case
/// it is the start of the talk shortcut. The mouse never waits.
const KEY_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

static KEY_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Keys pressed this soon after letting go of the talk shortcut still belong
/// to it (Windows reports the release of each key).
const TALK_KEY_AFTER: std::time::Duration = std::time::Duration::from_millis(500);

/// The talk shortcut: held, or when it was let go.
#[derive(Debug, Clone, Copy)]
enum TalkKey {
    Up(Option<std::time::Instant>),
    Held,
}

static TALK_KEY: std::sync::Mutex<TalkKey> = std::sync::Mutex::new(TalkKey::Up(None));

/// Tell the watcher the talk shortcut (hold to talk) went down (`true`) or
/// up (`false`). While it is held, and for a moment after, keyboard events
/// don't count as you taking over; the mouse always does.
pub fn talk_key(held: bool) {
    let mut k = TALK_KEY.lock().unwrap_or_else(|e| e.into_inner());
    *k = if held {
        TalkKey::Held
    } else {
        TalkKey::Up(Some(std::time::Instant::now()))
    };
}

fn talk_key_active(now: std::time::Instant) -> bool {
    match *TALK_KEY.lock().unwrap_or_else(|e| e.into_inner()) {
        TalkKey::Held => true,
        TalkKey::Up(Some(at)) => now.saturating_duration_since(at) < TALK_KEY_AFTER,
        TalkKey::Up(None) => false,
    }
}

impl HumanInputWatcher for HumanWatcher {
    fn subscribe(&self) -> broadcast::Receiver<HumanInputEvent> {
        self.tx.subscribe()
    }
}

/// Points along a straight line from `from` to `to`, eased so the motion
/// starts and ends gently. Always ends exactly at `to`.
pub fn glide(from: (i32, i32), to: (i32, i32), steps: u32) -> Vec<(i32, i32)> {
    let steps = steps.max(1);
    (1..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let e = t * t * (3.0 - 2.0 * t); // smoothstep
            (
                from.0 + ((to.0 - from.0) as f64 * e).round() as i32,
                from.1 + ((to.1 - from.1) as f64 * e).round() as i32,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_talk_key_is_not_a_takeover_but_the_mouse_is() {
        let w = HumanWatcher::default();
        let mut rx = w.subscribe();
        talk_key(true);
        w.notify(HumanInputEvent::Keyboard);
        w.notify(HumanInputEvent::Mouse);
        w.notify(HumanInputEvent::KillSwitch);
        talk_key(false);
        w.notify(HumanInputEvent::Keyboard); // the release itself
        assert_eq!(rx.try_recv().unwrap(), HumanInputEvent::Mouse);
        assert_eq!(rx.try_recv().unwrap(), HumanInputEvent::KillSwitch);
        assert!(rx.try_recv().is_err());
        // Later, typing is you again, once the key has settled.
        assert!(!talk_key_active(std::time::Instant::now() + TALK_KEY_AFTER));
        std::thread::sleep(TALK_KEY_AFTER);
        w.notify(HumanInputEvent::Keyboard);
        assert!(rx.try_recv().is_err(), "not yet: it may be the shortcut");
        std::thread::sleep(KEY_SETTLE * 2);
        assert_eq!(rx.try_recv().unwrap(), HumanInputEvent::Keyboard);
        // Alt, then the talk shortcut a moment later: not a takeover.
        w.notify(HumanInputEvent::Keyboard);
        talk_key(true);
        std::thread::sleep(KEY_SETTLE * 2);
        assert!(rx.try_recv().is_err());
        talk_key(false);
    }

    #[test]
    fn subscribers_hear_human_input() {
        let w = HumanWatcher::default();
        let mut rx = w.subscribe();
        w.notify(HumanInputEvent::Mouse);
        assert_eq!(rx.try_recv().unwrap(), HumanInputEvent::Mouse);
    }

    #[test]
    fn glide_ends_on_target_and_moves_monotonically() {
        let path = glide((0, 0), (100, -50), 8);
        assert_eq!(path.len(), 8);
        assert_eq!(*path.last().unwrap(), (100, -50));
        assert!(path
            .windows(2)
            .all(|w| w[1].0 >= w[0].0 && w[1].1 <= w[0].1));
    }
}
