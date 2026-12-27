//! Turns the SVG files in `icons/` into outlines, so that the app has no SVG
//! parser, and the drawing in `assets/` into grey bytes.
//!
//! Understood: `svg`, `g`, `path`, `rect`, `circle`; `fill`, `stroke`,
//! `stroke-width`, `style`, and `translate`, `scale` and `rotate` transforms.
//! Strokes are always drawn with round ends and joins.

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

/// Stored coordinates are this many steps to one unit of the view box.
const UNIT: f64 = 32.0;

#[derive(Clone, Copy)]
struct Style {
    fill: Option<u8>,
    stroke: Option<u8>,
    width: f64,
    /// What `currentColor` means here.
    color: u8,
    /// The affine transform `[a c e; b d f]`, as SVG writes it.
    matrix: [f64; 6],
}

impl Style {
    fn then(&mut self, n: [f64; 6]) {
        let m = self.matrix;
        self.matrix = [
            m[0] * n[0] + m[2] * n[1],
            m[1] * n[0] + m[3] * n[1],
            m[0] * n[2] + m[2] * n[3],
            m[1] * n[2] + m[3] * n[3],
            m[0] * n[4] + m[2] * n[5] + m[4],
            m[1] * n[4] + m[3] * n[5] + m[5],
        ];
    }

    fn place(&self, p: (f64, f64)) -> (f64, f64) {
        let m = self.matrix;
        (
            m[0] * p.0 + m[2] * p.1 + m[4],
            m[1] * p.0 + m[3] * p.1 + m[5],
        )
    }

    /// How much the transform enlarges lengths, for stroke widths.
    fn scale(&self) -> f64 {
        let m = self.matrix;
        (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
    }
}

struct Layer {
    grey: u8,
    /// Stroke width, or 0 for a filled shape.
    width: f64,
    contours: Vec<Vec<(f64, f64)>>,
}

fn grey(value: &str, current: u8) -> Option<u8> {
    match value.trim() {
        "none" => None,
        "currentColor" => Some(current),
        "#000" | "black" => Some(0),
        "#fff" | "white" => Some(255),
        "#ccc" | "var(--t2,#ccc)" => Some(0xcc),
        "#777" => Some(0x77),
        other => panic!("unknown colour {other}"),
    }
}

fn attributes(text: &str) -> BTreeMap<&str, &str> {
    let mut found = BTreeMap::new();
    let mut rest = text;
    while let Some(at) = rest.find("=\"") {
        let name = rest[..at]
            .split_whitespace()
            .next_back()
            .unwrap_or_default();
        let value = &rest[at + 2..];
        let end = value.find('"').expect("an unclosed attribute");
        found.insert(name, &value[..end]);
        rest = &value[end + 1..];
    }
    found
}

fn styled(parent: Style, at: &BTreeMap<&str, &str>) -> Style {
    let mut style = parent;
    let mut set = |name: &str, value: &str| match name {
        "color" => style.color = grey(value, style.color).unwrap_or(style.color),
        "fill" => style.fill = grey(value, style.color),
        "stroke" => style.stroke = grey(value, style.color),
        "stroke-width" => style.width = value.parse().expect("a stroke width"),
        _ => {}
    };
    let inline: Vec<(&str, &str)> = at
        .get("style")
        .map(|s| s.split(';').filter_map(|p| p.split_once(':')).collect())
        .unwrap_or_default();
    if let Some(&(_, c)) = inline.iter().find(|p| p.0 == "color") {
        set("color", c);
    }
    for name in ["fill", "stroke", "stroke-width"] {
        if let Some(value) = at.get(name) {
            set(name, value);
        }
    }
    for (name, value) in inline {
        set(name, value);
    }
    if let Some(transform) = at.get("transform") {
        for part in transform.split_terminator(')') {
            let (name, values) = part.trim().split_once('(').expect("a transform");
            let v = numbers(values);
            let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
            match name.trim() {
                "translate" => style.then([1.0, 0.0, 0.0, 1.0, at(0), at(1)]),
                "scale" => {
                    let y = v.get(1).copied().unwrap_or(v[0]);
                    style.then([v[0], 0.0, 0.0, y, 0.0, 0.0]);
                }
                "rotate" => {
                    let (sin, cos) = at(0).to_radians().sin_cos();
                    style.then([1.0, 0.0, 0.0, 1.0, at(1), at(2)]);
                    style.then([cos, sin, -sin, cos, 0.0, 0.0]);
                    style.then([1.0, 0.0, 0.0, 1.0, -at(1), -at(2)]);
                }
                other => panic!("unknown transform {other}"),
            }
        }
    }
    style
}

fn numbers(text: &str) -> Vec<f64> {
    Scanner::new(text).all()
}

struct Scanner<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str) -> Self {
        Scanner {
            text: text.as_bytes(),
            at: 0,
        }
    }

    fn skip(&mut self) {
        while self
            .text
            .get(self.at)
            .is_some_and(|c| c.is_ascii_whitespace() || *c == b',')
        {
            self.at += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.text.get(self.at)?;
        c.is_ascii_alphabetic().then(|| {
            self.at += 1;
            c
        })
    }

    fn more(&mut self) -> bool {
        self.skip();
        self.text
            .get(self.at)
            .is_some_and(|c| !c.is_ascii_alphabetic())
    }

    fn number(&mut self) -> f64 {
        self.skip();
        let start = self.at;
        let mut dot = false;
        if matches!(self.text.get(self.at), Some(b'-' | b'+')) {
            self.at += 1;
        }
        while let Some(&c) = self.text.get(self.at) {
            match c {
                b'0'..=b'9' => self.at += 1,
                b'.' if !dot => {
                    dot = true;
                    self.at += 1;
                }
                b'e' => self.at += 2,
                _ => break,
            }
        }
        std::str::from_utf8(&self.text[start..self.at])
            .ok()
            .and_then(|s| s.parse().ok())
            .expect("a number in a path")
    }

    /// An arc flag, which may be written without a separator.
    fn flag(&mut self) -> bool {
        self.skip();
        let set = self.text.get(self.at) == Some(&b'1');
        self.at += 1;
        set
    }

    fn all(mut self) -> Vec<f64> {
        let mut found = Vec::new();
        while self.more() {
            found.push(self.number());
        }
        found
    }
}

type Point = (f64, f64);

fn cubic(out: &mut Vec<Point>, p0: Point, p1: Point, p2: Point, p3: Point) {
    let length = (p1.0 - p0.0).hypot(p1.1 - p0.1)
        + (p2.0 - p1.0).hypot(p2.1 - p1.1)
        + (p3.0 - p2.0).hypot(p3.1 - p2.1);
    // Relative to the view box, so small drawings stay smooth too.
    let steps = (length.sqrt() * 1.2).ceil().clamp(2.0, 40.0) as usize;
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push((
            a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
            a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
        ));
    }
}

/// An SVG arc as points (SVG 1.1, appendix F.6).
#[allow(clippy::too_many_arguments)]
fn arc(
    out: &mut Vec<Point>,
    from: Point,
    rx: f64,
    ry: f64,
    turn: f64,
    large: bool,
    sweep: bool,
    to: Point,
) {
    if rx == 0.0 || ry == 0.0 || from == to {
        out.push(to);
        return;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (x, y) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    let scale = (x * x) / (rx * rx) + (y * y) / (ry * ry);
    if scale > 1.0 {
        rx *= scale.sqrt();
        ry *= scale.sqrt();
    }
    let top = rx * rx * ry * ry - rx * rx * y * y - ry * ry * x * x;
    let bottom = rx * rx * y * y + ry * ry * x * x;
    let mut k = (top / bottom).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
    let centre = (
        cos * cx - sin * cy + (from.0 + to.0) / 2.0,
        sin * cx + cos * cy + (from.1 + to.1) / 2.0,
    );
    let start = ((y - cy) / ry).atan2((x - cx) / rx);
    let mut angle = ((-y - cy) / ry).atan2((-x - cx) / rx) - start;
    let full = std::f64::consts::TAU;
    if sweep && angle < 0.0 {
        angle += full;
    } else if !sweep && angle > 0.0 {
        angle -= full;
    }
    let steps = (angle.abs() * rx.max(ry).sqrt() * 1.4)
        .ceil()
        .clamp(2.0, 96.0) as usize;
    for i in 1..=steps {
        let (s, c) = (start + angle * i as f64 / steps as f64).sin_cos();
        out.push((
            centre.0 + rx * c * cos - ry * s * sin,
            centre.1 + rx * c * sin + ry * s * cos,
        ));
    }
    *out.last_mut().expect("steps") = to;
}

fn path(d: &str) -> Vec<Vec<Point>> {
    let mut s = Scanner::new(d);
    let mut contours: Vec<Vec<Point>> = Vec::new();
    let mut now: Vec<Point> = Vec::new();
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    // The last control point, for S and T.
    let mut control: Option<(u8, Point)> = None;
    while let Some(command) = s.command() {
        let relative = command.is_ascii_lowercase();
        let kind = command.to_ascii_uppercase();
        if kind == b'Z' {
            if !now.is_empty() {
                now.push(start);
                contours.push(std::mem::take(&mut now));
            }
            at = start;
            control = None;
            continue;
        }
        let mut first = true;
        while first || s.more() {
            let base = if relative { at } else { (0.0, 0.0) };
            let read = |s: &mut Scanner| (base.0 + s.number(), base.1 + s.number());
            if now.is_empty() && kind != b'M' {
                now.push(at);
            }
            match kind {
                b'M' => {
                    let to = read(&mut s);
                    if first {
                        if now.len() > 1 {
                            contours.push(std::mem::take(&mut now));
                        }
                        now.clear();
                        start = to;
                    }
                    now.push(to);
                    at = to;
                    control = None;
                }
                b'L' | b'H' | b'V' => {
                    let to = match kind {
                        b'L' => read(&mut s),
                        b'H' => (base.0 + s.number(), at.1),
                        _ => (at.0, base.1 + s.number()),
                    };
                    now.push(to);
                    at = to;
                    control = None;
                }
                b'C' | b'S' => {
                    let one = match (kind, control) {
                        (b'C', _) => read(&mut s),
                        (_, Some((b'C', c))) => (2.0 * at.0 - c.0, 2.0 * at.1 - c.1),
                        _ => at,
                    };
                    let two = read(&mut s);
                    let to = read(&mut s);
                    cubic(&mut now, at, one, two, to);
                    at = to;
                    control = Some((b'C', two));
                }
                b'Q' | b'T' => {
                    let one = match (kind, control) {
                        (b'Q', _) => read(&mut s),
                        (_, Some((b'Q', c))) => (2.0 * at.0 - c.0, 2.0 * at.1 - c.1),
                        _ => at,
                    };
                    let to = read(&mut s);
                    let lift = |p: Point| {
                        (
                            p.0 + 2.0 / 3.0 * (one.0 - p.0),
                            p.1 + 2.0 / 3.0 * (one.1 - p.1),
                        )
                    };
                    cubic(&mut now, at, lift(at), lift(to), to);
                    at = to;
                    control = Some((b'Q', one));
                }
                b'A' => {
                    let (rx, ry, turn) = (s.number(), s.number(), s.number());
                    let (large, sweep) = (s.flag(), s.flag());
                    let to = read(&mut s);
                    arc(&mut now, at, rx, ry, turn, large, sweep, to);
                    at = to;
                    control = None;
                }
                other => panic!("unknown path command {}", other as char),
            }
            first = false;
        }
    }
    if now.len() > 1 {
        contours.push(now);
    }
    contours
}

fn rect(x: f64, y: f64, w: f64, h: f64, r: f64) -> Vec<Vec<Point>> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let d = if r > 0.0 {
        format!(
            "M{} {y}H{}A{r} {r} 0 0 1 {} {}V{}A{r} {r} 0 0 1 {} {}H{}A{r} {r} 0 0 1 {x} {}V{}A{r} {r} 0 0 1 {} {y}Z",
            x + r,
            x + w - r,
            x + w,
            y + r,
            y + h - r,
            x + w - r,
            y + h,
            x + r,
            y + h - r,
            y + r,
            x + r
        )
    } else {
        format!("M{x} {y}h{w}v{h}h{}Z", -w)
    };
    path(&d)
}

fn shape(source: &str) -> (u32, Vec<Layer>) {
    let mut layers: Vec<Layer> = Vec::new();
    let mut stack = vec![Style {
        fill: Some(0),
        stroke: None,
        width: 1.0,
        color: 0,
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    }];
    let mut size = 256;
    for tag in source.split('<').skip(1) {
        let tag = &tag[..tag.find('>').expect("an unclosed tag")];
        if let Some(name) = tag.strip_prefix('/') {
            if name == "g" || name == "svg" {
                stack.pop();
            }
            continue;
        }
        let name = tag.split([' ', '/']).next().unwrap_or_default();
        let at = attributes(tag);
        let parent = *stack.last().expect("a style");
        let style = styled(parent, &at);
        let value = |key: &str| at.get(key).map_or(0.0, |v| v.parse::<f64>().expect(key));
        let contours = match name {
            "svg" => {
                let view = numbers(at.get("viewBox").expect("a view box"));
                size = view[2] as u32;
                stack.push(style);
                continue;
            }
            "g" => {
                stack.push(style);
                continue;
            }
            "path" => path(at.get("d").expect("path data")),
            "rect" => rect(
                value("x"),
                value("y"),
                value("width"),
                value("height"),
                value("rx"),
            ),
            "circle" => {
                let (cx, cy, r) = (value("cx"), value("cy"), value("r"));
                path(&format!(
                    "M{} {cy}A{r} {r} 0 1 0 {} {cy}A{r} {r} 0 1 0 {} {cy}Z",
                    cx - r,
                    cx + r,
                    cx - r
                ))
            }
            other => panic!("unknown element {other}"),
        };
        let placed: Vec<Vec<Point>> = contours
            .iter()
            .map(|c| c.iter().map(|&p| style.place(p)).collect())
            .collect();
        if let Some(grey) = style.fill {
            layers.push(Layer {
                grey,
                width: 0.0,
                contours: placed.clone(),
            });
        }
        if let Some(grey) = style.stroke {
            layers.push(Layer {
                grey,
                width: style.width * style.scale(),
                contours: placed,
            });
        }
    }
    (size, layers)
}

fn icons(folder: &Path, out: &Path) {
    let mut files: Vec<_> = fs::read_dir(folder)
        .expect("the icons folder")
        .map(|e| e.expect("an icon").path())
        .filter(|p| p.extension().is_some_and(|x| x == "svg"))
        .collect();
    files.sort();
    let mut code = String::new();
    let mut all = String::new();
    for file in files {
        let stem = file.file_stem().and_then(|s| s.to_str()).expect("a name");
        let constant = stem.to_uppercase().replace('-', "_");
        let (size, layers) = shape(&fs::read_to_string(&file).expect("an icon"));
        write!(
            code,
            "pub static {constant}: Shape = Shape {{ size: {size}, layers: &["
        )
        .unwrap();
        for layer in layers {
            let fixed = |v: f64| (v * UNIT).round() as i16;
            write!(
                code,
                "Layer {{ grey: {}, width: {}, points: &[",
                layer.grey,
                fixed(layer.width)
            )
            .unwrap();
            let mut ends = Vec::new();
            let mut count = 0;
            for contour in &layer.contours {
                for p in contour {
                    write!(code, "({},{}),", fixed(p.0), fixed(p.1)).unwrap();
                }
                count += contour.len();
                ends.push(count as u16);
            }
            write!(code, "], ends: &{ends:?} }},").unwrap();
        }
        code.push_str("] };\n");
        write!(all, "(\"{stem}\", &{constant}),").unwrap();
    }
    writeln!(code, "pub static ALL: &[(&str, &Shape)] = &[{all}];").unwrap();
    fs::write(out.join("icons.rs"), code).expect("writing the icons");
}

fn drawing(file: &Path, out: &Path) {
    let decoder = png::Decoder::new(std::io::BufReader::new(
        fs::File::open(file).expect("the drawing"),
    ));
    let mut decoder = decoder;
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a small PNG")];
    let info = reader.next_frame(&mut pixels).expect("PNG data");
    let channels = info.color_type.samples();
    let grey: Vec<u8> = pixels[..info.buffer_size()]
        .chunks_exact(channels)
        // Over white, where it is transparent.
        .map(|p| match *p {
            [grey, alpha] | [grey, _, _, alpha] => {
                let shown = u32::from(grey) * u32::from(alpha);
                ((shown + 255 * (255 - u32::from(alpha))) / 255) as u8
            }
            _ => p[0],
        })
        .collect();
    assert_eq!(info.width, info.height, "the drawing is square");
    fs::write(out.join("drawing.grey"), grey).expect("writing the drawing");
    fs::write(
        out.join("drawing.rs"),
        format!("pub const DRAWING_SIDE: usize = {};\n", info.width),
    )
    .expect("writing its size");
}

fn main() {
    println!("cargo::rerun-if-changed=icons");
    println!("cargo::rerun-if-changed=assets");
    let out = env::var_os("OUT_DIR").expect("OUT_DIR");
    icons(Path::new("icons"), Path::new(&out));
    drawing(Path::new("assets/drawing.png"), Path::new(&out));
}
