use crate::{Error, Result};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat, ImageReader, Limits, RgbImage};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::io::Cursor;

const QUALITY: u8 = 90;
const MAX_SIDE: u32 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverSizeOptions {
    pub width: u32,
    pub height: u32,
    pub keep_aspect_ratio: bool,
    pub only_shrink: bool,
}

impl Default for CoverSizeOptions {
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

pub fn resize_cover(cover: &[u8], options: &CoverSizeOptions) -> Result<Option<Vec<u8>>> {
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

/// What a cover inside a book may be at most.
const BOOK_BYTES: usize = 5_000_000;
const BOOK_PIXELS: f64 = 8_000_000.0;
const BOOK_SIDE: u32 = 6_000;

fn kind(data: &[u8]) -> Option<ImageFormat> {
    image::guess_format(data).ok()
}

/// The picture to put into a book: as it is if it is a JPEG, PNG or GIF within
/// the limits, else as a JPEG scaled down to them.
pub fn cover_for_epub(cover: &[u8]) -> Result<Cow<'_, [u8]>> {
    let usual = matches!(
        kind(cover),
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Gif)
    );
    let (width, height) = ImageReader::new(Cursor::new(cover))
        .with_guessed_format()?
        .into_dimensions()?;
    let pixels = f64::from(width) * f64::from(height);
    let fits = width.max(height) <= BOOK_SIDE && pixels <= BOOK_PIXELS;
    if usual && fits && cover.len() <= BOOK_BYTES {
        return Ok(Cow::Borrowed(cover));
    }
    let mut scale = (f64::from(BOOK_SIDE) / f64::from(width.max(height)))
        .min((BOOK_PIXELS / pixels).sqrt())
        .min(1.0);
    let image = decode(cover)?;
    loop {
        let side = |s: u32| ((f64::from(s) * scale) as u32).max(1);
        let scaled;
        let smaller = if scale < 1.0 {
            scaled = image.resize_exact(side(width), side(height), FilterType::Lanczos3);
            &scaled
        } else {
            &image
        };
        let jpeg = to_jpeg(smaller)?;
        if jpeg.len() <= BOOK_BYTES {
            return Ok(Cow::Owned(jpeg));
        }
        scale *= 0.8;
    }
}

/// The picture as another kind of image file, if that kind can be written.
pub fn convert_cover(cover: &[u8], media_type: &str) -> Option<Vec<u8>> {
    let image = decode(cover).ok()?;
    let converted = match media_type {
        "image/jpeg" | "image/jpg" => to_jpeg(&image).ok(),
        "image/png" => {
            let mut png = Cursor::new(Vec::new());
            image.write_to(&mut png, ImageFormat::Png).ok()?;
            Some(png.into_inner())
        }
        _ => None,
    };
    converted.filter(|picture| picture.len() <= BOOK_BYTES)
}

/// The picture a book should go on showing instead of the library's `cover`:
/// its own, if that shows the same and is at least as large, scaled down if it
/// is over the limits.
pub fn cover_to_keep(inside: &[u8], cover: &[u8]) -> Option<Vec<u8>> {
    let pixels = |data: &[u8]| {
        let reader = ImageReader::new(Cursor::new(data)).with_guessed_format();
        let (width, height) = reader.ok()?.into_dimensions().ok()?;
        Some(u64::from(width) * u64::from(height))
    };
    // A little less is rounding, after scaling down to the limits
    if pixels(inside)? * 100 < pixels(cover)? * 98 || !same_picture(inside, cover) {
        return None;
    }
    cover_for_epub(inside).ok().map(Cow::into_owned)
}

/// The width both pictures are brought to before they are compared.
const COMPARED: u32 = 128;

/// Whether two image files show the same picture: saved again, in another
/// size, a little cropped or with bars added at its sides.
fn same_picture(one: &[u8], other: &[u8]) -> bool {
    if one == other {
        return true;
    }
    let small = |data| {
        let image = decode(data).ok()?;
        let height = u64::from(image.height()) * u64::from(COMPARED) / u64::from(image.width());
        let height = u32::try_from(height).ok()?.clamp(1, COMPARED * 4);
        let image = image.resize_exact(COMPARED, height, FilterType::Triangle);
        Some(image::imageops::blur(&image.to_rgb8(), 1.0))
    };
    let (Some(one), Some(other)) = (small(one), small(other)) else {
        return false;
    };
    // Search for the zoom and shift that lay the second on the first best
    let mut best = CoverFit::new(1.0, 0.0, 0.0, &one, &other);
    let height_gap = (one.height() as f32 - other.height() as f32) / 2.0;
    let start = CoverFit::new(1.0, 0.0, height_gap, &one, &other);
    if start.difference < best.difference {
        best = start;
    }
    for zoom in -6..=6 {
        let zoom = 1.0 + zoom as f32 * 0.025;
        let centre = |a: u32, b: u32| (a as f32 - b as f32 * zoom) / 2.0;
        let (x, y) = (
            centre(one.width(), other.width()),
            centre(one.height(), other.height()),
        );
        for dx in -4..=4 {
            for dy in -5..=5 {
                let next =
                    CoverFit::new(zoom, x + dx as f32 * 2.0, y + dy as f32 * 2.0, &one, &other);
                if next.difference < best.difference {
                    best = next;
                }
            }
        }
    }
    for (zoom_step, step) in [(0.01, 1.0), (0.005, 0.5), (0.0025, 0.25)] {
        loop {
            let from = best;
            for (zoom, x, y) in [
                (zoom_step, 0.0, 0.0),
                (-zoom_step, 0.0, 0.0),
                (0.0, step, 0.0),
                (0.0, -step, 0.0),
                (0.0, 0.0, step),
                (0.0, 0.0, -step),
            ] {
                let next = CoverFit::new(from.zoom + zoom, from.x + x, from.y + y, &one, &other);
                if next.difference < best.difference {
                    best = next;
                }
            }
            if best.difference >= from.difference {
                break;
            }
        }
    }
    best.difference < 12.0 && best.unlike < 0.025
}

/// How well `other`, zoomed and shifted, lies on `one`.
#[derive(Clone, Copy)]
struct CoverFit {
    zoom: f32,
    x: f32,
    y: f32,
    /// Mean difference of the colours where both are
    difference: f32,
    /// The share of places that look clearly different
    unlike: f32,
}

impl CoverFit {
    fn new(zoom: f32, x: f32, y: f32, one: &RgbImage, other: &RgbImage) -> Self {
        let (mut sum, mut unlike, mut count, mut all) = (0.0, 0u32, 0u32, 0u32);
        for row in (1..one.height()).step_by(2) {
            for column in (1..one.width()).step_by(2) {
                all += 1;
                let u = (column as f32 - x) / zoom;
                let v = (row as f32 - y) / zoom;
                if u < 0.0
                    || v < 0.0
                    || u > (other.width() - 1) as f32
                    || v > (other.height() - 1) as f32
                {
                    continue;
                }
                let (left, top) = (u as u32, v as u32);
                let right = (left + 1).min(other.width() - 1);
                let below = (top + 1).min(other.height() - 1);
                let (fx, fy) = (u.fract(), v.fract());
                let mut most = 0.0f32;
                for channel in 0..3 {
                    let at = |x, y| f32::from(other.get_pixel(x, y).0[channel]);
                    let upper = at(left, top) * (1.0 - fx) + at(right, top) * fx;
                    let lower = at(left, below) * (1.0 - fx) + at(right, below) * fx;
                    let there = upper * (1.0 - fy) + lower * fy;
                    let here = f32::from(one.get_pixel(column, row).0[channel]);
                    let off = (here - there).abs();
                    sum += off;
                    most = most.max(off);
                }
                unlike += u32::from(most > 48.0);
                count += 1;
            }
        }
        // Most of both has to be there, or a corner would match
        let shown = count as f32 * 4.0 / (zoom * zoom) / (other.width() * other.height()) as f32;
        let enough = count * 5 >= all * 4 && shown >= 0.8;
        Self {
            zoom,
            x,
            y,
            difference: if enough {
                sum / (count * 3) as f32
            } else {
                f32::INFINITY
            },
            unlike: unlike as f32 / count.max(1) as f32,
        }
    }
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
            .write_to(&mut ans, ImageFormat::Png)
            .unwrap();
        ans.into_inner()
    }

    fn size(options: CoverSizeOptions, cover: &[u8]) -> Option<(u32, u32)> {
        resize_cover(cover, &options)
            .unwrap()
            .map(|c| decode(&c).unwrap().dimensions())
    }

    #[test]
    fn sizes() {
        let cover = png(900, 900);
        let d = CoverSizeOptions::default;
        assert_eq!(size(d(), &cover), Some((450, 450)));
        let stretch = CoverSizeOptions {
            keep_aspect_ratio: false,
            ..d()
        };
        assert_eq!(size(stretch, &cover), Some((450, 680)));
        assert_eq!(size(d(), &png(45, 68)), Some((450, 680)));
        let shrink = CoverSizeOptions {
            only_shrink: true,
            ..d()
        };
        assert_eq!(size(shrink, &png(45, 68)), None);
        assert_eq!(size(d(), &png(450, 680)), None);
    }

    #[test]
    fn transparent_becomes_white() {
        let cover = resize_cover(&png(900, 900), &CoverSizeOptions::default())
            .unwrap()
            .unwrap();
        let pixel = decode(&cover).unwrap().get_pixel(10, 10);
        assert!(pixel.0[..3].iter().all(|c| *c > 250), "{pixel:?}");
    }

    #[test]
    fn covers_for_books() {
        let small = png(60, 90);
        assert!(matches!(cover_for_epub(&small).unwrap(), Cow::Borrowed(_)));
        let wide = cover_for_epub(&png(7000, 100)).unwrap().into_owned();
        assert_eq!(decode(&wide).unwrap().dimensions().0, 6000);
        let large = cover_for_epub(&png(3000, 3000)).unwrap().into_owned();
        let (width, height) = decode(&large).unwrap().dimensions();
        assert!(
            width * height <= 8_000_000 && width > 2800 && width < 3000,
            "{width}"
        );
        assert!(cover_for_epub(b"not an image").is_err());

        assert!(convert_cover(&small, "image/svg+xml").is_none());
    }

    /// A made-up cover: coloured blocks on a pale ground, `title` moving one.
    fn drawn(width: u32, height: u32, title: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, y| {
            let (x, y) = (x * 100 / width, y * 150 / height);
            let inside = |l, t, w, h| (l..l + w).contains(&x) && (t..t + h).contains(&y);
            image::Rgb(if inside(10 + title, 12 + title * 2, 60, 14) {
                [20, 20, 90]
            } else if inside(20, 50, 55, 55) {
                [190, 60, 40]
            } else if inside(35, 120, 30, 8) {
                [30, 120, 60]
            } else {
                [235, 228, 210]
            })
        })
    }

    fn jpeg(image: RgbImage) -> Vec<u8> {
        to_jpeg(&DynamicImage::ImageRgb8(image)).unwrap()
    }

    #[test]
    fn the_same_picture() {
        let large = jpeg(drawn(800, 1200, 0));
        let small = jpeg(drawn(400, 600, 0));
        let cropped = image::imageops::crop_imm(&drawn(400, 600, 0), 8, 6, 384, 582).to_image();
        let mut padded = RgbImage::from_pixel(440, 600, image::Rgb([0, 0, 0]));
        image::imageops::overlay(&mut padded, &drawn(400, 600, 0), 20, 0);
        for other in [small.clone(), jpeg(cropped), jpeg(padded)] {
            assert!(same_picture(&large, &other));
            assert!(same_picture(&other, &large));
            assert_eq!(cover_to_keep(&large, &other), Some(large.clone()));
            assert_eq!(cover_to_keep(&small, &large), None, "the larger wins");
        }
        for other in [jpeg(drawn(400, 600, 9)), png(400, 600)] {
            assert!(!same_picture(&large, &other));
            assert_eq!(cover_to_keep(&large, &other), None);
        }
        // Over the limits it stays, scaled down, and is then kept as it is
        let huge = jpeg(drawn(2400, 3600, 0));
        let library = jpeg(drawn(2200, 3300, 0));
        let scaled = cover_to_keep(&huge, &library).unwrap();
        assert!(decode(&scaled).unwrap().width() < 2400);
        let fitted = cover_for_epub(&library).unwrap();
        assert_eq!(cover_to_keep(&scaled, &fitted), Some(scaled.clone()));
    }

    #[test]
    fn bad_input() {
        assert!(resize_cover(b"not an image", &CoverSizeOptions::default()).is_err());
        let zero = CoverSizeOptions {
            width: 0,
            ..CoverSizeOptions::default()
        };
        assert!(matches!(
            resize_cover(&png(9, 9), &zero),
            Err(Error::InvalidOption(_))
        ));
    }
}
