//! The real pointer on Wayland, and the screen layout it lives in.
//!
//! Wayland never tells apps where the pointer is. The ScreenCast portal can,
//! though: in *metadata* cursor mode each video buffer carries the pointer's
//! position and, when it changes, its picture. The PipeWire thread reports
//! every position here, and Kairo uses it three ways:
//!
//! - **Noticing you.** If the pointer is somewhere Kairo didn't put it, a
//!   person moved it, and Kairo stops ([`on_pointer`], used by `kairo-input`).
//! - **Gliding from the real pointer** instead of from where Kairo last left
//!   it ([`pointer`]).
//! - **Drawing the pointer into screenshots** ([`draw_cursor`]), since in
//!   metadata mode the compositor leaves it out of the picture.
//!
//! Nothing here touches the portal itself, so it all works (and is tested)
//! on every platform.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use kairo_core::frame::PixelFormat;
use kairo_core::geometry::{Point, Size};

type Listener = Box<dyn Fn(Point) + Send + Sync>;

static LISTENER: OnceLock<Listener> = OnceLock::new();
static LAST_POINTER: Mutex<Option<(Point, Instant)>> = Mutex::new(None);
static KAIRO_MOVE: Mutex<Option<(Point, Instant)>> = Mutex::new(None);

/// Call `f` with every real pointer position, in Kairo's physical-pixel
/// space. Only the first listener is kept. `f` runs on the video thread, so
/// it must be quick.
pub fn on_pointer(f: impl Fn(Point) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(f));
}

/// Where the real pointer was last seen, if the desktop reports it.
pub fn pointer() -> Option<Point> {
    LAST_POINTER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map(|(p, _)| p)
}

/// Kairo is putting the pointer at `to` (physical pixels). Positions
/// reported around this time are Kairo's own, not a person's.
pub fn kairo_moved(to: Point) {
    *KAIRO_MOVE.lock().unwrap_or_else(|e| e.into_inner()) = Some((to, Instant::now()));
}

/// Where and when Kairo last put the pointer.
pub fn last_kairo_move() -> Option<(Point, Instant)> {
    *KAIRO_MOVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Called by the video thread with each pointer position it reads (Linux
/// only: elsewhere nothing reports, and the pointer is watched directly).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn report(p: Point) {
    {
        let mut last = LAST_POINTER.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|(q, _)| q == p) {
            return; // the same place: nothing moved
        }
        *last = Some((p, Instant::now()));
    }
    if let Some(f) = LISTENER.get() {
        f(p);
    }
}

/// One shared monitor, as the portal and its video stream describe it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamGeometry {
    /// Position in the compositor's logical layout.
    pub logical_origin: Point,
    /// Size in the compositor's logical layout.
    pub logical_size: Size,
    /// Size of its video frames (physical pixels), once known.
    pub frame_size: Option<Size>,
}

impl StreamGeometry {
    /// Physical pixels per logical pixel (1.0 until the frame size is known).
    pub fn scale(&self) -> f64 {
        self.frame_size.map_or(1.0, |f| {
            f.width as f64 / self.logical_size.width.max(1) as f64
        })
    }
}

/// Where each monitor sits in Kairo's physical-pixel space.
///
/// Every monitor keeps its own size in physical pixels, but all origins are
/// scaled by the *largest* scale. Scaling each origin by its own monitor's
/// scale made monitors overlap with mixed scaling: a 2x laptop at 0,0
/// (1280 logical = 2560 physical wide) next to a 1x monitor at logical
/// x=1280 put that monitor at x=1280, inside the laptop. With one scale for
/// all origins, monitors that don't overlap in the compositor never overlap
/// here. There can be gaps instead, where no screen is, and points there are
/// refused.
pub fn layout(streams: &[StreamGeometry]) -> Vec<Point> {
    let scale = streams
        .iter()
        .map(StreamGeometry::scale)
        .fold(1.0f64, f64::max);
    streams
        .iter()
        .map(|s| {
            Point::new(
                (s.logical_origin.x as f64 * scale).round() as i32,
                (s.logical_origin.y as f64 * scale).round() as i32,
            )
        })
        .collect()
}

/// The pointer's picture, as the compositor last sent it.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorImage {
    /// Width and height in pixels.
    pub size: Size,
    /// The point of the picture that is "the pointer" (the arrow's tip).
    pub hotspot: Point,
    /// Premultiplied RGBA, 4 bytes a pixel, rows packed.
    pub rgba: Vec<u8>,
}

/// Draw `cursor` into a frame with its hotspot at `at` (frame pixels).
/// Parts outside the frame are skipped.
pub fn draw_cursor(
    data: &mut [u8],
    size: Size,
    stride: usize,
    format: PixelFormat,
    cursor: &CursorImage,
    at: Point,
) {
    let (r, b) = match format {
        PixelFormat::Rgba8 => (0, 2),
        PixelFormat::Bgra8 => (2, 0),
    };
    let left = at.x - cursor.hotspot.x;
    let top = at.y - cursor.hotspot.y;
    for cy in 0..cursor.size.height as i32 {
        let y = top + cy;
        if y < 0 || y >= size.height as i32 {
            continue;
        }
        for cx in 0..cursor.size.width as i32 {
            let x = left + cx;
            if x < 0 || x >= size.width as i32 {
                continue;
            }
            let src = ((cy * cursor.size.width as i32 + cx) * 4) as usize;
            let Some(px) = cursor.rgba.get(src..src + 4) else {
                return;
            };
            let a = px[3] as u32;
            if a == 0 {
                continue;
            }
            let dst = y as usize * stride + x as usize * 4;
            let Some(out) = data.get_mut(dst..dst + 4) else {
                continue;
            };
            // Premultiplied "over": src + dst * (1 - alpha).
            let over = |s: u8, d: u8| (s as u32 + d as u32 * (255 - a) / 255).min(255) as u8;
            out[r] = over(px[0], out[r]);
            out[1] = over(px[1], out[1]);
            out[b] = over(px[2], out[b]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geom(x: i32, y: i32, lw: u32, lh: u32, fw: u32, fh: u32) -> StreamGeometry {
        StreamGeometry {
            logical_origin: Point::new(x, y),
            logical_size: Size::new(lw, lh),
            frame_size: Some(Size::new(fw, fh)),
        }
    }

    fn overlaps(a: (Point, Size), b: (Point, Size)) -> bool {
        a.0.x < b.0.x + b.1.width as i32
            && b.0.x < a.0.x + a.1.width as i32
            && a.0.y < b.0.y + b.1.height as i32
            && b.0.y < a.0.y + a.1.height as i32
    }

    #[test]
    fn same_scale_monitors_sit_side_by_side() {
        let s = [
            geom(0, 0, 1920, 1080, 1920, 1080),
            geom(1920, 0, 1920, 1080, 1920, 1080),
        ];
        assert_eq!(layout(&s), vec![Point::new(0, 0), Point::new(1920, 0)]);
    }

    #[test]
    fn mixed_scaling_never_overlaps() {
        // A 2x laptop on the left, a 1x monitor on the right, and the reverse.
        for s in [
            [
                geom(0, 0, 1280, 720, 2560, 1440),
                geom(1280, 0, 1920, 1080, 1920, 1080),
            ],
            [
                geom(0, 0, 1920, 1080, 1920, 1080),
                geom(1920, 0, 1280, 720, 2560, 1440),
            ],
            [
                geom(0, 0, 1280, 720, 2560, 1440),
                geom(0, 720, 1920, 1080, 1920, 1080),
            ],
            // 1.5x fractional scaling above a 1x monitor.
            [
                geom(0, 0, 1280, 720, 1920, 1080),
                geom(0, 720, 1920, 1080, 1920, 1080),
            ],
        ] {
            let o = layout(&s);
            let a = (o[0], s[0].frame_size.unwrap());
            let b = (o[1], s[1].frame_size.unwrap());
            assert!(!overlaps(a, b), "{s:?} -> {o:?}");
        }
    }

    #[test]
    fn a_2x_laptop_left_of_a_1x_monitor_leaves_no_overlap() {
        let s = [
            geom(0, 0, 1280, 720, 2560, 1440),
            geom(1280, 0, 1920, 1080, 1920, 1080),
        ];
        // The old per-monitor scaling put the monitor at x=1280, inside the laptop.
        assert_eq!(layout(&s)[1], Point::new(2560, 0));
    }

    #[test]
    fn the_cursor_is_drawn_at_its_hotspot() {
        let size = Size::new(4, 4);
        let mut data = vec![0u8; 4 * 4 * 4];
        let cursor = CursorImage {
            size: Size::new(2, 2),
            hotspot: Point::new(1, 1),
            // One opaque white pixel (top-left), the rest see-through.
            rgba: vec![255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        };
        draw_cursor(
            &mut data,
            size,
            16,
            PixelFormat::Bgra8,
            &cursor,
            Point::new(2, 2),
        );
        let px = |x: usize, y: usize| &data[y * 16 + x * 4..y * 16 + x * 4 + 3];
        assert_eq!(px(1, 1), &[255, 255, 255]);
        assert_eq!(px(2, 2), &[0, 0, 0]);
        // Off the edge: no panic, nothing drawn outside.
        draw_cursor(
            &mut data,
            size,
            16,
            PixelFormat::Rgba8,
            &cursor,
            Point::new(-5, 9),
        );
    }

    #[test]
    fn half_transparent_cursor_pixels_blend() {
        let mut data = vec![200u8; 4];
        let cursor = CursorImage {
            size: Size::new(1, 1),
            hotspot: Point::new(0, 0),
            rgba: vec![0, 0, 0, 128], // premultiplied half-black
        };
        draw_cursor(
            &mut data,
            Size::new(1, 1),
            4,
            PixelFormat::Rgba8,
            &cursor,
            Point::new(0, 0),
        );
        assert!((95..=105).contains(&data[0]), "{}", data[0]);
    }
}
