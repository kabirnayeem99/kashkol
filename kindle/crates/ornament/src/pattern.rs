//! Sleep screen patterns: stars built with Hankin's "polygons in contact"
//! method on a periodic tiling, as interlaced bands. One rectangular tile is
//! rendered and repeated, so there are no seams by construction.

use std::collections::{HashMap, VecDeque};

use crate::chapter::{SQUARE_CORNERS, STAR8_CORNERS, STAR8_STEP_DEG};
use crate::geom::{meet, polar, pt, sin_cos, Pt, FULL_TURN_DEG, HALF_TURN_DEG};
use crate::raster::Shape;

// The sides of the polygons of the tilings.
const TRIANGLE: usize = 3;
const OCTAGON: usize = 8;
const DECAGON: usize = 10;
const DODECAGON: usize = 12;
const HEXADECAGON: usize = 16;
/// Half of the side of a polygon, which is the unit of a tiling.
const HALF_SIDE: f64 = 0.5;
/// Keys for points: cells to a pixel (or to a polygon side).
const KEY_CELLS: f64 = 16.0;
/// The share of the way to the point halfway between two points.
const MIDWAY: f64 = 0.5;

/// The four sleep screen patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Eight-pointed stars in octagons and squares.
    Eight,
    /// Ten-pointed stars in decagons and bow ties.
    Ten,
    /// Twelve-pointed stars in dodecagons and triangles.
    Twelve,
    /// Sixteen-pointed stars.
    Sixteen,
}

struct Style {
    /// Width of the repeat in inches.
    size: f64,
    /// Contact angle between a line and the tile edge, degrees.
    theta: f64,
    /// Which neighbouring line each line runs on to, in a regular polygon.
    reach: usize,
    /// Grey of the ground and of the star centres.
    ground: u8,
    star: u8,
    /// Radius of an extra eight-pointed star in the space between four
    /// polygons, as a part of the repeat width; 0 for none.
    khatam: f64,
}

/// A polygon of the underlying tiling; it is never drawn itself.
struct Cell {
    corners: Vec<Pt>,
    regular: bool,
}

struct Tiling {
    /// Size of the repeat rectangle, in units of one polygon side.
    width: f64,
    height: f64,
    cells: Vec<Cell>,
}

/// The parts of `Style`, in the order of its fields.
const fn style(size: f64, theta: f64, reach: usize, ground: u8, star: u8, khatam: f64) -> Style {
    Style {
        size,
        theta,
        reach,
        ground,
        star,
        khatam,
    }
}

const EIGHT_STYLE: Style = style(1.25, 54.0, 2, 255, 221, 0.0);
const TEN_STYLE: Style = style(1.95, 54.0, 1, 255, 221, 0.0);
const TWELVE_STYLE: Style = style(1.2, 67.5, 1, 238, 255, 0.0);
const SIXTEEN_STYLE: Style = style(1.7, 56.25, 2, 255, 221, 0.2);

impl Pattern {
    pub const ALL: [Pattern; 4] = [
        Pattern::Eight,
        Pattern::Ten,
        Pattern::Twelve,
        Pattern::Sixteen,
    ];

    fn style(self) -> Style {
        match self {
            Pattern::Eight => EIGHT_STYLE,
            Pattern::Ten => TEN_STYLE,
            Pattern::Twelve => TWELVE_STYLE,
            Pattern::Sixteen => SIXTEEN_STYLE,
        }
    }

    fn tiling(self) -> Tiling {
        match self {
            Pattern::Eight => square_lattice(OCTAGON),
            Pattern::Ten => decagons(),
            Pattern::Twelve => dodecagons(),
            Pattern::Sixteen => square_lattice(HEXADECAGON),
        }
    }
}

/// A regular polygon with side 1, its first edge facing `facing` degrees.
fn regular(centre: Pt, n: usize, facing: f64) -> Cell {
    let step = FULL_TURN_DEG / n as f64;
    let (s, _) = sin_cos(step / 2.0);
    let radius = HALF_SIDE / s;
    Cell {
        corners: (0..n)
            .map(|i| polar(centre, radius, facing - step / 2.0 + step * i as f64))
            .collect(),
        regular: true,
    }
}

fn apothem(n: usize) -> f64 {
    let (s, c) = sin_cos(HALF_TURN_DEG / n as f64);
    HALF_SIDE * c / s
}

/// Polygons with `n` sides (a multiple of 8) on a square lattice, and the
/// shape left between four of them.
fn square_lattice(n: usize) -> Tiling {
    /// Corners this close together, in polygon sides, are one.
    const SAME_CORNER: f64 = 1e-6;
    const QUARTERS: usize = 4;
    let a = apothem(n);
    let first = regular(pt(0.0, 0.0), n, 0.0);
    // The corners from the right hand edge round to the top edge.
    let chain: Vec<Pt> = first.corners[1..=n / QUARTERS].to_vec();
    let p = 2.0 * a;
    let mut gap = chain.clone();
    gap.extend(chain.iter().rev().map(|c| pt(c.x, p - c.y)));
    gap.extend(chain.iter().map(|c| pt(p - c.x, p - c.y)));
    gap.extend(chain.iter().rev().map(|c| pt(p - c.x, c.y)));
    gap.dedup_by(|x, y| (*x - *y).len() < SAME_CORNER);
    if gap.len() > 1 && (gap[0] - gap[gap.len() - 1]).len() < SAME_CORNER {
        gap.pop();
    }
    Tiling {
        width: p,
        height: p,
        cells: vec![
            first,
            Cell {
                regular: gap.len() == usize::from(SQUARE_CORNERS),
                corners: gap,
            },
        ],
    }
}

/// Decagons sharing edges in a rhombic lattice, with bow ties between them.
fn decagons() -> Tiling {
    /// The angle of the rhombic lattice to the horizontal.
    const LATTICE_DEG: f64 = 36.0;
    /// Half the angle that one side of a decagon takes.
    const HALF_STEP_DEG: f64 = 18.0;
    /// The corners of a bow tie, as angles from the decagon it lies against.
    const BOW_DEG: [f64; 6] = [18.0, 270.0, 162.0, 198.0, 90.0, 342.0];
    let d = 2.0 * apothem(DECAGON);
    let (s, c) = sin_cos(LATTICE_DEG);
    let (w, h) = (2.0 * d * c, 2.0 * d * s);
    let a = regular(pt(0.0, 0.0), DECAGON, 0.0);
    let b = regular(pt(w / 2.0, h / 2.0), DECAGON, 0.0);
    // Between (0,0), (w,0) and the two decagons above and below their midpoint
    // lies one bow tie; the second is half a repeat up.
    let bow = |o: Pt| {
        let r = d / 2.0 / sin_cos(HALF_STEP_DEG).1;
        let q = |centre: Pt, deg: f64| polar(centre, r, deg) + o;
        let (left, right) = (pt(0.0, 0.0), pt(w, 0.0));
        let (up, down) = (pt(w / 2.0, h / 2.0), pt(w / 2.0, -h / 2.0));
        Cell {
            corners: vec![
                q(left, BOW_DEG[0]),
                q(up, BOW_DEG[1]),
                q(right, BOW_DEG[2]),
                q(right, BOW_DEG[3]),
                q(down, BOW_DEG[4]),
                q(left, BOW_DEG[5]),
            ],
            regular: false,
        }
    };
    Tiling {
        width: w,
        height: h,
        cells: vec![a, b, bow(pt(0.0, 0.0)), bow(pt(w / 2.0, h / 2.0))],
    }
}

/// Dodecagons on a triangular lattice, with triangles between them.
fn dodecagons() -> Tiling {
    /// The repeat is the square root of this times as high as wide.
    const HEIGHT_SQUARED: f64 = 3.0;
    /// Where the two triangles lie from a dodecagon, and how they face.
    const TRIANGLES: [(f64, f64); 2] = [(30.0, 90.0), (-30.0, 270.0)];
    let d = 2.0 * apothem(DODECAGON);
    let (w, h) = (d, d * HEIGHT_SQUARED.sqrt());
    let mut cells = vec![
        regular(pt(0.0, 0.0), DODECAGON, 0.0),
        regular(pt(w / 2.0, h / 2.0), DODECAGON, 0.0),
    ];
    // Each dodecagon owns the two triangles to its right.
    for o in [pt(0.0, 0.0), pt(w / 2.0, h / 2.0)] {
        for (deg, facing) in TRIANGLES {
            let centre = polar(o, d / HEIGHT_SQUARED.sqrt(), deg);
            cells.push(regular(centre, TRIANGLE, facing));
        }
    }
    Tiling {
        width: w,
        height: h,
        cells,
    }
}

type Segment = (Pt, Pt);

/// The lines inside one cell, as straight segments, and the outline of its
/// central star.
fn motif(cell: &Cell, theta: f64, reach: usize) -> (Vec<Segment>, Vec<Pt>) {
    /// Lengths along a ray, and distances across it, below this are nothing.
    const RAY_EPSILON: f64 = 1e-6;
    /// Costs are compared in whole steps of one over this.
    const COST_STEPS: f64 = 1e6;
    let n = cell.corners.len();
    let area: f64 = (0..n)
        .map(|i| cell.corners[i].cross(cell.corners[(i + 1) % n]))
        .sum();
    let turn = if area > 0.0 { 1.0 } else { -1.0 };
    let (s, c) = sin_cos(theta);
    // Two rays from each edge midpoint: towards the end of the edge (even
    // index) and towards its start (odd index).
    let mut rays: Vec<(Pt, Pt)> = Vec::with_capacity(2 * n);
    for i in 0..n {
        let (a, b) = (cell.corners[i], cell.corners[(i + 1) % n]);
        let mid = (a + b) * MIDWAY;
        let along = (b - a).unit();
        let inward = along.perp() * turn;
        rays.push((mid, along * c + inward * s));
        rays.push((mid, along * -c + inward * s));
    }
    let mut segments = Vec::new();
    let mut star = Vec::new();
    if cell.regular && n >= OCTAGON {
        for i in 0..n {
            let j = (i + reach) % n;
            let (p, d) = rays[2 * i];
            let (q, e) = rays[2 * j + 1];
            if let Some((t, _)) = meet(p, d, q, e).filter(|m| m.0 > 0.0 && m.1 > 0.0) {
                let x = p + d * t;
                segments.push((p, x));
                segments.push((q, x));
            }
        }
        // The face around the centre: corners alternate between the meeting
        // points of the lines and the crossings just outside them.
        for i in 0..n {
            for k in [reach, reach.saturating_sub(1).max(1)] {
                let (p, d) = rays[2 * i];
                let (q, e) = rays[2 * ((i + k) % n) + 1];
                if let Some((t, _)) = meet(p, d, q, e) {
                    if reach > 1 {
                        star.push((k, i, p + d * t));
                    } else if k == 1 {
                        star.push((0, i, p));
                        star.push((1, i, p + d * t));
                        break;
                    }
                }
            }
        }
    } else {
        // Pair the rays that reach each other soonest.
        let mut pairs: Vec<(i64, usize, usize, Pt)> = Vec::new();
        for x in 0..2 * n {
            for y in x + 1..2 * n {
                if x / 2 == y / 2 {
                    continue;
                }
                let (p, d) = rays[x];
                let (q, e) = rays[y];
                let found = match meet(p, d, q, e) {
                    Some((t, u)) if t > RAY_EPSILON && u > RAY_EPSILON => Some((t + u, p + d * t)),
                    Some(_) => None,
                    // Head on along one straight line.
                    None => {
                        let gap = q - p;
                        (gap.cross(d).abs() < RAY_EPSILON && gap.dot(d) > 0.0 && d.dot(e) < 0.0)
                            .then(|| (gap.len(), (p + q) * MIDWAY))
                    }
                };
                if let Some((cost, at)) = found {
                    pairs.push(((cost * COST_STEPS).round() as i64, x, y, at));
                }
            }
        }
        pairs.sort_by_key(|p| (p.0, p.1, p.2));
        let mut used = vec![false; 2 * n];
        for (_, x, y, at) in pairs {
            if !used[x] && !used[y] {
                used[x] = true;
                used[y] = true;
                segments.push((rays[x].0, at));
                segments.push((rays[y].0, at));
            }
        }
    }
    let outline = if star.is_empty() {
        Vec::new()
    } else if reach > 1 {
        // Order: the meeting point of i with i+reach-1 is a tip of the central
        // face, that of i with i+reach is the valley after it.
        let mut out = Vec::with_capacity(2 * n);
        for i in 0..n {
            let near = star.iter().find(|s| s.0 == reach - 1 && s.1 == i);
            let far = star.iter().find(|s| s.0 == reach && s.1 == i);
            if let (Some(a), Some(b)) = (near, far) {
                out.push(a.2);
                out.push(b.2);
            }
        }
        out
    } else {
        star.iter().map(|s| s.2).collect()
    };
    (segments, outline)
}

type Key = (i64, i64);

fn key(p: Pt) -> Key {
    (
        (p.x * KEY_CELLS).round() as i64,
        (p.y * KEY_CELLS).round() as i64,
    )
}

/// Joins segments that share end points into long bands. At a point where four
/// meet, each goes straight on.
fn bands(segments: &[Segment]) -> Vec<Vec<Pt>> {
    let mut ends: HashMap<Key, Vec<(usize, usize)>> = HashMap::new();
    for (i, s) in segments.iter().enumerate() {
        ends.entry(key(s.0)).or_default().push((i, 0));
        ends.entry(key(s.1)).or_default().push((i, 1));
    }
    let end = |i: usize, e: usize| {
        if e == 0 {
            segments[i].0
        } else {
            segments[i].1
        }
    };
    let mut used = vec![false; segments.len()];
    let mut out = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut path: VecDeque<Pt> = [segments[start].0, segments[start].1].into();
        for forward in [true, false] {
            let (mut seg, mut at) = (start, usize::from(forward));
            loop {
                let here = end(seg, at);
                let back = (end(seg, 1 - at) - here).unit();
                let best = ends[&key(here)]
                    .iter()
                    .filter(|&&(i, _)| !used[i])
                    .map(|&(i, e)| (back.dot((end(i, 1 - e) - here).unit()), i, e))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((_, i, e)) = best else { break };
                used[i] = true;
                (seg, at) = (i, 1 - e);
                if forward {
                    path.push_back(end(seg, at));
                } else {
                    path.push_front(end(seg, at));
                }
            }
        }
        // Drop the points in the middle of straight runs.
        let path: Vec<Pt> = path.into();
        let mut straight = vec![path[0]];
        for i in 1..path.len() - 1 {
            let (a, b) = (path[i] - path[i - 1], path[i + 1] - path[i]);
            /// A turn with a smaller sine than this is no turn.
            const STRAIGHT_SINE: f64 = 1e-3;
            if a.unit().cross(b.unit()).abs() > STRAIGHT_SINE || a.dot(b) < 0.0 {
                straight.push(path[i]);
            }
        }
        straight.push(path[path.len() - 1]);
        out.push(straight);
    }
    out
}

struct Crossing {
    at: Pt,
    /// Unit directions of the two bands and the room each has around the point.
    dir: [Pt; 2],
    room: [f64; 2],
    band: [usize; 2],
    along: [f64; 2],
}

fn crossings(bands: &[Vec<Pt>]) -> Vec<Crossing> {
    let mut segs = Vec::new();
    for (b, path) in bands.iter().enumerate() {
        let mut run = 0.0;
        for w in path.windows(2) {
            segs.push((b, run, w[0], w[1]));
            run += (w[1] - w[0]).len();
        }
    }
    // Sorted by left end, so only neighbours need to be compared.
    segs.sort_by(|a, b| a.2.x.min(a.3.x).total_cmp(&b.2.x.min(b.3.x)));
    let mut found = Vec::new();
    for (i, &(b1, run1, p1, q1)) in segs.iter().enumerate() {
        let right = p1.x.max(q1.x);
        for &(b2, run2, p2, q2) in &segs[i + 1..] {
            if p2.x.min(q2.x) > right {
                break;
            }
            let (d, e) = (q1 - p1, q2 - p2);
            let Some((t, u)) = meet(p1, d, p2, e) else {
                continue;
            };
            /// Meetings this near to an end are not crossings.
            const END_MARGIN: f64 = 1e-4;
            let inner = |v: f64| v > END_MARGIN && v < 1.0 - END_MARGIN;
            if inner(t) && inner(u) {
                let (l1, l2) = (d.len(), e.len());
                found.push(Crossing {
                    at: p1 + d * t,
                    dir: [d.unit(), e.unit()],
                    room: [l1 * t.min(1.0 - t), l2 * u.min(1.0 - u)],
                    band: [b1, b2],
                    along: [run1 + l1 * t, run2 + l2 * u],
                });
            }
        }
    }
    found
}

/// Which of the two bands (0 or 1) lies on top at each crossing, so that every
/// band goes alternately over and under. Crossings that are copies of each
/// other in another tile get the same answer.
fn weave(found: &[Crossing], bands: usize, width: f64, height: f64) -> Vec<usize> {
    let wrap = |p: Pt| {
        let q = key(p);
        let (w, h) = (
            (width * KEY_CELLS).round() as i64,
            (height * KEY_CELLS).round() as i64,
        );
        (q.0.rem_euclid(w), q.1.rem_euclid(h))
    };
    let mut on_band: Vec<Vec<(usize, usize)>> = vec![Vec::new(); bands];
    for (i, c) in found.iter().enumerate() {
        on_band[c.band[0]].push((i, 0));
        on_band[c.band[1]].push((i, 1));
    }
    for list in &mut on_band {
        list.sort_by(|a, b| found[a.0].along[a.1].total_cmp(&found[b.0].along[b.1]));
    }
    // Direction of the band on top, per place in the repeat.
    let mut top: HashMap<Key, Pt> = HashMap::new();
    let mut done = vec![false; bands];
    let mut queue = VecDeque::new();
    /// Directions with a smaller sine between them are the same.
    const SAME_SINE: f64 = 0.2;
    let same = |a: Pt, b: Pt| a.cross(b).abs() < SAME_SINE;
    for first in 0..bands {
        queue.push_back((first, false));
        while let Some((band, waiting)) = queue.pop_front() {
            if done[band] {
                continue;
            }
            let list = &on_band[band];
            let known = list.iter().enumerate().find_map(|(n, &(i, side))| {
                let c = &found[i];
                top.get(&wrap(c.at))
                    .map(|&d| same(d, c.dir[side]) ^ (n % 2 == 1))
            });
            if known.is_none() && waiting {
                continue;
            }
            let phase = known.unwrap_or(true);
            done[band] = true;
            for (n, &(i, side)) in list.iter().enumerate() {
                let c = &found[i];
                let over = phase ^ (n % 2 == 1);
                let dir = if over { c.dir[side] } else { c.dir[1 - side] };
                top.entry(wrap(c.at)).or_insert(dir);
                queue.push_back((c.band[1 - side], true));
            }
        }
    }
    found
        .iter()
        .map(|c| match top.get(&wrap(c.at)) {
            Some(&d) if same(d, c.dir[0]) => 0,
            _ => 1,
        })
        .collect()
}

/// The repeat is rendered at most at this resolution.
/// The repeats drawn around the one that is kept.
const AROUND: std::ops::RangeInclusive<i32> = -2..=1;

/// The repeat is rendered at most at this resolution.
const DPI: std::ops::RangeInclusive<u32> = 40..=800;

struct Tile {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

const MIN_TILE_PX: usize = 16;
const MAX_TILE_PX: usize = 2400;
// The line widths are given in pixels at this resolution.
const REFERENCE_PPI: f64 = 300.0;
const EDGE_PX: f64 = 3.2;
const INSIDE_PX: f64 = 8.0;
// The khatam: its points, how far each line of it reaches, and how far
// its inner corners lie out (cos 67.5 / cos 45 of the radius).
const STAR_TIPS: usize = 8;
const KHATAM_STEP_DEG: f64 = FULL_TURN_DEG / STAR_TIPS as f64;
const STAR_SKIP: usize = 3;
const KHATAM_INNER: f64 = 0.541_196_100_146;
/// Crossings up to this many band widths outside the tile are drawn.
const NEAR_BANDS: f64 = 4.0;
/// Keeps the bridge over a very flat crossing short.
const MIN_CROSSING_SINE: f64 = 0.25;
const EDGE_GREY: u8 = 51;
const BAND_GREY: u8 = 255;

/// Renders one repeat. `shift` moves the geometry by whole pixels, which the
/// tests use to look across the edges of the repeat.
fn render(pattern: Pattern, dpi: u32, shift: (usize, usize)) -> Tile {
    let style = pattern.style();
    let tiling = pattern.tiling();
    let dpi = f64::from(dpi.clamp(*DPI.start(), *DPI.end()));
    // Even sizes, so that the repeat has a centre pixel corner.
    let even = |v: f64| ((v / 2.0).round() as usize * 2).clamp(MIN_TILE_PX, MAX_TILE_PX);
    let width = even(style.size * dpi);
    let height = even(width as f64 * tiling.height / tiling.width);
    let (sx, sy) = (width as f64 / tiling.width, height as f64 / tiling.height);
    let place = |p: Pt, i: i32, j: i32| {
        pt(
            (p.x + f64::from(i) * tiling.width) * sx + shift.0 as f64,
            (p.y + f64::from(j) * tiling.height) * sy + shift.1 as f64,
        )
    };

    // The dark edges are at least 3 px at 300 ppi.
    let edge = (dpi * EDGE_PX / REFERENCE_PPI).max(1.0);
    let inside = (dpi * INSIDE_PX / REFERENCE_PPI).max(1.0);
    let band = inside + 2.0 * edge;

    let mut segments = Vec::new();
    let mut stars = Shape::default();
    // With a khatam, the lines of the space between four polygons are left out.
    let drawn = if style.khatam > 0.0 {
        &tiling.cells[..1]
    } else {
        &tiling.cells[..]
    };
    let motifs: Vec<_> = drawn
        .iter()
        .map(|c| motif(c, style.theta, style.reach))
        .collect();
    // Enough repeats around the tile that the weave near it is complete.
    for j in AROUND {
        for i in AROUND {
            for (lines, star) in &motifs {
                segments.extend(lines.iter().map(|s| (place(s.0, i, j), place(s.1, i, j))));
                let star: Vec<Pt> = star.iter().map(|&p| place(p, i, j)).collect();
                stars.polygon(&star);
            }
        }
    }
    if style.khatam > 0.0 {
        // An eight-pointed star where four repeats meet.
        let radius = style.khatam * width as f64;
        for j in AROUND {
            for i in AROUND {
                let centre = place(pt(tiling.width / 2.0, tiling.height / 2.0), i, j);
                let tip: Vec<Pt> = (0..STAR_TIPS)
                    .map(|n| polar(centre, radius, n as f64 * KHATAM_STEP_DEG))
                    .collect();
                segments.extend((0..STAR_TIPS).map(|n| (tip[n], tip[(n + STAR_SKIP) % STAR_TIPS])));
                let face: Vec<Pt> = (0..STAR8_CORNERS)
                    .map(|n| {
                        let r = if n % 2 == 0 { 1.0 } else { KHATAM_INNER };
                        polar(centre, radius * r, f64::from(n) * STAR8_STEP_DEG)
                    })
                    .collect();
                stars.polygon(&face);
            }
        }
    }
    let paths = bands(&segments);
    let found = crossings(&paths);
    let over = weave(&found, paths.len(), width as f64, height as f64);

    let mut dark = Shape::default();
    let mut light = Shape::default();
    let near = |p: Pt| {
        let m = band * NEAR_BANDS;
        p.x > -m && p.y > -m && p.x < width as f64 + m && p.y < height as f64 + m
    };
    for path in &paths {
        let closed = path.len() > 2 && key(path[0]) == key(path[path.len() - 1]);
        dark.stroke(path, band, closed);
        light.stroke(path, inside, closed);
    }
    let mut bridge_dark = Shape::default();
    let mut bridge_light = Shape::default();
    for (c, &top) in found.iter().zip(&over) {
        if !near(c.at) {
            continue;
        }
        let d = c.dir[top];
        let sin = d.cross(c.dir[1 - top]).abs().max(MIN_CROSSING_SINE);
        let cos = d.dot(c.dir[1 - top]).abs();
        let half = (band / 2.0 * (1.0 + cos) / sin + 1.0).min(c.room[top]);
        let (a, b) = (c.at - d * half, c.at + d * half);
        let side = d.perp() * ((inside + edge) / 2.0);
        bridge_light.stroke(&[a - d, b + d], inside, false);
        bridge_dark.stroke(&[a + side, b + side], edge, false);
        bridge_dark.stroke(&[a - side, b - side], edge, false);
    }

    let mut pixels = vec![style.ground; width * height];
    for (shape, grey) in [
        (&stars, style.star),
        (&dark, EDGE_GREY),
        (&light, BAND_GREY),
        (&bridge_light, BAND_GREY),
        (&bridge_dark, EDGE_GREY),
    ] {
        shape.paint(&mut pixels, width, width, height, grey);
    }
    Tile {
        width,
        height,
        pixels,
    }
}

/// Fills `buf`, a `width` x `height` screen with `dpi` pixels per inch, with a
/// pattern. A star stands at the centre of the screen. If `buf` is smaller than
/// `width * height`, nothing is drawn.
pub fn draw_pattern(buf: &mut [u8], width: usize, height: usize, dpi: u32, pattern: Pattern) {
    if !crate::fits(buf, width, height) {
        return;
    }
    let tile = render(pattern, dpi, (0, 0));
    let (tw, th) = (tile.width, tile.height);
    // The column and row of the tile that fall on the left and top of the screen.
    let x0 = (tw - (width / 2) % tw) % tw;
    let y0 = (th - (height / 2) % th) % th;
    for (y, row) in buf.chunks_exact_mut(width).take(height).enumerate() {
        let start = (y0 + y) % th * tw;
        let source = &tile.pixels[start..start + tw];
        let mut x = 0;
        let mut from = x0;
        while x < width {
            let n = (tw - from).min(width - x);
            row[x..x + n].copy_from_slice(&source[from..from + n]);
            x += n;
            from = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pixels that differ clearly, as a share of all.
    fn differing(a: &[u8], b: &[u8]) -> f64 {
        let n = a
            .iter()
            .zip(b)
            .filter(|(a, b)| a.abs_diff(**b) > 40)
            .count();
        n as f64 / a.len() as f64
    }

    #[test]
    fn the_repeat_has_no_seams() {
        for pattern in Pattern::ALL {
            let tile = render(pattern, 150, (0, 0));
            let (w, h) = (tile.width, tile.height);
            // Moved by part of a repeat, the old edges lie inside the picture.
            for (dx, dy) in [(w / 2, h / 2), (w / 3, 0), (0, h / 3)] {
                let moved = render(pattern, 150, (dx, dy));
                let rolled: Vec<u8> = (0..w * h)
                    .map(|i| {
                        let (x, y) = (i % w, i / w);
                        tile.pixels[(y + h - dy) % h * w + (x + w - dx) % w]
                    })
                    .collect();
                let share = differing(&moved.pixels, &rolled);
                assert!(share < 0.002, "{pattern:?} {dx} {dy}: {share}");
            }
        }
    }

    #[test]
    fn a_half_turn_leaves_the_pattern_as_it_is() {
        for pattern in Pattern::ALL {
            let tile = render(pattern, 150, (0, 0));
            let turned: Vec<u8> = tile.pixels.iter().rev().copied().collect();
            let share = differing(&tile.pixels, &turned);
            assert!(share < 0.01, "{pattern:?}: {share}");
        }
    }
}
