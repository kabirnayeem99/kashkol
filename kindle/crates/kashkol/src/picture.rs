//! Cover images: decoding, cropping to 2:3 from the centre, scaling and 16 greys.
//!
//! The limits on covers are all here; every screen gets its covers through them.

use crate::canvas::OPAQUE;
use std::io::Cursor;

use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::{DecoderOptions, JpegScale};
use zune_jpeg::JpegDecoder;

/// The largest cover file, in a book or beside it.
pub const MAX_FILE_BYTES: u64 = book_meta::MAX_COVER_BYTES;
/// Read from the picture's header before anything is decoded: decoding takes
/// memory for every pixel.
pub const MAX_PIXELS: usize = 8 << 20;
pub const MAX_SIDE: usize = 6000;
/// The largest file the cover cache saves for one book.
pub const MAX_SAVED_BYTES: usize = 300 << 10;
/// The most memory the PNG decoder takes for itself
const PNG_DECODER_BYTES: usize = 4 << 20;
/// The display's greys are 16, from black to white in steps of this
pub const GREY_STEP: i32 = u8::MAX as i32 / (GREYS - 1);
const GREYS: i32 = 16;
// The weights of ITU-R BT.601 for the grey of a colour, out of 256
const RED: u32 = 77;
const GREEN: u32 = 150;
const BLUE: u32 = 29;
const WEIGHT_BITS: u32 = 8;
/// Samples of a pixel with colour and transparency
const RGBA_CHANNELS: usize = 4;
// Floyd and Steinberg's shares of an error, in sixteenths: to the pixel on
// the right, and below to the left, below and below to the right (the rest)
const RIGHT: i32 = 7;
const BELOW_LEFT: i32 = 3;
const BELOW: i32 = 5;
const SHARES: i32 = 16;

pub struct Grey {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Why there is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Over one of the limits.
    TooLarge,
    /// Another kind of file, or damaged.
    Unreadable,
}

/// Decodes a JPEG or PNG, or `None` if it is another kind, damaged or too large.
pub fn decode(data: &[u8]) -> Option<Grey> {
    decode_for(data, MAX_SIDE, MAX_SIDE).ok()
}

/// As [`decode`], for a picture that will fill `width` x `height`: a large JPEG
/// is decoded at a fraction of its size that is still no smaller than that.
pub fn decode_for(data: &[u8], width: usize, height: usize) -> Result<Grey, Failure> {
    if data.len() as u64 > MAX_FILE_BYTES {
        return Err(Failure::TooLarge);
    }
    let picture = if data.starts_with(b"\xff\xd8") {
        jpeg(data, (width, height))
    } else if data.starts_with(b"\x89PNG") {
        png(data).map(over_white)
    } else {
        Err(Failure::Unreadable)
    }?;
    match picture.width.checked_mul(picture.height) {
        Some(size) if size > 0 && picture.pixels.len() >= size => Ok(picture),
        _ => Err(Failure::Unreadable),
    }
}

fn fits(width: usize, height: usize) -> bool {
    width <= MAX_SIDE && height <= MAX_SIDE && width * height <= MAX_PIXELS
}

const EIGHTH: usize = 8;
const QUARTER: usize = 4;

/// The smallest of the decoder's cheap fractions that keeps the picture at
/// least as large as `target` both ways.
fn scale((width, height): (usize, usize), target: (usize, usize)) -> Option<JpegScale> {
    [
        (EIGHTH, JpegScale::Eighth),
        (QUARTER, JpegScale::Quarter),
        (2, JpegScale::Half),
    ]
    .into_iter()
    .find(|&(by, _)| width.div_ceil(by) >= target.0 && height.div_ceil(by) >= target.1)
    .map(|(_, scale)| scale)
}

fn jpeg(data: &[u8], target: (usize, usize)) -> Result<Grey, Failure> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
    let mut headers = JpegDecoder::new_with_options(
        ZCursor::new(data),
        options
            .set_max_width(u16::MAX.into())
            .set_max_height(u16::MAX.into()),
    );
    headers.decode_headers().map_err(|_| Failure::Unreadable)?;
    let size = headers.dimensions().ok_or(Failure::Unreadable)?;
    if !fits(size.0, size.1) {
        return Err(Failure::TooLarge);
    }
    drop(headers);
    let decode = |scale: Option<JpegScale>| {
        let options = options
            .set_max_width(MAX_SIDE)
            .set_max_height(MAX_SIDE)
            .jpeg_set_scale(scale);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
        decoder.decode_headers().ok()?;
        let (width, height) = decoder.output_dimensions()?;
        let pixels = decoder.decode().ok()?;
        Some(Grey {
            width,
            height,
            pixels,
        })
    };
    let scale = scale(size, target);
    // What cannot be decoded small is decoded whole.
    scale
        .and_then(|s| decode(Some(s)))
        .or_else(|| decode(None))
        .ok_or(Failure::Unreadable)
}

/// A picture's greys, and how much of each shows where not all of it does.
pub type Layers = (Grey, Option<Vec<u8>>);

/// What shows through is white.
fn over_white((mut picture, alpha): Layers) -> Grey {
    for (grey, alpha) in picture.pixels.iter_mut().zip(alpha.into_iter().flatten()) {
        let (g, a) = (u32::from(*grey), u32::from(alpha));
        *grey = ((g * a + OPAQUE * (OPAQUE - a)) / OPAQUE) as u8;
    }
    picture
}

/// A PNG with what is transparent in it, within the limits of covers.
pub fn png_layers(data: &[u8]) -> Result<Layers, Failure> {
    if data.len() as u64 > MAX_FILE_BYTES {
        return Err(Failure::TooLarge);
    }
    png(data)
}

fn png(data: &[u8]) -> Result<Layers, Failure> {
    let bad = |_| Failure::Unreadable;
    let limits = png::Limits {
        bytes: PNG_DECODER_BYTES,
    };
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(data), limits);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_ignore_text_chunk(true);
    let header = decoder.read_header_info().map_err(bad)?;
    if !fits(header.width as usize, header.height as usize) {
        return Err(Failure::TooLarge);
    }
    let mut reader = decoder.read_info().map_err(bad)?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    let mut buffer = vec![0; reader.output_buffer_size().ok_or(Failure::Unreadable)?];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|_| Failure::Unreadable)?;
    let channels = frame.color_type.samples();
    buffer.truncate(frame.buffer_size());
    // In place: the grey pixel is never ahead of its source.
    let mut alphas =
        matches!(channels, 2 | RGBA_CHANNELS).then(|| Vec::with_capacity(width * height));
    for at in 0..buffer.len() / channels {
        let p = &buffer[at * channels..(at + 1) * channels];
        let luma = |r: u8, g: u8, b: u8| {
            (u32::from(r) * RED + u32::from(g) * GREEN + u32::from(b) * BLUE) >> WEIGHT_BITS
        };
        let (grey, alpha) = match *p {
            [v] => (u32::from(v), OPAQUE),
            [v, a] => (u32::from(v), u32::from(a)),
            [r, g, b] => (luma(r, g, b), OPAQUE),
            [r, g, b, a] => (luma(r, g, b), u32::from(a)),
            _ => return Err(Failure::Unreadable),
        };
        buffer[at] = grey as u8;
        if let Some(alphas) = &mut alphas {
            alphas.push(alpha as u8);
        }
    }
    buffer.truncate(width * height);
    buffer.shrink_to_fit();
    if let Some(alphas) = &mut alphas {
        alphas.truncate(width * height);
    }
    let picture = Grey {
        width,
        height,
        pixels: buffer,
    };
    Ok((
        picture,
        alphas.filter(|a| a.iter().any(|&a| u32::from(a) < OPAQUE)),
    ))
}

/// Fills `width` x `height`, cutting the long side equally at both ends, and
/// dithers to the display's 16 greys.
pub fn cover(source: &Grey, width: usize, height: usize) -> Vec<u8> {
    let mut out = shrink(source, width, height);
    dither(&mut out, width);
    out
}

/// As [`cover`], every grey kept.
pub fn shrink(source: &Grey, width: usize, height: usize) -> Vec<u8> {
    let (sw, sh) = (source.width as f64, source.height as f64);
    let scale = (width as f64 / sw).max(height as f64 / sh);
    let (cw, ch) = (width as f64 / scale, height as f64 / scale);
    let (cx, cy) = ((sw - cw) / 2.0, (sh - ch) / 2.0);
    // The source pixels behind one target pixel along one axis, at least one.
    let span = |at: usize, offset: f64, step: f64, limit: usize| {
        let from = ((offset + at as f64 * step) as usize).min(limit - 1);
        let to = ((offset + (at + 1) as f64 * step).ceil() as usize).clamp(from + 1, limit);
        from..to
    };
    let columns: Vec<_> = (0..width)
        .map(|x| span(x, cx, cw / width as f64, source.width))
        .collect();
    let mut out = Vec::with_capacity(width * height);
    for y in 0..height {
        let rows = span(y, cy, ch / height as f64, source.height);
        for column in &columns {
            let mut sum = 0u64;
            for row in rows.clone() {
                let start = row * source.width;
                sum += source.pixels[start + column.start..start + column.end]
                    .iter()
                    .map(|&v| u64::from(v))
                    .sum::<u64>();
            }
            out.push((sum / (rows.len() * column.len()) as u64) as u8);
        }
    }
    out
}

/// Floyd-Steinberg to the values 0, 17, ... 255.
pub fn dither(pixels: &mut [u8], width: usize) {
    let mut error = vec![0i32; width + 2];
    for row in pixels.chunks_mut(width) {
        let mut next = vec![0i32; width + 2];
        let mut carry = 0;
        for (x, pixel) in row.iter_mut().enumerate() {
            let wanted =
                (i32::from(*pixel) + (error[x + 1] + carry) / SHARES).clamp(0, u8::MAX.into());
            let level = (wanted + GREY_STEP / 2) / GREY_STEP * GREY_STEP;
            let off = wanted - level;
            *pixel = level as u8;
            carry = off * RIGHT;
            next[x] += off * BELOW_LEFT;
            next[x + 1] += off * BELOW;
            next[x + 2] += off;
        }
        error = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_picture_is_cut_equally_at_both_sides() {
        // Black, white, black columns: only the white middle survives.
        let pixels = (0..300 * 100)
            .map(|i| {
                if (100..200).contains(&(i % 300)) {
                    255
                } else {
                    0
                }
            })
            .collect();
        let source = Grey {
            width: 300,
            height: 100,
            pixels,
        };
        assert!(cover(&source, 20, 30).iter().all(|&v| v == 255));
    }

    #[test]
    fn output_has_only_the_panel_greys() {
        let source = Grey {
            width: 7,
            height: 5,
            pixels: (0..35).map(|v| v * 7).collect(),
        };
        assert!(cover(&source, 240, 360).iter().all(|v| v % 17 == 0));
    }

    #[test]
    fn rubbish_is_refused() {
        assert!(decode(b"\xff\xd8 not a picture").is_none());
        assert!(decode(b"\x89PNG\r\n\x1a\n").is_none());
        assert!(decode(b"GIF89a").is_none());
    }

    /// 16 x 24, grey.
    const JPEG: &[u8] = include_bytes!("test_cover.jpg");

    /// `JPEG` saying it has another size.
    fn claiming(width: u16, height: u16) -> Vec<u8> {
        let mut data = JPEG.to_vec();
        let frame = data.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
        data[frame + 5..frame + 7].copy_from_slice(&height.to_be_bytes());
        data[frame + 7..frame + 9].copy_from_slice(&width.to_be_bytes());
        data
    }

    fn png_of(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![0; (width * height) as usize])
            .unwrap();
        writer.finish().unwrap();
        out
    }

    fn resident_kib() -> u64 {
        let id = std::process::id().to_string();
        let out = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &id])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
    }

    fn refused(data: &[u8]) -> bool {
        matches!(decode_for(data, 240, 360), Err(Failure::TooLarge))
    }

    #[test]
    fn a_file_at_the_limit_is_shown_and_one_byte_more_is_not() {
        let mut data = JPEG.to_vec();
        data.resize(MAX_FILE_BYTES as usize, 0);
        assert!(decode(&data).is_some());
        data.push(0);
        assert!(refused(&data));
    }

    #[test]
    fn dimensions_are_judged_from_the_header() {
        for (width, height) in [(6001, 1), (1, 6001), (4000, 2100), (60_000, 60_000)] {
            assert!(refused(&claiming(width, height)), "{width}x{height}");
        }
        // Small files that would unpack to a great deal.
        assert!(refused(&png_of(6001, 1)));
        assert!(refused(&png_of(2897, 2897)));
        assert!(decode(&png_of(2896, 2896)).is_some());
        assert!(decode(&png_of(6000, 1)).is_some());
    }

    #[test]
    fn a_large_jpeg_is_decoded_small() {
        let whole = decode(JPEG).unwrap();
        assert_eq!((whole.width, whole.height), (16, 24));
        let small = decode_for(JPEG, 8, 12).unwrap();
        assert_eq!((small.width, small.height), (8, 12));
        // Never smaller than asked.
        let kept = decode_for(JPEG, 9, 12).unwrap();
        assert_eq!((kept.width, kept.height), (16, 24));
    }

    #[test]
    fn refusing_bombs_takes_no_memory() {
        let bombs = [claiming(6000, 6000), png_of(5000, 5000)];
        // The pictures themselves are made; from here the memory stays level.
        let before = resident_kib();
        for _ in 0..500 {
            for bomb in &bombs {
                assert!(refused(bomb));
            }
        }
        let grown = resident_kib().saturating_sub(before);
        assert!(grown < 16 << 10, "{grown} KiB");
    }
}
