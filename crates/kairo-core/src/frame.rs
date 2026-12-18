//! A screenshot held **in memory only**, plus [`ChangeDetector`], which
//! answers "did the screen change enough to bother the model?".
//!
//! Privacy rule: frames are never written to disk or logs. `Frame` has no
//! `Serialize` impl, and its `Debug` output skips the pixels on purpose.

use std::sync::Arc;
use std::time::Instant;

use crate::geometry::{Point, Size};

/// Identifies one monitor.
pub type DisplayId = u32;

/// One monitor, as the operating system reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    /// Stable id for this session.
    pub id: DisplayId,
    /// Human name ("DP-1", "Built-in display").
    pub name: String,
    /// Top-left corner in the virtual desktop, in physical pixels.
    pub origin: Point,
    /// Size in physical pixels.
    pub size: Size,
    /// OS scale factor (1.0, 1.25, 2.0…). Only used for drawing the overlay.
    pub scale_factor: f64,
    /// Is this the main monitor?
    pub primary: bool,
}

/// Pixel layout of [`Frame::data`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// Blue, green, red, alpha: 4 bytes per pixel. What most capture APIs give us.
    Bgra8,
    /// Red, green, blue, alpha: 4 bytes per pixel.
    Rgba8,
}

/// A screenshot of one display.
#[derive(Clone)]
pub struct Frame {
    /// Which display this came from.
    pub display: DisplayId,
    /// Size in pixels.
    pub size: Size,
    /// Bytes per row (can be larger than `width * 4` because of padding).
    pub stride: usize,
    /// Pixel layout.
    pub format: PixelFormat,
    /// The pixels. `Arc` so passing a frame around never copies it.
    pub data: Arc<[u8]>,
    /// When it was captured (for latency metrics).
    pub captured_at: Instant,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("display", &self.display)
            .field("size", &self.size)
            .field("format", &self.format)
            .field("bytes", &self.data.len())
            .finish_non_exhaustive()
    }
}

impl Frame {
    /// Brightness (0–255) of the pixel at (x, y). Cheap; used for change detection
    /// and for finding empty space ([`crate::space`]).
    pub(crate) fn luma(&self, x: u32, y: u32) -> u8 {
        let i = y as usize * self.stride + x as usize * 4;
        let px = &self.data[i..i + 4];
        let (r, g, b) = match self.format {
            PixelFormat::Bgra8 => (px[2], px[1], px[0]),
            PixelFormat::Rgba8 => (px[0], px[1], px[2]),
        };
        // Integer approximation of Rec. 601 luma.
        ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8
    }

    /// A tiny grayscale "fingerprint" (`cols × rows` cells, each the average
    /// brightness of the pixels it covers, sampled on a sparse grid).
    pub fn fingerprint(&self, cols: u32, rows: u32) -> Vec<u8> {
        let (w, h) = (self.size.width, self.size.height);
        let mut out = Vec::with_capacity((cols * rows) as usize);
        if w == 0 || h == 0 {
            return out;
        }
        // Sample up to 4×4 points per cell. Fast even on 4K screens.
        const SAMPLES: u32 = 4;
        for cy in 0..rows {
            for cx in 0..cols {
                let mut sum = 0u32;
                let mut n = 0u32;
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        let x = ((cx * SAMPLES + sx) * w / (cols * SAMPLES)).min(w - 1);
                        let y = ((cy * SAMPLES + sy) * h / (rows * SAMPLES)).min(h - 1);
                        sum += self.luma(x, y) as u32;
                        n += 1;
                    }
                }
                out.push((sum / n) as u8);
            }
        }
        out
    }
}

/// Decides whether a new frame differs enough from the last *sent* one.
///
/// This is one of Kairo's main speed tricks. Instead of sending a picture
/// every turn, it sends one only when the screen really changed. A blinking
/// cursor or a clock tick doesn't count; a new window or page does.
#[derive(Debug, Clone)]
pub struct ChangeDetector {
    cols: u32,
    rows: u32,
    /// How much a cell's brightness must change (0–255) to count as "changed".
    pub cell_threshold: u8,
    /// Fraction of cells (0.0–1.0) that must change to report a change.
    pub min_changed_fraction: f32,
    last: Option<Vec<u8>>,
}

impl Default for ChangeDetector {
    fn default() -> Self {
        Self {
            cols: 64,
            rows: 36,
            cell_threshold: 12,
            min_changed_fraction: 0.004,
            last: None,
        }
    }
}

impl ChangeDetector {
    /// Returns `true` (and remembers the frame) if it changed enough, or if it's the first frame.
    pub fn changed(&mut self, frame: &Frame) -> bool {
        let fp = frame.fingerprint(self.cols, self.rows);
        let changed = match &self.last {
            None => true,
            Some(prev) if prev.len() != fp.len() => true,
            Some(prev) => {
                let diff = prev
                    .iter()
                    .zip(&fp)
                    .filter(|(a, b)| a.abs_diff(**b) >= self.cell_threshold)
                    .count();
                diff as f32 / fp.len().max(1) as f32 >= self.min_changed_fraction
            }
        };
        if changed {
            self.last = Some(fp);
        }
        changed
    }

    /// Forget the last frame, so the next one always counts as changed
    /// (call it after the model's context was reset).
    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, v: u8) -> Frame {
        Frame {
            display: 0,
            size: Size::new(w, h),
            stride: w as usize * 4,
            format: PixelFormat::Rgba8,
            data: vec![v; (w * h * 4) as usize].into(),
            captured_at: Instant::now(),
        }
    }

    fn with_box(base: &Frame, x0: u32, y0: u32, bw: u32, bh: u32, v: u8) -> Frame {
        let mut d = base.data.to_vec();
        for y in y0..y0 + bh {
            for x in x0..x0 + bw {
                let i = y as usize * base.stride + x as usize * 4;
                d[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        Frame {
            data: d.into(),
            ..base.clone()
        }
    }

    #[test]
    fn first_frame_counts_as_changed_then_same_frame_does_not() {
        let mut cd = ChangeDetector::default();
        let f = solid(640, 360, 30);
        assert!(cd.changed(&f));
        assert!(!cd.changed(&f));
    }

    #[test]
    fn a_new_window_is_a_change_but_a_tiny_blink_is_not() {
        let mut cd = ChangeDetector::default();
        let base = solid(640, 360, 30);
        cd.changed(&base);
        // 2×2 pixel blink (a text cursor): ignored.
        assert!(!cd.changed(&with_box(&base, 100, 100, 2, 2, 250)));
        // 200×120 bright window: noticed.
        assert!(cd.changed(&with_box(&base, 100, 100, 200, 120, 250)));
    }

    #[test]
    fn debug_never_prints_pixels() {
        let s = format!("{:?}", solid(4, 4, 7));
        assert!(s.contains("bytes"));
        assert!(!s.contains("[7, 7"));
    }
}
