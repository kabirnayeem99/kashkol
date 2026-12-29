//! The chapter-end ornament: an eight-pointed star between two short lines.

use crate::geom::{polar, pt, Pt, FULL_TURN_DEG, QUARTER_TURN_DEG};
use crate::raster::Shape;

/// The corners of an eight-pointed star, the points and the ones between.
pub(crate) const STAR8_CORNERS: u8 = 16;
/// The angle from one corner of the star to the next.
pub(crate) const STAR8_STEP_DEG: f64 = FULL_TURN_DEG / STAR8_CORNERS as f64;
pub(crate) const SQUARE_CORNERS: u8 = 4;

/// The height that suits an ornament `width` pixels wide.
pub fn chapter_end_height(width: usize) -> usize {
    const WIDTH_PER_HEIGHT: usize = 7;
    const MIN_HEIGHT_PX: usize = 5;
    // Odd, so that there is a middle row.
    (width.min(crate::MAX_SIDE) / WIDTH_PER_HEIGHT).max(MIN_HEIGHT_PX) | 1
}

/// The outline of two squares of circumradius `r`, one turned by 45 degrees.
pub(crate) fn star8(centre: Pt, r: f64) -> Vec<Pt> {
    // The inner corners lie at cos 45 / cos 22.5 of the outer radius.
    const INNER_PER_OUTER: f64 = 0.765_366_864_730_18;
    let inner = r * INNER_PER_OUTER;
    (0..STAR8_CORNERS)
        .map(|i| {
            let radius = if i % 2 == 0 { r } else { inner };
            polar(centre, radius, f64::from(i) * STAR8_STEP_DEG)
        })
        .collect()
}

/// Draws the ornament in black over what is already in `buf`, centred. It is
/// `width` wide and about [`chapter_end_height`] high. Does nothing if `buf`
/// is smaller than `width * height`.
pub fn draw_chapter_end(buf: &mut [u8], width: usize, height: usize) {
    const MIN_WIDTH_PX: usize = 5;
    const MIN_HEIGHT_PX: usize = 3;
    // The star's radius, and what follows from it.
    const WIDTH_PER_RADIUS: f64 = 14.0;
    const CLEAR_PX: f64 = 0.5;
    const MIN_RADIUS_PX: f64 = 1.5;
    const RADIUS_PER_LINE: f64 = 8.0;
    /// From this radius on the star is two stroked squares, below it filled.
    const SQUARES_FROM_RADIUS_PX: f64 = 9.0;
    const SECOND_SQUARE_DEG: f64 = 45.0;
    // The short lines: where they start, how short is too short, and their shape.
    const RULE_START_PER_RADIUS: f64 = 1.75;
    const MIN_RULE_PX: f64 = 3.0;
    const HALF_THICK_PER_LINE: f64 = 0.62;
    const SWELL_PER_HALF_THICK: f64 = 2.5;
    const HALF_TIP_PX: f64 = 0.25;
    if !crate::fits(buf, width, height) || width < MIN_WIDTH_PX || height < MIN_HEIGHT_PX {
        return;
    }
    let (w, h) = (width as f64, height as f64);
    let c = pt(w / 2.0, h / 2.0);
    let r = (w / WIDTH_PER_RADIUS)
        .min(h / 2.0 - CLEAR_PX)
        .max(MIN_RADIUS_PX);
    let line = (r / RADIUS_PER_LINE).max(1.0);

    let mut ink = Shape::default();
    if r >= SQUARES_FROM_RADIUS_PX {
        // Two squares, one turned by 45 degrees.
        for turn in [0.0, SECOND_SQUARE_DEG] {
            let square: Vec<Pt> = (0..SQUARE_CORNERS)
                .map(|i| polar(c, r - line / 2.0, turn + QUARTER_TURN_DEG * f64::from(i)))
                .collect();
            ink.stroke(&square, line, true);
        }
    } else {
        ink.polygon(&star8(c, r));
    }
    // Each line swells a little next to the star and runs out to a point.
    for side in [-1.0, 1.0] {
        let at = |u: f64, v: f64| pt(c.x + side * u, c.y + v);
        let from = r * RULE_START_PER_RADIUS;
        let to = w / 2.0 - 1.0;
        if to - from > MIN_RULE_PX {
            let thick = line * HALF_THICK_PER_LINE;
            ink.polygon(&[
                at(from, 0.0),
                at(from + thick * SWELL_PER_HALF_THICK, -thick),
                at(to, -HALF_TIP_PX),
                at(to, HALF_TIP_PX),
                at(from + thick * SWELL_PER_HALF_THICK, thick),
            ]);
        }
    }
    ink.paint(buf, width, width, height, 0);
}
