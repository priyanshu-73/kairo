//! # kairo-capture
//!
//! Kairo's **eyes**. Implements [`kairo_core::ports::ScreenSource`] for each platform:
//!
//! | Platform | Backend |
//! |---|---|
//! | Windows 10/11 | `xcap` (Windows Graphics Capture / GDI) |
//! | Linux X11 | our own `x11rb` backend: RandR 1.5 monitors + one `GetImage` per frame, no pixel conversion |
//! | Linux Wayland | `kairo-portal`: ScreenCast portal + PipeWire stream (feature `wayland`) |
//!
//! Use [`default_source`] to get the right backend automatically, and
//! [`encode::AutoEncoder`] to shrink frames before they go to the AI (PNG, or
//! JPEG when the PNG would be big).

pub mod encode;

#[cfg(windows)]
mod xcap_source;
#[cfg(windows)]
pub use xcap_source::XcapSource;

#[cfg(target_os = "linux")]
mod x11_source;
#[cfg(target_os = "linux")]
pub use x11_source::X11Source;

#[cfg(all(target_os = "linux", feature = "wayland"))]
mod portal_source;
#[cfg(all(target_os = "linux", feature = "wayland"))]
pub use portal_source::PortalSource;

use kairo_core::platform::DisplayServer;
use kairo_core::ports::ScreenSource;
use kairo_core::{Error, Result};

/// Pick the capture backend for this machine.
pub fn default_source() -> Result<Box<dyn ScreenSource>> {
    match DisplayServer::detect() {
        #[cfg(windows)]
        DisplayServer::Windows => Ok(Box::new(XcapSource)),
        #[cfg(target_os = "linux")]
        DisplayServer::X11 => Ok(Box::new(X11Source::connect()?)),
        #[cfg(all(target_os = "linux", feature = "wayland"))]
        DisplayServer::Wayland => Ok(Box::new(PortalSource)),
        DisplayServer::Headless => Err(Error::Unsupported(
            "no graphical session found (are you on SSH?)".into(),
        )),
        #[allow(unreachable_patterns)]
        other => Err(Error::Unsupported(format!(
            "screen capture on {other:?} (this build has no backend for it)"
        ))),
    }
}
