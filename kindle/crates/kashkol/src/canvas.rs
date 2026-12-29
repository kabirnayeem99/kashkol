//! An 8-bit grey picture of the whole screen, and the few shapes drawn on it.

pub const BLACK: u8 = 0;
pub const DARK: u8 = 0x55;
pub const LIGHT: u8 = 0xbb;
/// A page whose paper is darker than this is one of night mode
pub const MIDDLE_GREY: u8 = 0x80;
pub const WHITE: u8 = 0xff;
/// A coverage or an alpha of all, and what rounds a division by it
pub const OPAQUE: u32 = u8::MAX as u32;
pub const HALF_OPAQUE: u32 = OPAQUE / 2;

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
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

pub struct Canvas {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Self {
        Canvas {
            width,
            height,
            pixels: vec![WHITE; (width * height) as usize],
        }
    }

    pub fn clear(&mut self) {
        self.pixels.fill(WHITE);
    }

    pub fn fill(&mut self, r: Rect, grey: u8) {
        let x0 = r.x.clamp(0, self.width) as usize;
        let x1 = r.x.saturating_add(r.w).clamp(0, self.width) as usize;
        let y0 = r.y.clamp(0, self.height) as usize;
        let y1 = r.y.saturating_add(r.h).clamp(0, self.height) as usize;
        for y in y0..y1 {
            let row = y * self.width as usize;
            self.pixels[row + x0..row + x1.max(x0)].fill(grey);
        }
    }

    /// A border drawn inside `r`.
    pub fn frame(&mut self, r: Rect, thickness: i32, grey: u8) {
        self.fill(Rect::new(r.x, r.y, r.w, thickness), grey);
        self.fill(Rect::new(r.x, r.y + r.h - thickness, r.w, thickness), grey);
        self.fill(Rect::new(r.x, r.y, thickness, r.h), grey);
        self.fill(Rect::new(r.x + r.w - thickness, r.y, thickness, r.h), grey);
    }

    /// Darkens one pixel towards `ink` by `coverage` out of 255.
    pub fn blend(&mut self, x: i32, y: i32, ink: u8, coverage: u8) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let at = y as usize * self.width as usize + x as usize;
        let (under, a) = (u32::from(self.pixels[at]), u32::from(coverage));
        self.pixels[at] =
            ((under * (OPAQUE - a) + u32::from(ink) * a + HALF_OPAQUE) / OPAQUE) as u8;
    }

    pub fn image(&mut self, x: i32, y: i32, width: u32, grey: &[u8]) {
        if width == 0 {
            return;
        }
        for (row, line) in grey.chunks_exact(width as usize).enumerate() {
            let y = y + row as i32;
            if y < 0 || y >= self.height {
                continue;
            }
            for (column, &value) in line.iter().enumerate() {
                let x = x + column as i32;
                if x >= 0 && x < self.width {
                    self.pixels[y as usize * self.width as usize + x as usize] = value;
                }
            }
        }
    }

    /// A filled circle.
    pub fn dot(&mut self, cx: i32, cy: i32, radius: i32, grey: u8) {
        for dy in -radius..=radius {
            let half = f64::from(radius * radius - dy * dy).sqrt() as i32;
            self.fill(Rect::new(cx - half, cy + dy, 2 * half + 1, 1), grey);
        }
    }
}
