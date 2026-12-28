//! Title covers: a double border, a pointed medallion (toranj) with a pendant
//! above and below, and four matching corners.
//!
//! Everything is laid out in one quarter, measured from the centre, mirrored
//! into the other three, and only the top left quarter of the pixels is
//! rendered and then copied. The cover is therefore exactly symmetric.

use crate::chapter::star8;
use crate::geom::{cubic, lobe, pt, Pt};
use crate::raster::Shape;
use crate::Rect;

/// The five looks of a cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variation {
    /// White ground, plain medallion, light grey corners.
    White,
    /// Light grey ground with a white, lobed medallion.
    Grey,
    /// Dark grey ground, white lines.
    Dark,
    /// Black ground, lobed medallion, grey lines.
    Black,
    /// White ground with black corners.
    Ink,
}

struct CoverStyle {
    ground: u8,
    field: u8,
    corner: u8,
    line: u8,
    fine: u8,
    text: u8,
    lobed: bool,
}

impl Variation {
    pub const ALL: [Variation; 5] = [
        Variation::White,
        Variation::Grey,
        Variation::Dark,
        Variation::Black,
        Variation::Ink,
    ];

    fn style(self) -> CoverStyle {
        let l = |ground, field, corner, line, fine, text, lobed| CoverStyle {
            ground,
            field,
            corner,
            line,
            fine,
            text,
            lobed,
        };
        match self {
            Variation::White => l(255, 255, 238, 0, 68, 0, false),
            Variation::Grey => l(221, 255, 255, 17, 68, 0, true),
            Variation::Dark => l(51, 51, 68, 238, 187, 255, false),
            Variation::Black => l(0, 0, 0, 221, 153, 255, true),
            Variation::Ink => l(255, 255, 17, 0, 68, 0, true),
        }
    }

    /// The grey for the title and author.
    pub fn text_grey(self) -> u8 {
        self.style().text
    }
}

/// The same title always gets the same variation (FNV-1a, spread over the five).
pub fn cover_variation(title: &str) -> Variation {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in title.as_bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    Variation::ALL[((h ^ (h >> 32)) % 5) as usize]
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Detail {
    /// Below 70 px: border only.
    Border,
    /// Below 120 px: border and medallion outline.
    Outline,
    /// Medium sizes, about 214 px.
    Simple,
    /// About 280 px and up.
    Full,
}

fn detail(width: usize) -> Detail {
    match width {
        0..=69 => Detail::Border,
        70..=119 => Detail::Outline,
        120..=259 => Detail::Simple,
        _ => Detail::Full,
    }
}

/// Border sizes in whole pixels, so that the straight lines are sharp.
struct Frame {
    margin: f64,
    outer: f64,
    gap: f64,
    inner: f64,
}

fn frame(width: usize, height: usize) -> Frame {
    let s = (width as f64).min(height as f64 / 1.5);
    let px = |v: f64| v.round().max(1.0);
    Frame {
        margin: (s * 0.035).round(),
        outer: px(s / 140.0),
        gap: px(s / 75.0),
        inner: px(s / 300.0),
    }
}

impl Frame {
    /// Distance from the edge of the cover to the inside of the border.
    fn depth(&self) -> f64 {
        self.margin + self.outer + self.gap + self.inner
    }
}

/// Where the title and author go. Nothing is drawn inside it. It does not
/// depend on the variation. It is empty for a cover too small for text.
pub fn text_rect(width: usize, height: usize) -> Rect {
    let width = width.min(crate::MAX_SIDE);
    let height = height.min(crate::MAX_SIDE);
    let (w, h) = (width as f64, height as f64);
    let (rw, rh) = match detail(width) {
        Detail::Border => {
            let d = 2.0 * (frame(width, height).depth() + 1.0);
            (w - d, h - d)
        }
        // By the smaller side, like the medallion, for covers not 2:3.
        _ => {
            let s = w.min(h / 1.5);
            (s * 0.60, s * 0.48)
        }
    };
    // Keep the margins equal on both sides.
    let side = |total: usize, inner: f64| {
        let mut n = (inner.max(0.0) as usize).min(total);
        if (total - n) % 2 == 1 {
            n = n.saturating_sub(1);
        }
        ((total - n) / 2, n)
    };
    let (x, width) = side(width, rw);
    let (y, height) = side(height, rh);
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// Collects a shape from one quarter and its three mirror images. `u` grows to
/// the right and `v` upwards from the centre of the cover.
struct Quarter {
    cx: i64,
    cy: i64,
    shape: Shape,
}

impl Quarter {
    fn new(width: usize, height: usize) -> Self {
        Quarter {
            cx: width as i64 * 128,
            cy: height as i64 * 128,
            shape: Shape::default(),
        }
    }

    fn mirrored(&mut self, source: &Shape) {
        source.copy_mirrored(&mut self.shape, self.cx, self.cy);
    }

    fn fill(&mut self, points: &[Pt]) {
        let mut s = Shape::default();
        s.polygon(points);
        self.mirrored(&s);
    }

    fn stroke(&mut self, path: &[Pt], width: f64, closed: bool) {
        let mut s = Shape::default();
        s.stroke(path, width, closed);
        self.mirrored(&s);
    }

    fn dot(&mut self, at: Pt, r: f64) {
        let mut s = Shape::default();
        s.circle(at, r);
        self.mirrored(&s);
    }
}

/// Mirrors the quarter path, which runs from the u axis to the v axis, into a
/// closed outline.
fn closed(quarter: &[Pt], cv: f64) -> Vec<Pt> {
    let mut all = quarter.to_vec();
    all.extend(quarter.iter().rev().map(|p| pt(-p.x, p.y)));
    all.extend(quarter.iter().map(|p| pt(-p.x, 2.0 * cv - p.y)));
    all.extend(quarter.iter().rev().map(|p| pt(p.x, 2.0 * cv - p.y)));
    all.dedup_by(|a, b| (*a - *b).len() < 0.05);
    all
}

/// The right upper quarter of the medallion, from its side to its tip.
fn medallion(a: f64, b: f64, lobed: bool) -> Vec<Pt> {
    let p = |u: f64, v: f64| pt(u * a, v * b);
    let mut path = vec![p(1.0, 0.0)];
    if lobed {
        let inside = pt(0.0, 0.0);
        let away = |from: Pt, to: Pt| from + to - inside;
        cubic(&mut path, p(1.0, 0.18), p(0.97, 0.32), p(0.91, 0.43));
        let (from, to) = (path[path.len() - 1], p(0.64, 0.70));
        lobe(&mut path, to, 0.10, away(from, to));
    } else {
        cubic(&mut path, p(1.0, 0.36), p(0.88, 0.62), p(0.64, 0.70));
    }
    // The ogee that draws the medallion out into its point.
    cubic(&mut path, p(0.36, 0.79), p(0.05, 0.82), p(0.0, 1.0));
    path
}

/// A small pointed drop centred at height `cv`, as a closed outline.
fn pendant(a: f64, b: f64, cv: f64) -> Vec<Pt> {
    let p = |u: f64, v: f64| pt(u * a, cv + v * b);
    let mut path = vec![p(1.0, 0.0)];
    cubic(&mut path, p(1.0, 0.45), p(0.08, 0.55), p(0.0, 1.0));
    closed(&path, cv)
}

/// A pointed leaf from `base` to `tip`, `fat` of its length wide on each side.
fn leaf(base: Pt, tip: Pt, fat: f64) -> Vec<Pt> {
    let d = tip - base;
    let n = d.perp() * fat;
    let mut path = vec![base];
    cubic(&mut path, base + d * 0.25 + n, base + d * 0.6 + n, tip);
    cubic(&mut path, base + d * 0.6 - n, base + d * 0.25 - n, base);
    path
}

/// The inner edge of the right upper corner piece, from the top border to the
/// side border. `(fu, fv)` is the corner of the field.
fn corner_edge(fu: f64, fv: f64, size: f64, lobed: bool) -> Vec<Pt> {
    let p = |u: f64, v: f64| pt(fu - u * size, fv - v * size);
    let mut path = vec![p(1.0, 0.0)];
    let outer = pt(fu, fv);
    if lobed {
        // Three lobes, symmetric about the diagonal.
        for to in [p(0.70, 0.33), p(0.33, 0.70), p(0.0, 1.0)] {
            let from = path[path.len() - 1];
            let towards = from + to - outer;
            lobe(&mut path, to, 0.11, towards);
        }
    } else {
        // An ogee with a point on the diagonal.
        cubic(&mut path, p(0.98, 0.42), p(0.52, 0.22), p(0.46, 0.46));
        cubic(&mut path, p(0.22, 0.52), p(0.42, 0.98), p(0.0, 1.0));
    }
    path
}

/// Draws a cover. `buf` is `width * height` pixels, row by row; if it is
/// smaller than that, nothing is drawn.
pub fn draw_cover(buf: &mut [u8], width: usize, height: usize, variation: Variation) {
    if !crate::fits(buf, width, height) {
        return;
    }
    let buf = &mut buf[..width * height];
    let style = variation.style();
    let level = detail(width);
    buf.fill(style.ground);

    let (half_w, half_h) = (width as f64 / 2.0, height as f64 / 2.0);
    let s = (width as f64).min(height as f64 / 1.5);
    let f = frame(width, height);
    // Widths of the curved lines.
    let bold = (s / 170.0).max(1.0);
    let thin = (s / 340.0).max(0.9);
    let (cx, cy) = (half_w, half_h);
    // From centre coordinates, v upwards, to pixels of the top left quarter.
    let new = || Quarter::new(width, height);
    let paint = |buf: &mut [u8], q: &Quarter, grey: u8| {
        q.shape
            .paint(buf, width, width.div_ceil(2), height.div_ceil(2), grey);
    };

    // The field inside the border.
    let (fu, fv) = (half_w - f.depth(), half_h - f.depth());
    if fu <= 0.0 || fv <= 0.0 {
        return;
    }

    if level > Detail::Border {
        let a = half_w.min(s * 0.5) * 0.815;
        let b = half_h.min(s * 0.75) * 0.63;
        let outline = closed(&medallion(a, b, style.lobed), 0.0);

        if level >= Detail::Simple {
            // Corner pieces.
            let size = s * 0.215;
            let edge = corner_edge(fu, fv, size, style.lobed);
            let mut area = edge.clone();
            area.push(pt(fu, fv));
            let mut q = new();
            q.fill(&area);
            paint(buf, &q, style.corner);
            let mut q = new();
            q.stroke(&edge, bold, false);
            paint(buf, &q, style.line);
            if level == Detail::Full {
                let inset = corner_edge(fu, fv, size - s * 0.030, style.lobed);
                let mut q = new();
                q.stroke(&inset, thin, false);
                // A pointed leaf on the diagonal between two curling stems.
                // Given for one side of the diagonal and mirrored in it.
                let at = |u: f64, v: f64| pt(fu - u * size * 0.86, fv - v * size * 0.86);
                q.fill(&leaf(at(0.12, 0.12), at(0.40, 0.40), 0.23));
                for swap in [false, true] {
                    let p = |u: f64, v: f64| if swap { at(v, u) } else { at(u, v) };
                    let mut stem = vec![p(0.11, 0.11)];
                    cubic(&mut stem, p(0.22, 0.04), p(0.38, 0.05), p(0.47, 0.11));
                    cubic(&mut stem, p(0.55, 0.17), p(0.48, 0.27), p(0.40, 0.21));
                    q.stroke(&stem, bold, false);
                    q.dot(p(0.40, 0.21), bold);
                }
                q.dot(at(0.11, 0.11), bold * 1.2);
                let dark_fill = variation == Variation::Ink;
                paint(buf, &q, if dark_fill { 238 } else { style.fine });
            }
        }

        // The medallion.
        let mut q = new();
        q.fill(&outline);
        paint(buf, &q, style.field);
        let mut q = new();
        q.stroke(&outline, bold, true);
        paint(buf, &q, style.line);
        if level == Detail::Full {
            let inset = closed(&medallion(a - s * 0.028, b - s * 0.040, style.lobed), 0.0);
            let mut q = new();
            q.stroke(&inset, thin, true);
            paint(buf, &q, style.fine);
        }

        if level >= Detail::Simple {
            // Pendants.
            let (pa, pb) = (s * 0.050, s * 0.062);
            let pv = b + s * 0.022 + pb;
            if pv + pb + s * 0.04 < fv {
                let mut q = new();
                q.stroke(&pendant(pa, pb, pv), bold.min(pa / 3.0), true);
                q.dot(pt(0.0, pv + pb + s * 0.022), s * 0.009);
                paint(buf, &q, style.line);
                if level == Detail::Full {
                    let mut q = new();
                    q.fill(&pendant(pa * 0.38, pb * 0.45, pv));
                    paint(buf, &q, style.fine);
                }
            }
        }

        if level == Detail::Full {
            // Inside the medallion, between the text and the point: a small
            // star with a leaf to each side.
            let text = text_rect(width, height);
            let top = text.height as f64 / 2.0;
            let v = top + (b - top) * 0.22;
            let r = s * 0.024;
            let mut q = new();
            q.stroke(&star8(pt(0.0, v), r), thin, true);
            q.dot(pt(0.0, v), r * 0.24);
            let p = |x: f64, y: f64| pt(x * r, v + y * r);
            let mut scroll = vec![p(1.5, 0.0)];
            cubic(&mut scroll, p(2.5, -0.9), p(3.8, -0.8), p(4.6, 0.0));
            cubic(&mut scroll, p(5.3, 0.8), p(4.3, 1.4), p(3.9, 0.6));
            q.stroke(&scroll, thin, false);
            q.dot(p(3.9, 0.6), thin);
            q.fill(&leaf(p(2.6, -0.62), p(3.7, 0.25), 0.22));
            paint(buf, &q, style.line);
        }
    }

    // The border, in whole pixels, drawn last so that it is always complete.
    let mut q = new();
    for (inset, thick) in [(f.margin, f.outer), (f.margin + f.outer + f.gap, f.inner)] {
        let (u, v) = (half_w - inset, half_h - inset);
        let mut s = Shape::default();
        s.rect(cx - u, cy - v, cx + u, cy - v + thick);
        s.rect(cx - u, cy - v, cx - u + thick, cy + v);
        s.rect(cx + u - thick, cy - v, cx + u, cy + v);
        s.rect(cx - u, cy + v - thick, cx + u, cy + v);
        s.append_to(&mut q.shape);
    }
    paint(buf, &q, style.line);

    mirror(buf, width, height);
}

/// Copies the top left quarter to the other three.
fn mirror(buf: &mut [u8], width: usize, height: usize) {
    for row in buf.chunks_exact_mut(width).take(height.div_ceil(2)) {
        for x in 0..width / 2 {
            row[width - 1 - x] = row[x];
        }
    }
    for y in 0..height / 2 {
        buf.copy_within(y * width..(y + 1) * width, (height - 1 - y) * width);
    }
}
