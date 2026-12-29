//! Title covers: a double border, a pointed medallion (toranj) with a pendant
//! above and below, and four matching corners.
//!
//! Everything is laid out in one quarter, measured from the centre, mirrored
//! into the other three, and only the top left quarter of the pixels is
//! rendered and then copied. The cover is therefore exactly symmetric.

use crate::chapter::star8;
use crate::geom::{cubic, lobe, pt, Pt};
use crate::raster::{Shape, UNITS_PER_PX};
use crate::Rect;

/// Height for width of a cover as it is laid out.
const COVER_ASPECT: f64 = 1.5;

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

/// The greys of one variation, in the order of the fields of `CoverStyle`.
const fn look(
    ground: u8,
    field: u8,
    corner: u8,
    line: u8,
    fine: u8,
    text: u8,
    lobed: bool,
) -> CoverStyle {
    CoverStyle {
        ground,
        field,
        corner,
        line,
        fine,
        text,
        lobed,
    }
}

const WHITE_LOOK: CoverStyle = look(255, 255, 238, 0, 68, 0, false);
const GREY_LOOK: CoverStyle = look(221, 255, 255, 17, 68, 0, true);
const DARK_LOOK: CoverStyle = look(51, 51, 68, 238, 187, 255, false);
const BLACK_LOOK: CoverStyle = look(0, 0, 0, 221, 153, 255, true);
const INK_LOOK: CoverStyle = look(255, 255, 17, 0, 68, 0, true);

impl Variation {
    pub const ALL: [Variation; 5] = [
        Variation::White,
        Variation::Grey,
        Variation::Dark,
        Variation::Black,
        Variation::Ink,
    ];

    fn style(self) -> CoverStyle {
        match self {
            Variation::White => WHITE_LOOK,
            Variation::Grey => GREY_LOOK,
            Variation::Dark => DARK_LOOK,
            Variation::Black => BLACK_LOOK,
            Variation::Ink => INK_LOOK,
        }
    }

    /// The grey for the title and author.
    pub fn text_grey(self) -> u8 {
        self.style().text
    }
}

/// The same title always gets the same variation (FNV-1a, spread over the five).
pub fn cover_variation(title: &str) -> Variation {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut h = FNV_OFFSET_BASIS;
    for &b in title.as_bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(FNV_PRIME);
    }
    Variation::ALL[((h ^ (h >> (u64::BITS / 2))) % Variation::ALL.len() as u64) as usize]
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
    const OUTLINE_FROM_PX: usize = 70;
    const SIMPLE_FROM_PX: usize = 120;
    const FULL_FROM_PX: usize = 260;
    match width {
        w if w < OUTLINE_FROM_PX => Detail::Border,
        w if w < SIMPLE_FROM_PX => Detail::Outline,
        w if w < FULL_FROM_PX => Detail::Simple,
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
    // Parts of the smaller side: the margin as a share, the rest as divisors.
    const MARGIN: f64 = 0.035;
    const PER_OUTER_LINE: f64 = 140.0;
    const PER_GAP: f64 = 75.0;
    const PER_INNER_LINE: f64 = 300.0;
    let s = (width as f64).min(height as f64 / COVER_ASPECT);
    let px = |v: f64| v.round().max(1.0);
    Frame {
        margin: (s * MARGIN).round(),
        outer: px(s / PER_OUTER_LINE),
        gap: px(s / PER_GAP),
        inner: px(s / PER_INNER_LINE),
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
            const TEXT_WIDTH: f64 = 0.60;
            const TEXT_HEIGHT: f64 = 0.48;
            let s = w.min(h / COVER_ASPECT);
            (s * TEXT_WIDTH, s * TEXT_HEIGHT)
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
            cx: width as i64 * (UNITS_PER_PX / 2),
            cy: height as i64 * (UNITS_PER_PX / 2),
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
    const SAME_POINT_PX: f64 = 0.05;
    all.dedup_by(|a, b| (*a - *b).len() < SAME_POINT_PX);
    all
}

/// The two controls and the end of one cubic piece, in the units of the caller.
type Curve = [Pt; CURVE_POINTS];
const CURVE_POINTS: usize = 3;

fn curve(path: &mut Vec<Pt>, [c1, c2, end]: Curve, place: impl Fn(f64, f64) -> Pt) {
    let at = |q: Pt| place(q.x, q.y);
    cubic(path, at(c1), at(c2), at(end));
}

/// A path from `start` through the pieces, all put where `place` puts them.
fn curves(start: Pt, pieces: [Curve; 2], place: impl Fn(f64, f64) -> Pt) -> Vec<Pt> {
    let mut path = vec![place(start.x, start.y)];
    for piece in pieces {
        curve(&mut path, piece, &place);
    }
    path
}

// The medallion, in parts of its half width and half height. Its waist is where
// the side ends and the point begins.
const WAIST: Pt = pt(0.64, 0.70);
const PLAIN_SIDE: Curve = [pt(1.0, 0.36), pt(0.88, 0.62), WAIST];
const LOBED_SHOULDER: Curve = [pt(1.0, 0.18), pt(0.97, 0.32), pt(0.91, 0.43)];
/// The ogee that draws the medallion out into its point.
const POINT: Curve = [pt(0.36, 0.79), pt(0.05, 0.82), pt(0.0, 1.0)];

/// The right upper quarter of the medallion, from its side to its tip.
fn medallion(a: f64, b: f64, lobed: bool) -> Vec<Pt> {
    let p = |u: f64, v: f64| pt(u * a, v * b);
    let mut path = vec![p(1.0, 0.0)];
    if lobed {
        let inside = pt(0.0, 0.0);
        let away = |from: Pt, to: Pt| from + to - inside;
        const BULGE: f64 = 0.10;
        curve(&mut path, LOBED_SHOULDER, p);
        let (from, to) = (path[path.len() - 1], p(WAIST.x, WAIST.y));
        lobe(&mut path, to, BULGE, away(from, to));
    } else {
        curve(&mut path, PLAIN_SIDE, p);
    }
    curve(&mut path, POINT, p);
    path
}

/// A small pointed drop centred at height `cv`, as a closed outline.
fn pendant(a: f64, b: f64, cv: f64) -> Vec<Pt> {
    /// The side of the drop, in parts of its half width and half height.
    const SIDE: Curve = [pt(1.0, 0.45), pt(0.08, 0.55), pt(0.0, 1.0)];
    let p = |u: f64, v: f64| pt(u * a, cv + v * b);
    let mut path = vec![p(1.0, 0.0)];
    curve(&mut path, SIDE, p);
    closed(&path, cv)
}

/// A pointed leaf from `base` to `tip`, `fat` of its length wide on each side.
fn leaf(base: Pt, tip: Pt, fat: f64) -> Vec<Pt> {
    // Where the controls stand along the leaf.
    const NEAR_BASE: f64 = 0.25;
    const NEAR_TIP: f64 = 0.6;
    let d = tip - base;
    let n = d.perp() * fat;
    let mut path = vec![base];
    cubic(
        &mut path,
        base + d * NEAR_BASE + n,
        base + d * NEAR_TIP + n,
        tip,
    );
    cubic(
        &mut path,
        base + d * NEAR_TIP - n,
        base + d * NEAR_BASE - n,
        base,
    );
    path
}

/// The inner edge of the right upper corner piece, from the top border to the
/// side border. `(fu, fv)` is the corner of the field.
fn corner_edge(fu: f64, fv: f64, size: f64, lobed: bool) -> Vec<Pt> {
    let p = |u: f64, v: f64| pt(fu - u * size, fv - v * size);
    let mut path = vec![p(1.0, 0.0)];
    let outer = pt(fu, fv);
    // Both in parts of `size`, from the corner of the field.
    const LOBE_ENDS: [Pt; 3] = [pt(0.70, 0.33), pt(0.33, 0.70), pt(0.0, 1.0)];
    const BULGE: f64 = 0.11;
    const OGEE: [Curve; 2] = [
        [pt(0.98, 0.42), pt(0.52, 0.22), pt(0.46, 0.46)],
        [pt(0.22, 0.52), pt(0.42, 0.98), pt(0.0, 1.0)],
    ];
    if lobed {
        // Three lobes, symmetric about the diagonal.
        for to in LOBE_ENDS.map(|q| p(q.x, q.y)) {
            let from = path[path.len() - 1];
            let towards = from + to - outer;
            lobe(&mut path, to, BULGE, towards);
        }
    } else {
        // An ogee with a point on the diagonal.
        for piece in OGEE {
            curve(&mut path, piece, p);
        }
    }
    path
}

// The sizes of a cover, in parts of its smaller side unless said otherwise.
/// Half the smaller side and half the longer side of a 2:3 cover.
const HALF_WIDTH: f64 = 0.5;
const HALF_HEIGHT: f64 = COVER_ASPECT / 2.0;
/// The medallion, in parts of those halves.
const MEDALLION_WIDTH: f64 = 0.815;
const MEDALLION_HEIGHT: f64 = 0.63;
const MEDALLION_INSET_U: f64 = 0.028;
const MEDALLION_INSET_V: f64 = 0.040;
const CORNER_SIZE: f64 = 0.215;
const CORNER_INSET: f64 = 0.030;
const PENDANT_HALF_WIDTH: f64 = 0.050;
const PENDANT_HALF_HEIGHT: f64 = 0.062;
const PENDANT_GAP: f64 = 0.022;
/// Room that must stay between a pendant and the border.
const PENDANT_CLEARANCE: f64 = 0.04;
const PENDANT_DOT: f64 = 0.009;
const STAR_RADIUS: f64 = 0.024;

// The corner spray: a leaf on the diagonal and a curling stem, in parts of the
// corner's size times SPRAY_SCALE.
const SPRAY_SCALE: f64 = 0.86;
const SPRAY_LEAF: [Pt; 2] = [pt(0.12, 0.12), pt(0.40, 0.40)];
const SPRAY_LEAF_FAT: f64 = 0.23;
const STEM_START: Pt = pt(0.11, 0.11);
const STEM_END: Pt = pt(0.40, 0.21);
const STEM: [Curve; 2] = [
    [pt(0.22, 0.04), pt(0.38, 0.05), pt(0.47, 0.11)],
    [pt(0.55, 0.17), pt(0.48, 0.27), STEM_END],
];

// The scroll beside the small star, in star radii from its centre.
const SCROLL_START: Pt = pt(1.5, 0.0);
const SCROLL_END: Pt = pt(3.9, 0.6);
const SCROLL: [Curve; 2] = [
    [pt(2.5, -0.9), pt(3.8, -0.8), pt(4.6, 0.0)],
    [pt(5.3, 0.8), pt(4.3, 1.4), SCROLL_END],
];
const SCROLL_LEAF: [Pt; 2] = [pt(2.6, -0.62), pt(3.7, 0.25)];
const SCROLL_LEAF_FAT: f64 = 0.22;

const PER_BOLD_LINE: f64 = 170.0;
const PER_THIN_LINE: f64 = 340.0;
const MIN_THIN_PX: f64 = 0.9;
/// The dot where the stems start, for the bold line's width.
const START_DOT: f64 = 1.2;
/// The spray on the black corners of the Ink variation.
const INK_SPRAY: u8 = 238;
/// The line of a pendant is never wider than this part of it.
const WIDTH_PER_LINE: f64 = 3.0;
/// The white drop inside, in parts of the outer one.
const INNER_WIDTH: f64 = 0.38;
const INNER_HEIGHT: f64 = 0.45;
/// How far the star stands from the text towards the point.
const STAR_PLACE: f64 = 0.22;
/// The dot in the star, in star radii.
const CENTRE_DOT: f64 = 0.24;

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
    let s = (width as f64).min(height as f64 / COVER_ASPECT);
    let f = frame(width, height);
    // Widths of the curved lines.
    let bold = (s / PER_BOLD_LINE).max(1.0);
    let thin = (s / PER_THIN_LINE).max(MIN_THIN_PX);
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
        let a = half_w.min(s * HALF_WIDTH) * MEDALLION_WIDTH;
        let b = half_h.min(s * HALF_HEIGHT) * MEDALLION_HEIGHT;
        let outline = closed(&medallion(a, b, style.lobed), 0.0);

        if level >= Detail::Simple {
            // Corner pieces.
            let size = s * CORNER_SIZE;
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
                let inset = corner_edge(fu, fv, size - s * CORNER_INSET, style.lobed);
                let mut q = new();
                q.stroke(&inset, thin, false);
                // A pointed leaf on the diagonal between two curling stems.
                // Given for one side of the diagonal and mirrored in it.
                let at =
                    |u: f64, v: f64| pt(fu - u * size * SPRAY_SCALE, fv - v * size * SPRAY_SCALE);
                let [base, tip] = SPRAY_LEAF.map(|q| at(q.x, q.y));
                q.fill(&leaf(base, tip, SPRAY_LEAF_FAT));
                for swap in [false, true] {
                    let p = |u: f64, v: f64| if swap { at(v, u) } else { at(u, v) };
                    let stem = curves(STEM_START, STEM, p);
                    q.stroke(&stem, bold, false);
                    q.dot(p(STEM_END.x, STEM_END.y), bold);
                }
                q.dot(at(STEM_START.x, STEM_START.y), bold * START_DOT);
                let dark_fill = variation == Variation::Ink;
                paint(buf, &q, if dark_fill { INK_SPRAY } else { style.fine });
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
            let (du, dv) = (s * MEDALLION_INSET_U, s * MEDALLION_INSET_V);
            let inset = closed(&medallion(a - du, b - dv, style.lobed), 0.0);
            let mut q = new();
            q.stroke(&inset, thin, true);
            paint(buf, &q, style.fine);
        }

        if level >= Detail::Simple {
            // Pendants.
            let (pa, pb) = (s * PENDANT_HALF_WIDTH, s * PENDANT_HALF_HEIGHT);
            let pv = b + s * PENDANT_GAP + pb;
            if pv + pb + s * PENDANT_CLEARANCE < fv {
                let mut q = new();
                q.stroke(&pendant(pa, pb, pv), bold.min(pa / WIDTH_PER_LINE), true);
                q.dot(pt(0.0, pv + pb + s * PENDANT_GAP), s * PENDANT_DOT);
                paint(buf, &q, style.line);
                if level == Detail::Full {
                    let mut q = new();
                    q.fill(&pendant(pa * INNER_WIDTH, pb * INNER_HEIGHT, pv));
                    paint(buf, &q, style.fine);
                }
            }
        }

        if level == Detail::Full {
            // Inside the medallion, between the text and the point: a small
            // star with a leaf to each side.
            let text = text_rect(width, height);
            let top = text.height as f64 / 2.0;
            let v = top + (b - top) * STAR_PLACE;
            let r = s * STAR_RADIUS;
            let mut q = new();
            q.stroke(&star8(pt(0.0, v), r), thin, true);
            q.dot(pt(0.0, v), r * CENTRE_DOT);
            let p = |x: f64, y: f64| pt(x * r, v + y * r);
            let scroll = curves(SCROLL_START, SCROLL, p);
            q.stroke(&scroll, thin, false);
            q.dot(p(SCROLL_END.x, SCROLL_END.y), thin);
            let [base, tip] = SCROLL_LEAF.map(|at| p(at.x, at.y));
            q.fill(&leaf(base, tip, SCROLL_LEAF_FAT));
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
