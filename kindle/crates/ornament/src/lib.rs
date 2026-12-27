//! Line art with a Persian book-art character, drawn into 8-bit grey buffers
//! (0 is black, 255 is white). The caller draws any text.

#![forbid(unsafe_code)]

mod chapter;
mod cover;
mod geom;
mod pattern;
mod raster;

pub use chapter::{chapter_end_height, draw_chapter_end};
pub use cover::{cover_variation, draw_cover, text_rect, Variation};
pub use pattern::{draw_pattern, Pattern};

/// The largest width or height that is drawn.
const MAX_SIDE: usize = 8192;

/// A rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// True when `buf` holds a `width` x `height` image that can be drawn.
fn fits(buf: &[u8], width: usize, height: usize) -> bool {
    (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
        && buf.len() >= width * height
}
