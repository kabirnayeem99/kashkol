//! The cross over a page's top-left corner that closes the book, while "Show
//! close button" is on. It is drawn over the finished page, so that the pages
//! kept ahead and on disk do not have it.

use crate::canvas::{Canvas, DARK};
use crate::layout::ScreenMetrics;

/// The design's measures: the box of the cross from both edges, how far its
/// lines end inside it, their width, and the corner a finger may tap.
const AT: i32 = 35;
const SIDE: i32 = 32;
const INSET: i32 = 3;
const STROKE: i32 = 4;
const CORNER: i32 = 160;
/// Of a pixel, from its edge.
const MIDDLE: f32 = 0.5;
/// The coverage of a pixel wholly under a line.
const WHOLE: f32 = u8::MAX as f32;

/// Whether a tap at (`x`, `y`) closes the book.
pub(super) fn corner(metrics: &ScreenMetrics, x: i32, y: i32) -> bool {
    x < metrics.scale(CORNER) && y < metrics.scale(CORNER)
}

/// Two lines with round ends, smoothed at their edges.
pub(super) fn draw(canvas: &mut Canvas, metrics: &ScreenMetrics) {
    let (at, side) = (metrics.scale(AT), metrics.scale(SIDE));
    let inset = metrics.scale(INSET) as f32;
    let half = metrics.scale(STROKE) as f32 / 2.0;
    let length = side as f32 - 2.0 * inset;
    for y in 0..side {
        for x in 0..side {
            // From the middle of the pixel, measured from the first line's start.
            let (u, v) = (x as f32 + MIDDLE - inset, y as f32 + MIDDLE - inset);
            // The second line is the first one seen in a mirror.
            let far = from_diagonal(u, v, length).min(from_diagonal(length - u, v, length));
            let coverage = ((half + MIDDLE - far).clamp(0.0, 1.0) * WHOLE) as u8;
            if coverage > 0 {
                canvas.blend(at + x, at + y, DARK, coverage);
            }
        }
    }
}

/// How far (`u`, `v`) is from the line from (0, 0) to (`length`, `length`).
fn from_diagonal(u: f32, v: f32, length: f32) -> f32 {
    let along = ((u + v) / 2.0).clamp(0.0, length);
    (u - along).hypot(v - along)
}
