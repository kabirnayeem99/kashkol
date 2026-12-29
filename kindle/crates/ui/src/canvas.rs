//! An 8-bit grey picture of the whole screen, and the shapes drawn on it.
//!
//! Taken over from the app's `canvas.rs`. What differs: the size is given to
//! `new` (no `WIDTH` and `HEIGHT` constants), everything is cut to `clip`, and
//! there are rounded boxes and `invert`. `dot` is now `disc`.

pub const BLACK: u8 = 0;
pub const DARK: u8 = 0x55;
pub const MID: u8 = 0x77;
pub const LIGHT: u8 = 0xbb;
/// The design's pale grey: separators and empty tracks.
pub const PALE: u8 = 0xcc;
pub const WHITE: u8 = 0xff;

/// Coverage of a whole pixel, and from how much a hard edge takes it.
const FULLY: u8 = u8::MAX;
const HALF_COVERED: u8 = FULLY / 2 + 1;
/// A pixel's middle, from its corner.
const PIXEL_MIDDLE: f32 = 0.5;
/// Past the last pixel a rounded triangle can reach.
const BEYOND: i32 = 2;
const CORNERS: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn inset(&self, by: i32) -> Rect {
        Rect::new(self.x + by, self.y + by, self.w - 2 * by, self.h - 2 * by)
    }

    pub fn intersect(&self, other: Rect) -> Rect {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let w = self.right().min(other.right()) - x;
        let h = self.bottom().min(other.bottom()) - y;
        Rect::new(x, y, w.max(0), h.max(0))
    }

    /// The smallest rectangle holding both.
    pub fn union(&self, other: Rect) -> Rect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return *self;
        }
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Rect::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }

    /// Whether they overlap or share an edge.
    pub fn touches(&self, other: Rect) -> bool {
        self.x <= other.right()
            && other.x <= self.right()
            && self.y <= other.bottom()
            && other.y <= self.bottom()
    }
}

pub struct Canvas {
    pub pixels: Vec<u8>,
    width: i32,
    height: i32,
    clip: Rect,
    /// No greys from smoothed edges: a pixel is inked or left.
    hard: bool,
}

impl Canvas {
    /// Draws into a picture the caller has: `width * height` greys, row after
    /// row. `pixels` gives them back.
    pub fn over(pixels: Vec<u8>, width: u32, height: u32) -> Self {
        assert_eq!(pixels.len(), (width * height) as usize, "a whole picture");
        Canvas {
            pixels,
            ..Canvas::new(0, 0)
        }
        .sized(width, height)
    }

    fn sized(mut self, width: u32, height: u32) -> Self {
        self.width = width as i32;
        self.height = height as i32;
        self.clip = Rect::new(0, 0, self.width, self.height);
        self
    }

    pub fn new(width: u32, height: u32) -> Self {
        Canvas {
            pixels: vec![WHITE; (width * height) as usize],
            width: width as i32,
            height: height as i32,
            clip: Rect::new(0, 0, width as i32, height as i32),
            hard: false,
        }
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// Limits all drawing to `r`; `bounds()` lifts the limit.
    pub fn set_clip(&mut self, r: Rect) {
        self.clip = r.intersect(self.bounds());
    }

    /// Turns smoothing off, for pictures of pure black and white.
    pub fn set_hard(&mut self, on: bool) {
        self.hard = on;
    }

    pub fn clip(&self) -> Rect {
        self.clip
    }

    pub fn clear(&mut self) {
        self.fill(self.bounds(), WHITE);
    }

    fn row(&mut self, x0: i32, x1: i32, y: i32) -> &mut [u8] {
        let start = (y * self.width + x0) as usize;
        &mut self.pixels[start..start + (x1 - x0) as usize]
    }

    pub fn fill(&mut self, r: Rect, grey: u8) {
        let r = r.intersect(self.clip);
        for y in r.y..r.bottom() {
            self.row(r.x, r.right(), y).fill(grey);
        }
    }

    pub fn invert(&mut self, r: Rect) {
        let r = r.intersect(self.clip);
        for y in r.y..r.bottom() {
            for pixel in self.row(r.x, r.right(), y) {
                *pixel = !*pixel;
            }
        }
    }

    /// A border drawn inside `r`.
    pub fn frame(&mut self, r: Rect, thickness: i32, grey: u8) {
        self.fill(Rect::new(r.x, r.y, r.w, thickness), grey);
        self.fill(Rect::new(r.x, r.bottom() - thickness, r.w, thickness), grey);
        self.fill(Rect::new(r.x, r.y, thickness, r.h), grey);
        self.fill(Rect::new(r.right() - thickness, r.y, thickness, r.h), grey);
    }

    /// Darkens (or lightens) one pixel towards `ink` by `coverage` out of 255.
    pub fn blend(&mut self, x: i32, y: i32, ink: u8, coverage: u8) {
        if !self.clip.contains(x, y) {
            return;
        }
        let coverage = match self.hard {
            true if coverage < HALF_COVERED => return,
            true => FULLY,
            false => coverage,
        };
        let at = (y * self.width + x) as usize;
        let (under, a) = (u32::from(self.pixels[at]), u32::from(coverage));
        let full = u32::from(FULLY);
        let mixed = under * (full - a) + u32::from(ink) * a;
        self.pixels[at] = ((mixed + full / 2) / full) as u8;
    }

    /// Copies a grey picture `width` pixels wide with its corner at (`x`, `y`).
    pub fn image(&mut self, x: i32, y: i32, width: u32, grey: &[u8]) {
        if width == 0 {
            return;
        }
        let w = width as i32;
        let area = Rect::new(x, y, w, (grey.len() / width as usize) as i32).intersect(self.clip);
        for row in area.y..area.bottom() {
            let from = ((row - y) * w + area.x - x) as usize;
            self.row(area.x, area.right(), row)
                .copy_from_slice(&grey[from..from + area.w as usize]);
        }
    }

    /// Sets to `grey` each pixel of `r` whose middle `inside` accepts: hard
    /// edges, no greys of its own.
    pub fn hard(&mut self, r: Rect, grey: u8, inside: impl Fn(f32, f32) -> bool) {
        let r = r.intersect(self.clip);
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                if inside(x as f32 + PIXEL_MIDDLE, y as f32 + PIXEL_MIDDLE) {
                    self.pixels[(y * self.width + x) as usize] = grey;
                }
            }
        }
    }

    /// A triangle with rounded corners, solid or only its outline, in black on
    /// white with hard edges. `corners` go round it.
    pub fn triangle(&mut self, corners: [(f32, f32); CORNERS], round: f32, outline: Option<f32>) {
        let xs = corners.map(|c| c.0);
        let ys = corners.map(|c| c.1);
        let low = |v: [f32; CORNERS]| v.into_iter().fold(f32::MAX, f32::min);
        let high = |v: [f32; CORNERS]| v.into_iter().fold(f32::MIN, f32::max);
        let (x, y) = ((low(xs) - round) as i32 - 1, (low(ys) - round) as i32 - 1);
        let area = Rect::new(
            x,
            y,
            (high(xs) + round) as i32 + BEYOND - x,
            (high(ys) + round) as i32 + BEYOND - y,
        );
        self.hard(area, BLACK, |px, py| {
            let mut near = f32::MAX;
            let mut sides = [false; 2];
            for i in 0..corners.len() {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                let (dx, dy) = (px - a.0, py - a.1);
                let t = ((dx * ex + dy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
                near = near.min((dx - t * ex).hypot(dy - t * ey));
                sides[usize::from(ex * dy - ey * dx > 0.0)] = true;
            }
            // Negative inside the corners' triangle.
            let distance = if sides[0] && sides[1] { near } else { -near };
            distance <= round && outline.is_none_or(|width| distance > round - width)
        });
    }

    /// A filled box with rounded corners.
    pub fn round(&mut self, r: Rect, radius: i32, grey: u8) {
        self.ring(r, radius, i32::MAX, grey);
    }

    /// A rounded border of `thickness` drawn inside `r`.
    pub fn round_frame(&mut self, r: Rect, radius: i32, thickness: i32, grey: u8) {
        self.ring(r, radius, thickness, grey);
    }

    /// A filled circle.
    pub fn disc(&mut self, cx: i32, cy: i32, radius: i32, grey: u8) {
        self.round(
            Rect::new(cx - radius, cy - radius, 2 * radius, 2 * radius),
            radius,
            grey,
        );
    }

    fn ring(&mut self, r: Rect, radius: i32, thickness: i32, grey: u8) {
        let seen = r.intersect(self.clip);
        if seen.is_empty() {
            return;
        }
        let radius = radius.min(r.w / 2).min(r.h / 2).max(0);
        let solid = thickness > r.w.min(r.h) / 2;
        // How much of the pixel lies inside the box shrunk by `by`.
        let inside = |x: i32, y: i32, by: i32| -> f32 {
            let (half_w, half_h) = (r.w as f32 / 2.0 - by as f32, r.h as f32 / 2.0 - by as f32);
            let corner = (radius - by).max(0) as f32;
            let px = (x as f32 + PIXEL_MIDDLE - r.x as f32 - r.w as f32 / 2.0).abs();
            let py = (y as f32 + PIXEL_MIDDLE - r.y as f32 - r.h as f32 / 2.0).abs();
            let (qx, qy) = (px - (half_w - corner), py - (half_h - corner));
            let distance = if qx > 0.0 && qy > 0.0 {
                qx.hypot(qy) - corner
            } else {
                qx.max(qy) - corner
            };
            (PIXEL_MIDDLE - distance).clamp(0.0, 1.0)
        };
        let edge = radius.max(if solid { 0 } else { thickness }) + 1;
        for y in seen.y..seen.bottom() {
            let middle_row = y >= r.y + edge && y < r.bottom() - edge;
            let mut x = seen.x;
            while x < seen.right() {
                // The long straight middle needs no arithmetic per pixel.
                if x >= r.x + edge && x < r.right() - edge {
                    let end = seen.right().min(r.right() - edge);
                    let straight = solid || y < r.y + thickness || y >= r.bottom() - thickness;
                    if straight {
                        self.row(x, end, y).fill(grey);
                        x = end;
                        continue;
                    }
                    if middle_row || y >= r.y + thickness && y < r.bottom() - thickness {
                        x = end;
                        continue;
                    }
                }
                let mut cover = inside(x, y, 0);
                if !solid {
                    cover -= inside(x, y, thickness);
                }
                if cover > 0.0 {
                    self.blend(x, y, grey, (cover * f32::from(FULLY)).round() as u8);
                }
                x += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_drawn_outside_the_clip() {
        let mut c = Canvas::new(40, 40);
        c.set_clip(Rect::new(10, 10, 10, 10));
        c.fill(c.bounds(), BLACK);
        c.round(Rect::new(-5, -5, 60, 60), 12, BLACK);
        c.image(5, 5, 30, &[0; 900]);
        let dark = c.pixels.iter().filter(|&&p| p != WHITE).count();
        assert_eq!(dark, 100);
    }

    #[test]
    fn a_rounded_frame_is_hollow() {
        let mut c = Canvas::new(100, 100);
        c.round_frame(Rect::new(0, 0, 100, 100), 20, 4, BLACK);
        assert_eq!(c.pixels[50 * 100 + 1], BLACK);
        assert_eq!(c.pixels[50 * 100 + 50], WHITE);
        assert_eq!(c.pixels[2 * 100 + 50], BLACK);
        assert_eq!(c.pixels[0], WHITE);
    }
}
