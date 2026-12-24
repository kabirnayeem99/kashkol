use crate::{Error, Result};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

const QUALITY: u8 = 90;
const MAX_SIDE: u32 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResizeOptions {
    pub width: u32,
    pub height: u32,
    pub keep_aspect_ratio: bool,
    pub only_shrink: bool,
}

impl Default for ResizeOptions {
    fn default() -> Self {
        Self {
            width: 450,
            height: 680,
            keep_aspect_ratio: true,
            only_shrink: false,
        }
    }
}

pub(crate) fn decode(data: &[u8]) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(30_000);
    limits.max_image_height = Some(30_000);
    reader.limits(limits);
    Ok(reader.decode()?)
}

pub(crate) fn to_jpeg(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut page = image::RgbaImage::from_pixel(
        image.width(),
        image.height(),
        image::Rgba([255, 255, 255, 255]),
    );
    image::imageops::overlay(&mut page, &image.to_rgba8(), 0, 0);
    let mut ans = Vec::new();
    JpegEncoder::new_with_quality(&mut ans, QUALITY)
        .encode_image(&DynamicImage::ImageRgba8(page).to_rgb8())?;
    Ok(ans)
}

pub fn resize_cover(cover: &[u8], options: &ResizeOptions) -> Result<Option<Vec<u8>>> {
    let (width, height) = (options.width, options.height);
    if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
        return Err(Error::InvalidOption(format!(
            "a cover size of {width} x {height}"
        )));
    }
    let image = decode(cover)?;
    let (old_width, old_height) = image.dimensions();
    if options.only_shrink && old_width <= width && old_height <= height {
        return Ok(None);
    }
    let resized = if options.keep_aspect_ratio {
        image.resize(width, height, FilterType::Lanczos3)
    } else {
        image.resize_exact(width, height, FilterType::Lanczos3)
    };
    if resized.dimensions() == (old_width, old_height) {
        return Ok(None);
    }
    to_jpeg(&resized).map(Some)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(width, height, |x, _| {
            image::Rgba([200, 30, 30, if x < width / 2 { 0 } else { 255 }])
        });
        let mut ans = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut ans, image::ImageFormat::Png)
            .unwrap();
        ans.into_inner()
    }

    fn size(options: ResizeOptions, cover: &[u8]) -> Option<(u32, u32)> {
        resize_cover(cover, &options)
            .unwrap()
            .map(|c| decode(&c).unwrap().dimensions())
    }

    #[test]
    fn sizes() {
        let cover = png(900, 900);
        let d = ResizeOptions::default;
        assert_eq!(size(d(), &cover), Some((450, 450)));
        let stretch = ResizeOptions {
            keep_aspect_ratio: false,
            ..d()
        };
        assert_eq!(size(stretch, &cover), Some((450, 680)));
        assert_eq!(size(d(), &png(45, 68)), Some((450, 680)));
        let shrink = ResizeOptions {
            only_shrink: true,
            ..d()
        };
        assert_eq!(size(shrink, &png(45, 68)), None);
        assert_eq!(size(d(), &png(450, 680)), None);
    }

    #[test]
    fn transparent_becomes_white() {
        let cover = resize_cover(&png(900, 900), &ResizeOptions::default())
            .unwrap()
            .unwrap();
        let pixel = decode(&cover).unwrap().get_pixel(10, 10);
        assert!(pixel.0[..3].iter().all(|c| *c > 250), "{pixel:?}");
    }

    #[test]
    fn bad_input() {
        assert!(resize_cover(b"not an image", &ResizeOptions::default()).is_err());
        let zero = ResizeOptions {
            width: 0,
            ..ResizeOptions::default()
        };
        assert!(matches!(
            resize_cover(&png(9, 9), &zero),
            Err(Error::InvalidOption(_))
        ));
    }
}
