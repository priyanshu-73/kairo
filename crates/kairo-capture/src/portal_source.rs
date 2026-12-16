//! Wayland capture: frames from the shared portal session's PipeWire streams.
//! The first call opens the session (the user sees the portal dialog once).

use async_trait::async_trait;
use kairo_core::frame::{Display, DisplayId, Frame};
use kairo_core::ports::ScreenSource;
use kairo_core::Result;
use kairo_portal::PortalSession;

/// Screen capture through xdg-desktop-portal.
#[derive(Debug, Clone, Copy, Default)]
pub struct PortalSource;

#[async_trait]
impl ScreenSource for PortalSource {
    async fn displays(&self) -> Result<Vec<Display>> {
        PortalSession::shared().await?.displays().await
    }

    async fn capture(&self, display: DisplayId) -> Result<Frame> {
        PortalSession::shared().await?.frame(display as usize).await
    }
}
