//! X11 and Windows capture through the `xcap` crate.
//!
//! Captures are blocking calls (tens of milliseconds for a full-HD screen),
//! so they run on Tokio's blocking pool.

use async_trait::async_trait;
use kairo_core::frame::{Display, DisplayId, Frame, PixelFormat};
use kairo_core::geometry::{Point, Size};
use kairo_core::ports::ScreenSource;
use kairo_core::{Error, Result};

/// Screen capture with `xcap`.
#[derive(Debug, Clone, Copy, Default)]
pub struct XcapSource;

fn err(e: impl std::fmt::Display) -> Error {
    Error::Platform(format!("screen capture: {e}"))
}

fn list() -> Result<Vec<Display>> {
    let mut out = Vec::new();
    for m in xcap::Monitor::all().map_err(err)? {
        out.push(Display {
            id: m.id().map_err(err)?,
            name: m.name().unwrap_or_default(),
            origin: Point::new(m.x().map_err(err)?, m.y().map_err(err)?),
            size: Size::new(m.width().map_err(err)?, m.height().map_err(err)?),
            scale_factor: m.scale_factor().unwrap_or(1.0) as f64,
            primary: m.is_primary().unwrap_or(false),
        });
    }
    if out.is_empty() {
        return Err(Error::Platform("no monitors found".into()));
    }
    Ok(out)
}

fn grab(id: DisplayId) -> Result<Frame> {
    let monitor = xcap::Monitor::all()
        .map_err(err)?
        .into_iter()
        .find(|m| m.id().ok() == Some(id))
        .ok_or_else(|| Error::Platform(format!("monitor {id} is gone (unplugged?)")))?;
    let img = monitor.capture_image().map_err(err)?;
    let (w, h) = (img.width(), img.height());
    Ok(Frame {
        display: id,
        size: Size::new(w, h),
        stride: w as usize * 4,
        format: PixelFormat::Rgba8,
        data: img.into_raw().into(),
        captured_at: std::time::Instant::now(),
    })
}

#[async_trait]
impl ScreenSource for XcapSource {
    async fn displays(&self) -> Result<Vec<Display>> {
        tokio::task::spawn_blocking(list).await.map_err(err)?
    }

    async fn capture(&self, display: DisplayId) -> Result<Frame> {
        tokio::task::spawn_blocking(move || grab(display))
            .await
            .map_err(err)?
    }
}
