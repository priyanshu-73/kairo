//! Image helpers shared by adapters.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use kairo_core::geometry::Size;
use kairo_core::ports::EncodedImage;

/// Base64 of the image bytes (no data-URI prefix).
pub fn b64(img: &EncodedImage) -> String {
    B64.encode(&img.bytes)
}

/// `data:image/png;base64,...`
pub fn data_uri(img: &EncodedImage) -> String {
    format!("data:{};base64,{}", img.mime, b64(img))
}

/// Anthropic's guidance for computer-use screenshots: scale so the long edge
/// is at most 1568 px and the total at most ~1.15 megapixels, then send that
/// exact size (the computer toolset rejects oversized screenshots).
pub fn anthropic_size(screen: Size, cap: Size) -> Size {
    let s = screen.fit_within(cap);
    let (w, h) = (s.width as f64, s.height as f64);
    let scale = 1f64
        .min(1568.0 / w.max(h))
        .min((1_150_000.0 / (w * h)).sqrt());
    Size::new(
        ((w * scale).floor() as u32).max(1),
        ((h * scale).floor() as u32).max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_hd_fits_anthropic_limits() {
        let s = anthropic_size(Size::new(1920, 1080), Size::new(4000, 4000));
        assert!(s.width <= 1568 && (s.width * s.height) as f64 <= 1_150_000.0);
        assert!((s.width as f64 / s.height as f64 - 16.0 / 9.0).abs() < 0.01);
        // Already small: unchanged.
        assert_eq!(
            anthropic_size(Size::new(1280, 800), Size::new(1280, 800)),
            Size::new(1280, 800)
        );
    }
}
