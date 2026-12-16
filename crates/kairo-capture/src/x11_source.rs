//! X11 capture with `x11rb`.
//!
//! - One persistent connection (no reconnect per frame).
//! - Monitors from RandR 1.5 (`GetMonitors`), in root-window pixels.
//! - One `GetImage` (ZPixmap) per frame. On 24/32-bit visuals the reply is
//!   already B,G,R,X bytes, so the frame is used as-is: no per-pixel work.
//! - **Blank screens:** an all-black frame almost always means the screen is
//!   asleep or locked (a blanked GNOME screen stops painting). Kairo retries
//!   once, then stops with a clear message instead of acting blind.
//! - **Portal mode (opt-in):** on the rare X11 desktop whose compositor never
//!   exposes pixels to `GetImage`, set `KAIRO_X11_CAPTURE=portal` to read
//!   frames from the ScreenCast portal instead (one "Share screen" dialog).
//!   Input still goes through XTest.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use kairo_core::frame::{Display, DisplayId, Frame, PixelFormat};
use kairo_core::geometry::{Point, Size};
use kairo_core::ports::ScreenSource;
use kairo_core::{Error, Result};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, ImageOrder, Window};
use x11rb::rust_connection::RustConnection;

fn err(e: impl std::fmt::Display) -> Error {
    Error::Platform(format!("X11 capture: {e}"))
}

struct Inner {
    conn: RustConnection,
    root: Window,
}

/// Screen capture on X11.
#[derive(Clone)]
pub struct X11Source {
    inner: Arc<Mutex<Inner>>,
    /// Read frames from the ScreenCast portal instead of `GetImage` (`KAIRO_X11_CAPTURE=portal`).
    portal: bool,
}

/// True if (nearly) every sampled pixel is black.
pub fn is_blank(f: &Frame) -> bool {
    let (w, h) = (f.size.width as usize, f.size.height as usize);
    let mut lit = 0usize;
    // Every 3rd pixel: catches sparse text on a dark terminal.
    for y in (0..h).step_by(3) {
        for x in (0..w).step_by(3) {
            let i = y * f.stride + x * 4;
            if let Some(px) = f.data.get(i..i + 3) {
                lit += (px.iter().any(|&c| c > 8)) as usize;
            }
        }
    }
    lit == 0
}

impl X11Source {
    /// Connect to the display in `$DISPLAY`.
    pub fn connect() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None).map_err(err)?;
        let root = conn.setup().roots[screen].root;
        Ok(Self {
            inner: Arc::new(Mutex::new(Inner { conn, root })),
            portal: std::env::var("KAIRO_X11_CAPTURE")
                .is_ok_and(|v| v.eq_ignore_ascii_case("portal")),
        })
    }
}

fn list(inner: &Inner) -> Result<Vec<Display>> {
    let reply = inner
        .conn
        .randr_get_monitors(inner.root, true)
        .map_err(err)?
        .reply()
        .map_err(err)?;
    let mut out = Vec::new();
    for (i, m) in reply.monitors.iter().enumerate() {
        let name = inner
            .conn
            .get_atom_name(m.name)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| String::from_utf8_lossy(&r.name).into_owned())
            .unwrap_or_else(|| format!("monitor {}", i + 1));
        out.push(Display {
            id: i as u32,
            name,
            origin: Point::new(m.x as i32, m.y as i32),
            size: Size::new(m.width as u32, m.height as u32),
            scale_factor: 1.0,
            primary: m.primary,
        });
    }
    if out.is_empty() {
        // No RandR monitors (some virtual servers): use the whole root window.
        let g = inner
            .conn
            .get_geometry(inner.root)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        out.push(Display {
            id: 0,
            name: "screen".into(),
            origin: Point::new(0, 0),
            size: Size::new(g.width as u32, g.height as u32),
            scale_factor: 1.0,
            primary: true,
        });
    }
    if !out.iter().any(|d| d.primary) {
        out[0].primary = true;
    }
    Ok(out)
}

fn grab(inner: &Inner, d: &Display) -> Result<Frame> {
    let reply = inner
        .conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            inner.root,
            d.origin.x as i16,
            d.origin.y as i16,
            d.size.width as u16,
            d.size.height as u16,
            !0,
        )
        .map_err(err)?
        .reply()
        .map_err(err)?;
    let setup = inner.conn.setup();
    let bpp = setup
        .pixmap_formats
        .iter()
        .find(|f| f.depth == reply.depth)
        .map(|f| f.bits_per_pixel)
        .unwrap_or(0);
    if bpp != 32 || setup.image_byte_order != ImageOrder::LSB_FIRST {
        return Err(Error::Unsupported(format!(
            "X11 visual with depth {} / {bpp} bits per pixel (only 24/32-bit little-endian is supported)",
            reply.depth
        )));
    }
    let (w, h) = (d.size.width, d.size.height);
    let stride = w as usize * 4;
    if reply.data.len() < stride * h as usize {
        return Err(err("short image reply"));
    }
    Ok(Frame {
        display: d.id,
        size: Size::new(w, h),
        stride,
        format: PixelFormat::Bgra8,
        data: reply.data.into(),
        captured_at: std::time::Instant::now(),
    })
}

impl X11Source {
    #[cfg(feature = "wayland")]
    async fn portal_frame(&self, d: &Display) -> Result<Frame> {
        let portal = kairo_portal::PortalSession::shared_screencast().await?;
        let idx = portal.stream_for(d.origin, d.size).ok_or_else(|| {
            Error::Platform(format!(
                "monitor \"{}\" was not shared in the screen-sharing dialog",
                d.name
            ))
        })?;
        let mut f = portal.frame(idx).await?;
        f.display = d.id;
        Ok(f)
    }

    #[cfg(not(feature = "wayland"))]
    async fn portal_frame(&self, _d: &Display) -> Result<Frame> {
        Err(Error::Unsupported("built without portal support".into()))
    }
}

#[async_trait]
impl ScreenSource for X11Source {
    async fn displays(&self) -> Result<Vec<Display>> {
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || list(&inner.lock().expect("x11 lock")))
            .await
            .map_err(err)?
    }

    async fn capture(&self, display: DisplayId) -> Result<Frame> {
        if self.portal {
            let d = self
                .displays()
                .await?
                .into_iter()
                .find(|d| d.id == display)
                .ok_or_else(|| {
                    Error::Platform(format!("monitor {display} is gone (unplugged?)"))
                })?;
            return self.portal_frame(&d).await;
        }
        for attempt in 0..2 {
            let inner = self.inner.clone();
            let frame = tokio::task::spawn_blocking(move || {
                let inner = inner.lock().expect("x11 lock");
                let d = list(&inner)?
                    .into_iter()
                    .find(|d| d.id == display)
                    .ok_or_else(|| {
                        Error::Platform(format!("monitor {display} is gone (unplugged?)"))
                    })?;
                grab(&inner, &d)
            })
            .await
            .map_err(err)??;
            if !is_blank(&frame) {
                return Ok(frame);
            }
            if attempt == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
        Err(Error::Platform(
            "your screen looks blank: it's probably asleep or locked. Wake it (move the mouse) and try again. \
             (If your screen is on and this keeps happening, set KAIRO_X11_CAPTURE=portal.)"
                .into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(fill: u8) -> Frame {
        Frame {
            display: 0,
            size: Size::new(64, 32),
            stride: 256,
            format: PixelFormat::Bgra8,
            data: vec![fill; 256 * 32].into(),
            captured_at: std::time::Instant::now(),
        }
    }

    #[test]
    fn detects_a_compositor_black_screen() {
        assert!(is_blank(&frame(0)));
        assert!(!is_blank(&frame(40)));
    }
}
