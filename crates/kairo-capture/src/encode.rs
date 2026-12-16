//! Shrink a [`Frame`] to the model's size and compress it as PNG.
//!
//! Runs on a blocking thread (the agent loop calls it via `spawn_blocking`).
//! PNG keeps small UI text crisp; the fast compression level keeps encoding
//! of a 1280×800 frame in the low milliseconds.

use std::io::Cursor;

use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder as Png};
use image::imageops::{resize, FilterType};
use image::{ExtendedColorType, ImageEncoder, RgbImage};
use kairo_core::frame::{Frame, PixelFormat};
use kairo_core::geometry::Size;
use kairo_core::ports::{EncodedImage, FrameEncoder};
use kairo_core::{Error, Result};

/// Resize + PNG encoder.
#[derive(Debug, Clone, Copy, Default)]
pub struct PngEncoder;

/// Copy a frame into a tightly packed RGB image (drops alpha and row padding).
pub fn to_rgb(frame: &Frame) -> Result<RgbImage> {
    let (w, h) = (frame.size.width as usize, frame.size.height as usize);
    if frame.stride < w * 4 || frame.data.len() < frame.stride * h.saturating_sub(1) + w * 4 {
        return Err(Error::Platform(
            "frame buffer is smaller than its size".into(),
        ));
    }
    let mut out = Vec::with_capacity(w * h * 3);
    for row in frame.data.chunks(frame.stride).take(h) {
        for px in row[..w * 4].chunks_exact(4) {
            match frame.format {
                PixelFormat::Bgra8 => out.extend_from_slice(&[px[2], px[1], px[0]]),
                PixelFormat::Rgba8 => out.extend_from_slice(&px[..3]),
            }
        }
    }
    RgbImage::from_raw(w as u32, h as u32, out).ok_or_else(|| Error::Other("bad image size".into()))
}

impl FrameEncoder for PngEncoder {
    fn encode(&self, frame: &Frame, size: Size) -> Result<EncodedImage> {
        let rgb = to_rgb(frame)?;
        let img = if (rgb.width(), rgb.height()) == (size.width, size.height) {
            rgb
        } else {
            resize(
                &rgb,
                size.width.max(1),
                size.height.max(1),
                FilterType::Triangle,
            )
        };
        let mut buf = Cursor::new(Vec::with_capacity(
            (img.width() * img.height()) as usize / 2,
        ));
        Png::new_with_quality(&mut buf, CompressionType::Fast, PngFilter::Adaptive)
            .write_image(
                img.as_raw(),
                img.width(),
                img.height(),
                ExtendedColorType::Rgb8,
            )
            .map_err(|e| Error::Other(format!("PNG encoding failed: {e}")))?;
        Ok(EncodedImage {
            mime: "image/png",
            bytes: buf.into_inner().into(),
            size: Size::new(img.width(), img.height()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn bgra_with_padding_becomes_rgb_and_resizes() {
        // 3x2 BGRA frame with 4 bytes of row padding; first pixel pure blue.
        let stride = 3 * 4 + 4;
        let mut data = vec![0u8; stride * 2];
        data[0..4].copy_from_slice(&[255, 0, 0, 255]); // B,G,R,A
        let frame = Frame {
            display: 0,
            size: Size::new(3, 2),
            stride,
            format: PixelFormat::Bgra8,
            data: data.into(),
            captured_at: Instant::now(),
        };
        let rgb = to_rgb(&frame).unwrap();
        assert_eq!(rgb.get_pixel(0, 0).0, [0, 0, 255]);

        let enc = PngEncoder.encode(&frame, Size::new(2, 1)).unwrap();
        assert_eq!(enc.size, Size::new(2, 1));
        assert_eq!(&enc.bytes[1..4], b"PNG");
    }

    #[test]
    fn rejects_short_buffers() {
        let frame = Frame {
            display: 0,
            size: Size::new(10, 10),
            stride: 40,
            format: PixelFormat::Rgba8,
            data: vec![0u8; 10].into(),
            captured_at: Instant::now(),
        };
        assert!(to_rgb(&frame).is_err());
    }
}
