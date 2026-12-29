//! A small anti-aliasing polygon filler in whole numbers: 1/256 pixel coordinates,
//! 16 scan lines per pixel row, one row of coverage in memory.

use crate::geom::{polar, pt, Pt, FULL_TURN_DEG};

/// Bits of a coordinate that are the part of a pixel.
const SUBPIXEL_BITS: u32 = 8;
/// Coordinate units to a pixel.
pub const UNITS_PER_PX: i64 = 1 << SUBPIXEL_BITS;
const SUB: i64 = 16;
const STEP: i64 = UNITS_PER_PX / SUB;
const FULL: u32 = UNITS_PER_PX as u32 * SUB as u32;

/// A union of polygons that is painted in one grey.
#[derive(Default)]
pub struct Shape {
    edges: Vec<Edge>,
}

#[derive(Clone, Copy)]
struct Edge {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    wind: i32,
}

pub fn fix(v: f64) -> i64 {
    const SCALE: f64 = UNITS_PER_PX as f64;
    (v * SCALE).round() as i64
}

impl Shape {
    /// Adds a simple polygon. Its direction does not matter.
    pub fn polygon(&mut self, points: &[Pt]) {
        let q: Vec<(i64, i64)> = points.iter().map(|p| (fix(p.x), fix(p.y))).collect();
        self.fixed_polygon(&q);
    }

    /// The same in 1/256 pixel units.
    pub fn fixed_polygon(&mut self, q: &[(i64, i64)]) {
        const MIN_CORNERS: usize = 3;
        if q.len() < MIN_CORNERS {
            return;
        }
        let pairs = || q.iter().zip(q.iter().cycle().skip(1)).take(q.len());
        let area: i128 = pairs()
            .map(|(a, b)| i128::from(a.0) * i128::from(b.1) - i128::from(b.0) * i128::from(a.1))
            .sum();
        let turn = if area < 0 { -1 } else { 1 };
        for (&(ax, ay), &(bx, by)) in pairs() {
            if ay < by {
                self.edges.push(Edge {
                    x0: ax,
                    y0: ay,
                    x1: bx,
                    y1: by,
                    wind: turn,
                });
            } else if by < ay {
                self.edges.push(Edge {
                    x0: bx,
                    y0: by,
                    x1: ax,
                    y1: ay,
                    wind: -turn,
                });
            }
        }
    }

    pub fn append_to(&self, other: &mut Shape) {
        other.edges.extend_from_slice(&self.edges);
    }

    /// Adds this shape, given around the origin, to `other` four times: mirrored
    /// left to right and top to bottom about `(cx, cy)` (1/256 px).
    pub fn copy_mirrored(&self, other: &mut Shape, cx: i64, cy: i64) {
        for e in &self.edges {
            for (mx, my) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let (x0, y0) = (cx + mx * e.x0, cy + my * e.y0);
                let (x1, y1) = (cx + mx * e.x1, cy + my * e.y1);
                let wind = e.wind * mx as i32;
                other.edges.push(if my > 0 {
                    Edge {
                        x0,
                        y0,
                        x1,
                        y1,
                        wind,
                    }
                } else {
                    Edge {
                        x0: x1,
                        y0: y1,
                        x1: x0,
                        y1: y0,
                        wind,
                    }
                });
            }
        }
    }

    pub fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        if x1 > x0 && y1 > y0 {
            self.polygon(&[pt(x0, y0), pt(x1, y0), pt(x1, y1), pt(x0, y1)]);
        }
    }

    pub fn circle(&mut self, centre: Pt, radius: f64) {
        // A circle has four times as many corners as a quarter of it.
        const CORNERS_PER_PX: f64 = 3.0;
        const MIN_PER_QUARTER: usize = 3;
        const MAX_PER_QUARTER: usize = 12;
        const QUARTERS: usize = 4;
        let n =
            ((radius * CORNERS_PER_PX) as usize).clamp(MIN_PER_QUARTER, MAX_PER_QUARTER) * QUARTERS;
        let points: Vec<Pt> = (0..n)
            .map(|i| polar(centre, radius, i as f64 * FULL_TURN_DEG / n as f64))
            .collect();
        self.polygon(&points);
    }

    /// A line of the given width. Corners are mitred, or bevelled when very sharp,
    /// and the ends of an open line are cut square at the end point.
    pub fn stroke(&mut self, path: &[Pt], width: f64, closed: bool) {
        /// Points this close together are one.
        const SAME_POINT_PX: f64 = 0.01;
        /// The cosine of the turn at which a mitre gives way to a bevel.
        const BEVEL_BELOW_COS: f64 = -0.8;
        let mut p: Vec<Pt> = Vec::with_capacity(path.len());
        for &q in path {
            if p.last().is_none_or(|&l| (q - l).len() > SAME_POINT_PX) {
                p.push(q);
            }
        }
        if closed && p.len() > 2 && (p[0] - p[p.len() - 1]).len() <= SAME_POINT_PX {
            p.pop();
        }
        let n = p.len();
        if n < 2 {
            return;
        }
        let h = width / 2.0;
        let segments = if closed { n } else { n - 1 };
        for i in 0..segments {
            let (a, b) = (p[i], p[(i + 1) % n]);
            let s = (b - a).unit().perp() * h;
            self.polygon(&[a + s, b + s, b - s, a - s]);
        }
        let joints = if closed { 0..n } else { 1..n - 1 };
        for i in joints {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let (d1, d2) = ((b - a).unit(), (c - b).unit());
            let side = if d1.cross(d2) > 0.0 { -h } else { h };
            let (n1, n2) = (d1.perp() * side, d2.perp() * side);
            let cos = d1.dot(d2);
            if cos > BEVEL_BELOW_COS {
                // The tip of the mitre is (n1 + n2) / (1 + cos) from the corner.
                let tip = b + (n1 + n2) * (1.0 / (1.0 + cos));
                self.polygon(&[b, b + n1, tip, b + n2]);
            } else {
                self.polygon(&[b, b + n1, b + n2]);
            }
        }
    }

    /// Paints `grey` over `buf`, a `width` pixel wide image of which only the
    /// first `columns` columns and `rows` rows are touched.
    pub fn paint(&self, buf: &mut [u8], width: usize, columns: usize, rows: usize, grey: u8) {
        if self.edges.is_empty() || columns == 0 || width == 0 {
            return;
        }
        let rows = rows.min(buf.len() / width);
        let columns = columns.min(width);
        let mut order: Vec<u32> = (0..self.edges.len() as u32).collect();
        order.sort_unstable_by_key(|&i| self.edges[i as usize].y0);
        let mut next = 0;
        let mut active: Vec<u32> = Vec::new();
        let mut cross: Vec<(i64, i32)> = Vec::new();
        // Differences of coverage along the row, summed once at its end.
        let mut delta = vec![0i32; columns + 2];
        let right = columns as i64 * UNITS_PER_PX;
        for row in 0..rows {
            let top = row as i64 * UNITS_PER_PX;
            while next < order.len() && self.edges[order[next] as usize].y0 < top + UNITS_PER_PX {
                active.push(order[next]);
                next += 1;
            }
            active.retain(|&i| self.edges[i as usize].y1 > top);
            if active.is_empty() {
                continue;
            }
            for sub in 0..SUB {
                let y = top + sub * STEP + STEP / 2;
                cross.clear();
                for &i in &active {
                    let e = self.edges[i as usize];
                    if e.y0 <= y && y < e.y1 {
                        let (dy, run) = (e.y1 - e.y0, (e.x1 - e.x0) * (y - e.y0));
                        let x = e.x0 + (2 * run + dy).div_euclid(2 * dy);
                        cross.push((x, e.wind));
                    }
                }
                cross.sort_unstable();
                let mut wind = 0;
                let mut from = 0;
                for &(x, w) in &cross {
                    if wind == 0 {
                        from = x;
                    }
                    wind += w;
                    if wind == 0 {
                        let (a, b) = (from.clamp(0, right), x.clamp(0, right));
                        if b > a {
                            add_from(&mut delta, a, 1);
                            add_from(&mut delta, b, -1);
                        }
                    }
                }
            }
            let line = &mut buf[row * width..row * width + columns];
            let mut cover = 0i32;
            for (pixel, d) in line.iter_mut().zip(delta.iter()) {
                cover += d;
                if cover > 0 {
                    let a = cover as u32;
                    let old = u32::from(*pixel);
                    *pixel = ((old * (FULL - a) + u32::from(grey) * a + FULL / 2) / FULL) as u8;
                }
            }
            delta.fill(0);
        }
    }
}

/// Adds coverage from position `x` (1/256 px) to the end of the row.
fn add_from(delta: &mut [i32], x: i64, sign: i32) {
    const WHOLE: i32 = UNITS_PER_PX as i32;
    let i = (x >> SUBPIXEL_BITS) as usize;
    let part = (x & (UNITS_PER_PX - 1)) as i32;
    delta[i] += sign * (WHOLE - part);
    delta[i + 1] += sign * part;
}
