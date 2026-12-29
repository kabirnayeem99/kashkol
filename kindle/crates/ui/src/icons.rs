//! The icons, made from `icons/*.svg` while building (see `build.rs`), and the
//! ones that stand for a value. Phosphor Icons, MIT: `icons/LICENSE-phosphor`.

use ab_glyph_rasterizer::{Rasterizer, point};

use crate::canvas::{Canvas, Rect};

/// Coordinates are this many steps to one unit of the view box.
const UNIT: f32 = 32.0;

pub struct Layer {
    pub grey: u8,
    /// Stroke width, or 0 for a filled shape.
    pub width: i16,
    pub points: &'static [(i16, i16)],
    /// Where each contour ends in `points`.
    pub ends: &'static [u16],
}

pub struct Shape {
    /// Side of the square view box.
    pub size: u32,
    pub layers: &'static [Layer],
}

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// A reference to a shape, compared by identity.
#[derive(Clone, Copy)]
pub struct Icon(pub &'static Shape);

impl PartialEq for Icon {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for Icon {}

impl std::fmt::Debug for Icon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = ALL.iter().find(|(_, s)| std::ptr::eq(*s, self.0));
        f.write_str(name.map_or("?", |n| n.0))
    }
}

/// What the icon paints when drawn `side` wide, from its corner: the empty
/// room of its box left out.
pub fn ink(icon: Icon, side: i32) -> Rect {
    let (mut left, mut top) = (f32::MAX, f32::MAX);
    let (mut right, mut bottom) = (f32::MIN, f32::MIN);
    for layer in icon.0.layers {
        let half = f32::from(layer.width) / 2.0;
        for &(x, y) in layer.points {
            (left, right) = (
                left.min(f32::from(x) - half),
                right.max(f32::from(x) + half),
            );
            (top, bottom) = (
                top.min(f32::from(y) - half),
                bottom.max(f32::from(y) + half),
            );
        }
    }
    if left > right {
        return Rect::new(0, 0, side, side);
    }
    let scale = side as f32 / (icon.0.size as f32 * UNIT);
    let at = |v: f32| (v * scale).round() as i32;
    Rect::new(
        at(left),
        at(top),
        at(right) - at(left),
        at(bottom) - at(top),
    )
}

/// The battery's levels step by this many percent; below the last it warns.
const BATTERY_STEP: i64 = 100 / STEPS_OF_BATTERY;
const STEPS_OF_BATTERY: i64 = 10;
const NEARLY_EMPTY: i64 = 15;
const WHOLE: i64 = 100;
/// The least the small battery shows.
const LEAST_SHOWN: i64 = 5;
/// The steps of light above none.
const LIGHT_STEPS: i64 = 3;
/// Outlines may reach past the view box by this part of the side.
const REACH_PART: i32 = 8;
/// A pixel covered in full, and a pixel's middle from its corner.
const FULLY: f32 = u8::MAX as f32;
const PIXEL_MIDDLE: f32 = 0.5;

/// The battery at its level in steps of ten, charging, or nearly empty.
pub fn battery(percent: i64, charging: bool) -> Icon {
    const STEPS: [&Shape; 10] = [
        &BATT10, &BATT20, &BATT30, &BATT40, &BATT50, &BATT60, &BATT70, &BATT80, &BATT90, &BATT100,
    ];
    Icon(if charging {
        &BATTCHG
    } else if percent <= NEARLY_EMPTY {
        &BATTERY_WARNING
    } else {
        STEPS[battery_step(percent.min(WHOLE))]
    })
}

/// The place of the battery picture nearest to `percent`.
fn battery_step(percent: i64) -> usize {
    ((percent + BATTERY_STEP / 2) / BATTERY_STEP - 1) as usize
}

/// The small battery of the reading status line.
pub fn small_battery(percent: i64) -> Icon {
    const STEPS: [&Shape; 10] = [
        &TINY_BATT10,
        &TINY_BATT20,
        &TINY_BATT30,
        &TINY_BATT40,
        &TINY_BATT50,
        &TINY_BATT60,
        &TINY_BATT70,
        &TINY_BATT80,
        &TINY_BATT90,
        &TINY_BATT100,
    ];
    Icon(STEPS[battery_step(percent.clamp(LEAST_SHOWN, WHOLE))])
}

/// Off, connecting, without internet, or 1 to 3 bars.
pub fn wifi(on: bool, connecting: bool, no_internet: bool, bars: i64) -> Icon {
    Icon(match (on, connecting, no_internet, bars) {
        (false, ..) => &WIFIOFF,
        (_, true, ..) => &WIFICON,
        (_, _, true, _) => &NONET,
        (_, _, _, ..=0) => &WIFIOFF,
        (_, _, _, 1) => &WIFI1,
        (_, _, _, 2) => &WIFI2,
        _ => &WIFI,
    })
}

pub fn warmth(level: i64, most: i64) -> Icon {
    Icon(if level <= 0 {
        &WARMTH0
    } else if level * 2 <= most {
        &WARMTH1
    } else {
        &WARMTH2
    })
}

/// Off, low, middle or high.
pub fn light(level: i64, max: i64) -> Icon {
    let most = max.max(1);
    let third = (level.clamp(0, most) * LIGHT_STEPS + most - 1) / most;
    Icon([&LIGHT0, &LIGHT1, &LIGHT2, &LIGHT3][third as usize])
}

/// Buffers for drawing icons, kept from one to the next.
pub struct Painter {
    rasterizer: Rasterizer,
    coverage: Vec<f32>,
}

impl Default for Painter {
    fn default() -> Self {
        Painter {
            rasterizer: Rasterizer::new(1, 1),
            coverage: Vec::new(),
        }
    }
}

impl Painter {
    /// A black line with round ends and joins through `points`.
    pub fn line(&mut self, canvas: &mut Canvas, points: &[(f32, f32)], width: f32) {
        self.line_in(canvas, points, width, 0);
    }

    /// The same in `ink`.
    pub fn line_in(&mut self, canvas: &mut Canvas, points: &[(f32, f32)], width: f32, ink: u8) {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let reach = width / 2.0 + 1.0;
            let x = (a.0.min(b.0) - reach).floor() as i32;
            let y = (a.1.min(b.1) - reach).floor() as i32;
            let w = ((a.0.max(b.0) + reach).ceil() as i32 - x).max(0) as usize;
            let h = ((a.1.max(b.1) + reach).ceil() as i32 - y).max(0) as usize;
            self.coverage.clear();
            self.coverage.resize(w * h, 0.0);
            let at = |p: (f32, f32)| (p.0 - x as f32, p.1 - y as f32);
            stroke(&mut self.coverage, w, h, at(a), at(b), width / 2.0);
            for (i, &c) in self.coverage.iter().enumerate() {
                if c > 0.0 {
                    let (px, py) = ((i % w) as i32, (i / w) as i32);
                    canvas.blend(x + px, y + py, ink, (c * FULLY).round() as u8);
                }
            }
        }
    }

    /// Draws `icon` in the square `side` wide with its corner at (`x`, `y`).
    pub fn draw(&mut self, canvas: &mut Canvas, icon: Icon, x: i32, y: i32, side: i32) {
        self.draw_in(canvas, icon, x, y, side, 0);
    }

    /// The same with the black parts in `ink`.
    pub fn draw_in(&mut self, canvas: &mut Canvas, icon: Icon, x: i32, y: i32, side: i32, ink: u8) {
        // Heavy outlines may reach a little past the view box.
        let margin = side / REACH_PART + 1;
        let area = Rect::new(x, y, side, side).inset(-margin);
        if area.intersect(canvas.clip()).is_empty() || side <= 0 {
            return;
        }
        let (w, h) = (area.w as usize, area.h as usize);
        let scale = side as f32 / (icon.0.size as f32 * UNIT);
        let place = |p: (i16, i16)| {
            (
                f32::from(p.0) * scale + margin as f32,
                f32::from(p.1) * scale + margin as f32,
            )
        };
        for layer in icon.0.layers {
            let grey = if layer.grey == 0 { ink } else { layer.grey };
            let mut start = 0;
            if layer.width == 0 {
                self.rasterizer.reset(w, h);
                for &end in layer.ends {
                    let contour = &layer.points[start..usize::from(end)];
                    start = usize::from(end);
                    let Some(&last) = contour.last() else {
                        continue;
                    };
                    let mut from = place(last);
                    for &p in contour {
                        let to = place(p);
                        self.rasterizer
                            .draw_line(point(from.0, from.1), point(to.0, to.1));
                        from = to;
                    }
                }
                self.rasterizer.for_each_pixel_2d(|px, py, c| {
                    let c = (c.abs().min(1.0) * FULLY).round() as u8;
                    if c > 0 {
                        canvas.blend(area.x + px as i32, area.y + py as i32, grey, c);
                    }
                });
            } else {
                self.coverage.clear();
                self.coverage.resize(w * h, 0.0);
                let half = f32::from(layer.width) * scale / 2.0;
                for &end in layer.ends {
                    let contour = &layer.points[start..usize::from(end)];
                    start = usize::from(end);
                    for pair in contour.windows(2) {
                        stroke(
                            &mut self.coverage,
                            w,
                            h,
                            place(pair[0]),
                            place(pair[1]),
                            half,
                        );
                    }
                }
                for (at, &c) in self.coverage.iter().enumerate() {
                    if c > 0.0 {
                        let (px, py) = ((at % w) as i32, (at / w) as i32);
                        canvas.blend(area.x + px, area.y + py, grey, (c * FULLY).round() as u8);
                    }
                }
            }
        }
    }
}

/// Marks the pixels within `half` of the segment, which gives round ends and joins.
fn stroke(into: &mut [f32], w: usize, h: usize, a: (f32, f32), b: (f32, f32), half: f32) {
    let reach = half + 1.0;
    let x0 = (a.0.min(b.0) - reach).max(0.0) as usize;
    let x1 = ((a.0.max(b.0) + reach).max(0.0) as usize).min(w);
    let y0 = (a.1.min(b.1) - reach).max(0.0) as usize;
    let y1 = ((a.1.max(b.1) + reach).max(0.0) as usize).min(h);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx * dx + dy * dy;
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + PIXEL_MIDDLE - a.0, y as f32 + PIXEL_MIDDLE - a.1);
            let t = if length > 0.0 {
                ((px * dx + py * dy) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let c = (half + PIXEL_MIDDLE - (px - t * dx).hypot(py - t * dy)).clamp(0.0, 1.0);
            let pixel = &mut into[y * w + x];
            *pixel = pixel.max(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_icons_follow_the_value() {
        assert_eq!(battery(100, false), Icon(&BATT100));
        assert_eq!(battery(76, false), Icon(&BATT80));
        assert_eq!(battery(16, false), Icon(&BATT20));
        assert_eq!(battery(15, false), Icon(&BATTERY_WARNING));
        assert_eq!(battery(3, true), Icon(&BATTCHG));
        assert_eq!(wifi(false, false, false, 3), Icon(&WIFIOFF));
        assert_eq!(wifi(true, false, false, 2), Icon(&WIFI2));
        assert_eq!(light(0, 24), Icon(&LIGHT0));
        assert_eq!(light(1, 24), Icon(&LIGHT1));
        assert_eq!(light(9, 24), Icon(&LIGHT2));
        assert_eq!(light(24, 24), Icon(&LIGHT3));
    }

    #[test]
    fn every_icon_marks_the_paper() {
        let mut painter = Painter::default();
        for (name, shape) in ALL {
            let mut canvas = Canvas::new(80, 80);
            painter.draw(&mut canvas, Icon(shape), 8, 8, 64);
            assert!(canvas.pixels.iter().any(|&p| p < 0x80), "{name}");
        }
    }
}
