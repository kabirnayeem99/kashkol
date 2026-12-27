//! Cover images: decoding, cropping to 2:3 from the centre, scaling and 16 greys.

use std::io::Cursor;

use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

/// Larger pictures are refused: decoding one would take too much memory.
const MAX_PIXELS: usize = 8 << 20;
const MAX_SIDE: usize = 6000;

pub struct Grey {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Decodes a JPEG or PNG, or `None` if it is another kind, damaged or too large.
pub fn decode(data: &[u8]) -> Option<Grey> {
    let picture = if data.starts_with(b"\xff\xd8") {
        jpeg(data)
    } else if data.starts_with(b"\x89PNG") {
        png(data)
    } else {
        None
    }?;
    let size = picture.width.checked_mul(picture.height)?;
    (size > 0 && picture.pixels.len() >= size).then_some(picture)
}

fn fits(width: usize, height: usize) -> bool {
    width <= MAX_SIDE && height <= MAX_SIDE && width * height <= MAX_PIXELS
}

fn jpeg(data: &[u8]) -> Option<Grey> {
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::Luma)
        .set_max_width(MAX_SIDE)
        .set_max_height(MAX_SIDE);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    if !fits(width, height) {
        return None;
    }
    let pixels = decoder.decode().ok()?;
    Some(Grey {
        width,
        height,
        pixels,
    })
}

fn png(data: &[u8]) -> Option<Grey> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    if !fits(width, height) {
        return None;
    }
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buffer).ok()?;
    let channels = frame.color_type.samples();
    buffer.truncate(frame.buffer_size());
    // In place, over white: the grey pixel is never ahead of its source.
    for at in 0..buffer.len() / channels {
        let p = &buffer[at * channels..(at + 1) * channels];
        let luma =
            |r: u8, g: u8, b: u8| (u32::from(r) * 77 + u32::from(g) * 150 + u32::from(b) * 29) >> 8;
        let (grey, alpha) = match *p {
            [v] => (u32::from(v), 255),
            [v, a] => (u32::from(v), u32::from(a)),
            [r, g, b] => (luma(r, g, b), 255),
            [r, g, b, a] => (luma(r, g, b), u32::from(a)),
            _ => return None,
        };
        buffer[at] = ((grey * alpha + 255 * (255 - alpha)) / 255) as u8;
    }
    buffer.truncate(width * height);
    buffer.shrink_to_fit();
    Some(Grey {
        width,
        height,
        pixels: buffer,
    })
}

/// Fills `width` x `height`, cutting the long side equally at both ends, and
/// dithers to the panel's 16 greys.
pub fn cover(source: &Grey, width: usize, height: usize) -> Vec<u8> {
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
    dither(&mut out, width);
    out
}

/// Floyd-Steinberg to the values 0, 17, ... 255.
fn dither(pixels: &mut [u8], width: usize) {
    let mut error = vec![0i32; width + 2];
    for row in pixels.chunks_mut(width) {
        let mut next = vec![0i32; width + 2];
        let mut carry = 0;
        for (x, pixel) in row.iter_mut().enumerate() {
            let wanted = (i32::from(*pixel) + (error[x + 1] + carry) / 16).clamp(0, 255);
            let level = (wanted + 8) / 17 * 17;
            let off = wanted - level;
            *pixel = level as u8;
            carry = off * 7;
            next[x] += off * 3;
            next[x + 1] += off * 5;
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
}
