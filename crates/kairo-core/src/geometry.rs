//! Points, sizes, rectangles and the [`Scaler`] that converts between
//! **model space** (the small picture the AI sees) and **screen space**
//! (real physical pixels on your monitors).
//!
//! Rule of thumb: everything inside Kairo uses *physical pixels in the virtual
//! desktop* (all monitors glued together). Only provider adapters ever see
//! model-space coordinates, and they convert at the edge with a [`Scaler`].

use serde::{Deserialize, Serialize};

/// A position in pixels. `(0, 0)` is the top-left of the virtual desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Point {
    /// Pixels from the left.
    pub x: i32,
    /// Pixels from the top.
    pub y: i32,
}

impl Point {
    /// Make a point.
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// A width and height in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Size {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

impl Size {
    /// Make a size.
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Shrink (never grow) to fit inside `max`, keeping the same shape.
    ///
    /// A 2560×1600 screen with a 1280×800 limit becomes 1280×800. A 1920×1080
    /// screen with the same limit becomes 1280×720.
    pub fn fit_within(self, max: Size) -> Size {
        if self.width == 0 || self.height == 0 {
            return self;
        }
        let sx = max.width as f64 / self.width as f64;
        let sy = max.height as f64 / self.height as f64;
        let s = sx.min(sy).min(1.0);
        Size {
            width: ((self.width as f64 * s).round() as u32).max(1),
            height: ((self.height as f64 * s).round() as u32).max(1),
        }
    }
}

/// An axis-aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

impl Rect {
    /// Make a rectangle.
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The middle of the rectangle: where we click when asked to click an element.
    pub fn center(&self) -> Point {
        Point::new(
            self.x + (self.width / 2) as i32,
            self.y + (self.height / 2) as i32,
        )
    }

    /// Is `p` inside this rectangle?
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x
            && p.y >= self.y
            && (p.x as i64) < self.x as i64 + self.width as i64
            && (p.y as i64) < self.y as i64 + self.height as i64
    }
}

/// Converts between the picture the model sees and the real screen.
///
/// The model might see a 1280×800 picture of a 2560×1600 display that starts
/// at `origin` (x=1920, for example, if it's the second monitor).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scaler {
    /// Where this display starts in the virtual desktop.
    pub origin: Point,
    /// Real size of the display in physical pixels.
    pub physical: Size,
    /// Size of the picture we send to the model.
    pub model: Size,
}

impl Scaler {
    /// Build a scaler that shrinks `physical` to fit within `max_model`.
    pub fn new(origin: Point, physical: Size, max_model: Size) -> Self {
        Self {
            origin,
            physical,
            model: physical.fit_within(max_model),
        }
    }

    fn ratio(&self) -> (f64, f64) {
        (
            self.physical.width as f64 / self.model.width.max(1) as f64,
            self.physical.height as f64 / self.model.height.max(1) as f64,
        )
    }

    /// Model-picture point → real screen point (for executing a click).
    /// Clamped to the display so a sloppy model can't click off-screen.
    pub fn to_physical(&self, p: Point) -> Point {
        let (rx, ry) = self.ratio();
        let x = (p.x as f64 * rx).round() as i64;
        let y = (p.y as f64 * ry).round() as i64;
        let max_x = self.physical.width.saturating_sub(1) as i64;
        let max_y = self.physical.height.saturating_sub(1) as i64;
        Point::new(
            (x.clamp(0, max_x) + self.origin.x as i64) as i32,
            (y.clamp(0, max_y) + self.origin.y as i64) as i32,
        )
    }

    /// Real screen point → model-picture point (for drawing or describing UI elements).
    pub fn to_model(&self, p: Point) -> Point {
        let (rx, ry) = self.ratio();
        Point::new(
            ((p.x - self.origin.x) as f64 / rx).round() as i32,
            ((p.y - self.origin.y) as f64 / ry).round() as i32,
        )
    }

    /// Model-picture rectangle → real screen rectangle (for overlay drawings).
    pub fn rect_to_physical(&self, r: Rect) -> Rect {
        let (rx, ry) = self.ratio();
        let tl = self.to_physical(Point::new(r.x, r.y));
        Rect::new(
            tl.x,
            tl.y,
            (r.width as f64 * rx).round() as u32,
            (r.height as f64 * ry).round() as u32,
        )
    }

    /// Real screen rectangle → model-picture rectangle.
    pub fn rect_to_model(&self, r: Rect) -> Rect {
        let (rx, ry) = self.ratio();
        let tl = self.to_model(Point::new(r.x, r.y));
        Rect::new(
            tl.x,
            tl.y,
            (r.width as f64 / rx).round() as u32,
            (r.height as f64 / ry).round() as u32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_aspect_ratio_and_never_grows() {
        assert_eq!(
            Size::new(1920, 1080).fit_within(Size::new(1280, 800)),
            Size::new(1280, 720)
        );
        assert_eq!(
            Size::new(800, 600).fit_within(Size::new(1280, 800)),
            Size::new(800, 600)
        );
    }

    #[test]
    fn round_trip_is_within_one_scaled_pixel() {
        let s = Scaler::new(
            Point::new(1920, 0),
            Size::new(2560, 1600),
            Size::new(1280, 800),
        );
        assert_eq!(s.model, Size::new(1280, 800));
        let real = s.to_physical(Point::new(640, 400));
        assert_eq!(real, Point::new(1920 + 1280, 800));
        assert_eq!(s.to_model(real), Point::new(640, 400));
    }

    #[test]
    fn clicks_are_clamped_to_the_display() {
        let s = Scaler::new(Point::new(0, 0), Size::new(1000, 500), Size::new(1000, 500));
        assert_eq!(s.to_physical(Point::new(-50, 9999)), Point::new(0, 499));
    }

    #[test]
    fn rect_center_and_contains() {
        let r = Rect::new(10, 10, 100, 50);
        assert_eq!(r.center(), Point::new(60, 35));
        assert!(r.contains(Point::new(10, 10)));
        assert!(!r.contains(Point::new(110, 10)));
    }
}
