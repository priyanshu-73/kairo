//! # kairo-portal
//!
//! On **Wayland**, apps may not look at the screen or move the mouse on
//! their own. They must ask the desktop through **xdg-desktop-portal**, and
//! the user approves in a dialog. This crate opens *one* portal session that
//! does both jobs, so the user sees a single dialog:
//!
//! - **RemoteDesktop**: pointer and keyboard input (`notify_*` calls);
//! - **ScreenCast** (in the same session): one PipeWire video stream per
//!   monitor, which a background thread turns into [`kairo_core::frame::Frame`]s.
//!
//! The portal returns a *restore token*; we save it so later sessions skip
//! the dialog (if the desktop supports that).
//!
//! On other platforms this crate compiles to nothing useful and every call
//! returns `Unsupported`.

pub mod pointer;
pub mod shortcuts;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(target_os = "linux"))]
mod other {
    use kairo_core::{Error, Result};

    /// Placeholder on non-Linux platforms.
    pub struct PortalSession;

    impl PortalSession {
        /// Always unsupported outside Linux.
        pub async fn shared() -> Result<std::sync::Arc<PortalSession>> {
            Err(Error::Unsupported(
                "desktop portals exist only on Linux".into(),
            ))
        }
    }
}
#[cfg(not(target_os = "linux"))]
pub use other::*;
