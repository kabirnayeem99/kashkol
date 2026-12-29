//! What a font looks like, for choosing one.

use std::path::Path;

use ab_glyph_rasterizer::Rasterizer;
use rustybuzz::{Face, UnicodeBuffer};

use super::outline::rasterize;
use crate::canvas::Canvas;

/// One line of `text` in the single font at `file`, `width` × `height` greys,
/// for showing what a font looks like. `None` if the font cannot be read or
/// lacks a letter of the text.
pub fn sample(file: &Path, text: &str, width: usize, height: usize) -> Option<Vec<u8>> {
    let data = std::fs::read(file).ok()?;
    let face = Face::from_slice(&data, 0)?;
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(text);
    // Direction and script come from the text, which is in one script.
    buffer.guess_segment_properties();
    let shaped = rustybuzz::shape(&face, &[], buffer);
    if shaped.glyph_infos().iter().any(|g| g.glyph_id == 0) {
        return None;
    }
    let units = |v: i32| v as f32;
    let tall = units(i32::from(face.ascender()) - i32::from(face.descender()));
    let long: f32 = (shaped.glyph_positions().iter())
        .map(|p| units(p.x_advance))
        .sum();
    let scale = (height as f32 / tall).min(width as f32 / long);
    let baseline = f32::from(face.ascender()) * scale;
    let mut canvas = Canvas::new(width as u32, height as u32);
    let mut rasterizer = Rasterizer::new(1, 1);
    let mut pen = 0.0;
    for (glyph, place) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        let at = (
            pen + units(place.x_offset) * scale,
            baseline - units(place.y_offset) * scale,
        );
        pen += units(place.x_advance) * scale;
        let Ok(id) = u16::try_from(glyph.glyph_id) else {
            continue;
        };
        let Some((left, top)) = rasterize(&mut rasterizer, &face, id, scale, at) else {
            continue;
        };
        rasterizer.for_each_pixel_2d(|x, y, coverage| {
            let ink = (coverage.min(1.0) * f32::from(u8::MAX)) as u8;
            canvas.blend(left + x as i32, top + y as i32, 0, ink);
        });
    }
    Some(canvas.pixels)
}
