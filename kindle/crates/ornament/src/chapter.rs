//! The chapter-end ornament: an eight-pointed star between two short lines.

use crate::geom::{polar, pt, Pt};
use crate::raster::Shape;

/// The height that suits an ornament `width` pixels wide.
pub fn chapter_end_height(width: usize) -> usize {
    (width.min(crate::MAX_SIDE) / 7).max(5) | 1
}

/// The outline of two squares of circumradius `r`, one turned by 45 degrees.
pub(crate) fn star8(centre: Pt, r: f64) -> Vec<Pt> {
    // The inner corners lie at cos 45 / cos 22.5 of the outer radius.
    let inner = r * 0.765_366_864_730_18;
    (0..16)
        .map(|i| {
            let radius = if i % 2 == 0 { r } else { inner };
            polar(centre, radius, f64::from(i) * 22.5)
        })
        .collect()
}

/// Draws the ornament in black over what is already in `buf`, centred. It is
/// `width` wide and about [`chapter_end_height`] high. Does nothing if `buf`
/// is smaller than `width * height`.
pub fn draw_chapter_end(buf: &mut [u8], width: usize, height: usize) {
    if !crate::fits(buf, width, height) || width < 5 || height < 3 {
        return;
    }
    let (w, h) = (width as f64, height as f64);
    let c = pt(w / 2.0, h / 2.0);
    let r = (w / 14.0).min(h / 2.0 - 0.5).max(1.5);
    let line = (r / 8.0).max(1.0);

    let mut ink = Shape::default();
    if r >= 9.0 {
        // Two squares, one turned by 45 degrees.
        for turn in [0.0, 45.0] {
            let square: Vec<Pt> = (0..4)
                .map(|i| polar(c, r - line / 2.0, turn + 90.0 * f64::from(i)))
                .collect();
            ink.stroke(&square, line, true);
        }
    } else {
        ink.polygon(&star8(c, r));
    }
    // Each line swells a little next to the star and runs out to a point.
    for side in [-1.0, 1.0] {
        let at = |u: f64, v: f64| pt(c.x + side * u, c.y + v);
        let from = r * 1.75;
        let to = w / 2.0 - 1.0;
        if to - from > 3.0 {
            let thick = line * 0.62;
            ink.polygon(&[
                at(from, 0.0),
                at(from + thick * 2.5, -thick),
                at(to, -0.25),
                at(to, 0.25),
                at(from + thick * 2.5, thick),
            ]);
        }
    }
    ink.paint(buf, width, width, height, 0);
}
