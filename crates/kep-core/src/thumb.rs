use image::{ImageError, ImageFormat, ImageReader};
use std::io::Cursor;

/// Pixels ready to draw: 8-bit RGBA, no padding.
pub struct Pixels { pub width: u32, pub height: u32, pub rgba: Vec<u8> }

/// The image made to fit in `max` x `max`, and its original size. Slow for large images: not for the UI thread.
pub fn decode_scaled(bytes: &[u8], max: u32) -> Result<(Pixels, u32, u32), ImageError> {
    let img = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.decode()?;
    let (w, h) = (img.width(), img.height());
    let small = if w > max || h > max { img.thumbnail(max, max) } else { img }.to_rgba8();
    Ok((Pixels { width: small.width(), height: small.height(), rgba: small.into_raw() }, w, h))
}

/// The same as a PNG file.
pub fn make_thumbnail(bytes: &[u8], max: u32) -> Result<(Vec<u8>, u32, u32), ImageError> {
    let (p, w, h) = decode_scaled(bytes, max)?;
    let mut out = Cursor::new(vec![]);
    image::write_buffer_with_format(&mut out, &p.rgba, p.width, p.height, image::ExtendedColorType::Rgba8, ImageFormat::Png)?;
    Ok((out.into_inner(), w, h))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(w, h, image::Rgb([15, 110, 86])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }
    #[test]
    fn shrinks_a_huge_image_and_reports_its_real_size() {
        let (t, w, h) = make_thumbnail(&png(12_000, 6_000), 480).unwrap();
        let small = image::load_from_memory(&t).unwrap();
        assert_eq!((w, h, small.width(), small.height()), (12_000, 6_000, 480, 240));
    }
    #[test]
    fn keeps_a_small_image_at_its_size() {
        let (t, ..) = make_thumbnail(&png(20, 10), 480).unwrap();
        assert_eq!(image::load_from_memory(&t).unwrap().width(), 20);
    }
    #[test]
    fn rejects_broken_data() { assert!(make_thumbnail(b"\x89PNG broken", 480).is_err()) }
}
