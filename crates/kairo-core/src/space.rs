//! **Empty space finder.** Where on the screen can Kairo write an answer
//! without covering what you are looking at?
//!
//! Imagine laying a sheet of squared paper over the screenshot. A square that
//! has only one plain colour in it (the empty part of a page, a blank editor,
//! a plain background) is *free*. A square with text, icons or a photo in it
//! is *busy*. Then we look for the biggest boxes made only of free squares.
//!
//! ```text
//!  busy busy busy busy busy
//!  busy free free free busy      ← this 3×2 box of free squares is a
//!  busy free free free busy        good place for an answer bubble
//!  busy busy busy busy busy
//! ```
//!
//! The overlay gets these boxes and puts each answer in the one closest to
//! the thing it talks about. It all runs on the screenshot already in memory,
//! in a few milliseconds; nothing is saved.

use crate::frame::Frame;
use crate::geometry::Rect;

/// Tuning for [`free_areas`].
#[derive(Debug, Clone, Copy)]
pub struct SpaceOptions {
    /// Side of one square, in screenshot pixels (at 1920 px wide; grows with the screen).
    pub cell: u32,
    /// A square whose brightest and darkest pixels differ by more than this is busy.
    pub max_contrast: u8,
    /// Free squares this close to a busy one count as busy too, so answers
    /// keep a little distance from text.
    pub padding: u32,
    /// Smallest useful box, in pixels.
    pub min_width: u32,
    /// Smallest useful box, in pixels.
    pub min_height: u32,
    /// Return at most this many boxes, biggest first.
    pub max_areas: usize,
}

impl Default for SpaceOptions {
    fn default() -> Self {
        Self {
            cell: 16,
            max_contrast: 14,
            padding: 1,
            min_width: 220,
            min_height: 64,
            max_areas: 8,
        }
    }
}

/// Which squares are busy.
struct Grid {
    cols: usize,
    rows: usize,
    cell: u32,
    busy: Vec<bool>,
}

impl Grid {
    fn of(frame: &Frame, o: &SpaceOptions) -> Self {
        let (w, h) = (frame.size.width, frame.size.height);
        // Keep about 120 squares across, so a 4K screen costs the same as 1080p.
        let cell = o.cell.max(w / 120).max(4);
        let cols = (w / cell) as usize;
        let rows = (h / cell) as usize;
        let mut busy = vec![false; cols * rows];
        // Look at every second pixel: plenty to see text, half the work.
        let step = if cell >= 8 { 2 } else { 1 };
        for r in 0..rows {
            for c in 0..cols {
                let (x0, y0) = (c as u32 * cell, r as u32 * cell);
                let (mut lo, mut hi) = (u8::MAX, u8::MIN);
                let mut y = y0;
                'cell: while y < y0 + cell {
                    let mut x = x0;
                    while x < x0 + cell {
                        let l = frame.luma(x, y);
                        lo = lo.min(l);
                        hi = hi.max(l);
                        if hi - lo > o.max_contrast {
                            break 'cell;
                        }
                        x += step;
                    }
                    y += step;
                }
                busy[r * cols + c] = hi.saturating_sub(lo) > o.max_contrast;
            }
        }
        let mut g = Self {
            cols,
            rows,
            cell,
            busy,
        };
        g.grow(o.padding as usize);
        g
    }

    /// Make every busy area `n` squares bigger in each direction.
    fn grow(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        let src = self.busy.clone();
        for r in 0..self.rows {
            for c in 0..self.cols {
                if !src[r * self.cols + c] {
                    continue;
                }
                for rr in r.saturating_sub(n)..(r + n + 1).min(self.rows) {
                    for cc in c.saturating_sub(n)..(c + n + 1).min(self.cols) {
                        self.busy[rr * self.cols + cc] = true;
                    }
                }
            }
        }
    }

    /// Every maximal box of free squares (as `(col, row, cols, rows)`), using
    /// the classic "largest rectangle in a histogram" sweep, row by row.
    fn boxes(&self, min_cols: usize, min_rows: usize) -> Vec<(usize, usize, usize, usize)> {
        let mut heights = vec![0usize; self.cols];
        let mut out = Vec::new();
        for r in 0..self.rows {
            for (c, h) in heights.iter_mut().enumerate() {
                *h = if self.busy[r * self.cols + c] {
                    0
                } else {
                    *h + 1
                };
            }
            // Stack of (start column, height).
            let mut stack: Vec<(usize, usize)> = Vec::new();
            // A zero at the end closes every box still open.
            for (c, h) in heights
                .iter()
                .copied()
                .chain(std::iter::once(0))
                .enumerate()
            {
                let mut start = c;
                while let Some(&(s, sh)) = stack.last() {
                    if sh <= h {
                        break;
                    }
                    stack.pop();
                    let width = c - s;
                    if width >= min_cols && sh >= min_rows {
                        out.push((s, r + 1 - sh, width, sh));
                    }
                    start = s;
                }
                if h > 0 && stack.last().is_none_or(|&(_, sh)| sh < h) {
                    stack.push((start, h));
                }
            }
        }
        out
    }
}

/// How much two boxes overlap, as a share of the smaller one (0–1).
fn overlap(a: (usize, usize, usize, usize), b: (usize, usize, usize, usize)) -> f64 {
    let x = (a.0 + a.2).min(b.0 + b.2).saturating_sub(a.0.max(b.0));
    let y = (a.1 + a.3).min(b.1 + b.3).saturating_sub(a.1.max(b.1));
    let smaller = (a.2 * a.3).min(b.2 * b.3).max(1);
    (x * y) as f64 / smaller as f64
}

/// The biggest empty, plain boxes on this screenshot, biggest first, in the
/// screenshot's own pixels (add the display's origin for desktop pixels).
/// Boxes may touch but barely overlap, so each one is a different place.
pub fn free_areas(frame: &Frame, o: &SpaceOptions) -> Vec<Rect> {
    if frame.size.width == 0 || frame.size.height == 0 {
        return Vec::new();
    }
    let g = Grid::of(frame, o);
    let min_cols = (o.min_width as usize).div_ceil(g.cell as usize).max(1);
    let min_rows = (o.min_height as usize).div_ceil(g.cell as usize).max(1);
    let mut all = g.boxes(min_cols, min_rows);
    all.sort_by_key(|b| std::cmp::Reverse(b.2 * b.3));
    let mut picked: Vec<(usize, usize, usize, usize)> = Vec::new();
    for b in all {
        if picked.len() >= o.max_areas {
            break;
        }
        if picked.iter().all(|p| overlap(*p, b) < 0.3) {
            picked.push(b);
        }
    }
    let cell = g.cell;
    picked
        .into_iter()
        .map(|(c, r, w, h)| {
            Rect::new(
                (c as u32 * cell) as i32,
                (r as u32 * cell) as i32,
                w as u32 * cell,
                h as u32 * cell,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::PixelFormat;
    use crate::geometry::Size;
    use std::time::Instant;

    /// A white 640×400 screen; `dark` boxes are painted black ("busy").
    fn screen(dark: &[Rect]) -> Frame {
        let (w, h) = (640u32, 400u32);
        let mut data = vec![255u8; (w * h * 4) as usize];
        for r in dark {
            for y in r.y as u32..(r.y as u32 + r.height).min(h) {
                for x in r.x as u32..(r.x as u32 + r.width).min(w) {
                    // Stripes, like lines of text.
                    if y % 4 < 2 {
                        let i = ((y * w + x) * 4) as usize;
                        data[i..i + 3].copy_from_slice(&[0, 0, 0]);
                    }
                }
            }
        }
        Frame {
            display: 0,
            size: Size::new(w, h),
            stride: (w * 4) as usize,
            format: PixelFormat::Bgra8,
            data: data.into(),
            captured_at: Instant::now(),
        }
    }

    fn inside(inner: Rect, outer: Rect) -> bool {
        inner.x >= outer.x
            && inner.y >= outer.y
            && inner.x + inner.width as i32 <= outer.x + outer.width as i32
            && inner.y + inner.height as i32 <= outer.y + outer.height as i32
    }

    fn crosses(a: Rect, b: Rect) -> bool {
        a.x < b.x + b.width as i32
            && b.x < a.x + a.width as i32
            && a.y < b.y + b.height as i32
            && b.y < a.y + a.height as i32
    }

    #[test]
    fn a_blank_screen_is_one_big_free_area() {
        let areas = free_areas(&screen(&[]), &SpaceOptions::default());
        assert_eq!(areas, vec![Rect::new(0, 0, 640, 400)]);
    }

    #[test]
    fn text_is_never_covered() {
        // Text on the left half and along the top.
        let text = [Rect::new(0, 0, 320, 400), Rect::new(0, 0, 640, 60)];
        let areas = free_areas(&screen(&text), &SpaceOptions::default());
        assert!(!areas.is_empty());
        for a in &areas {
            for t in &text {
                assert!(!crosses(*a, *t), "{a:?} covers text {t:?}");
            }
        }
        // The empty bottom-right is found (minus a little padding).
        assert!(inside(Rect::new(352, 80, 280, 300), areas[0]), "{areas:?}");
    }

    #[test]
    fn biggest_first_and_separate_places() {
        // A text column down the middle leaves two empty sides; the right one is wider.
        let text = [Rect::new(260, 0, 40, 400)];
        let areas = free_areas(&screen(&text), &SpaceOptions::default());
        assert!(areas.len() >= 2, "{areas:?}");
        assert!(
            areas[0].x > 300,
            "the wider right side comes first: {areas:?}"
        );
        assert!(areas[1].x + (areas[1].width as i32) <= 260, "{areas:?}");
    }

    #[test]
    fn a_busy_screen_has_no_room() {
        let areas = free_areas(
            &screen(&[Rect::new(0, 0, 640, 400)]),
            &SpaceOptions::default(),
        );
        assert!(areas.is_empty(), "{areas:?}");
    }

    #[test]
    fn plain_colour_and_soft_gradients_count_as_empty() {
        // A dark-to-light gradient across the whole screen: no square has text in it.
        let (w, h) = (640u32, 400u32);
        let mut data = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let v = (x * 200 / w) as u8 + 30;
                let i = ((y * w + x) * 4) as usize;
                data[i..i + 3].copy_from_slice(&[v, v, v]);
            }
        }
        let f = Frame {
            display: 0,
            size: Size::new(w, h),
            stride: (w * 4) as usize,
            format: PixelFormat::Rgba8,
            data: data.into(),
            captured_at: Instant::now(),
        };
        assert_eq!(
            free_areas(&f, &SpaceOptions::default()),
            vec![Rect::new(0, 0, 640, 400)]
        );
    }
}
