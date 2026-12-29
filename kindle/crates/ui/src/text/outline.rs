//! A glyph's outline, drawn into the rasteriser.

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use rustybuzz::Face;
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};

struct Outline<'a> {
    rasterizer: &'a mut Rasterizer,
    scale: f32,
    dx: f32,
    dy: f32,
    start: Point,
    at: Point,
}

/// No glyph is wider or higher than this.
const MOST_PIXELS: f32 = 512.0;

/// Draws a glyph whose origin is at `(gx, gy)` into the rasterizer, and
/// returns where the rasterizer's top left corner is on the canvas.
pub(super) fn rasterize(
    rasterizer: &mut Rasterizer,
    face: &Face,
    glyph: u16,
    scale: f32,
    (gx, gy): (f32, f32),
) -> Option<(i32, i32)> {
    let bounds = face.glyph_bounding_box(GlyphId(glyph))?;
    let left = (gx + f32::from(bounds.x_min) * scale).floor();
    let top = (gy - f32::from(bounds.y_max) * scale).floor();
    let w = (gx + f32::from(bounds.x_max) * scale).ceil() - left;
    let h = (gy - f32::from(bounds.y_min) * scale).ceil() - top;
    // A broken font must not ask for a huge buffer.
    if !(w >= 1.0 && h >= 1.0 && w <= MOST_PIXELS && h <= MOST_PIXELS) {
        return None;
    }
    // One spare column and row, so that nothing wraps into the next line.
    rasterizer.reset(w as usize + 1, h as usize + 1);
    let mut outline = Outline {
        rasterizer,
        scale,
        dx: gx - left,
        dy: gy - top,
        start: point(0.0, 0.0),
        at: point(0.0, 0.0),
    };
    face.outline_glyph(GlyphId(glyph), &mut outline);
    Some((left as i32, top as i32))
}

impl Outline<'_> {
    fn point(&self, x: f32, y: f32) -> Point {
        // Rounding can put a point of the left edge just outside, and the
        // rasterizer then drops the line, which floods the rest of the glyph.
        let x = (x * self.scale + self.dx).max(0.0);
        point(x, self.dy - y * self.scale)
    }
}

impl OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.point(x, y);
        self.start = self.at;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.point(x, y);
        self.rasterizer.draw_line(self.at, to);
        self.at = to;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (control, to) = (self.point(x1, y1), self.point(x, y));
        self.rasterizer.draw_quad(self.at, control, to);
        self.at = to;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, to) = (self.point(x1, y1), self.point(x2, y2), self.point(x, y));
        self.rasterizer.draw_cubic(self.at, a, b, to);
        self.at = to;
    }

    fn close(&mut self) {
        self.rasterizer.draw_line(self.at, self.start);
        self.at = self.start;
    }
}
