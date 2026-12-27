//! Shaping (rustybuzz), right-to-left order (unicode-bidi) and drawing of text.
//!
//! The Latin and Bengali fonts stay loaded. The Urdu Nastaliq font is read when
//! Urdu text is first drawn and dropped after a screen without any.
//!
//! Taken over from the app's `text.rs`. What differs: the rasteriser and a
//! shaping buffer are kept and reused (so `draw` takes `&mut self`), figures are
//! lining and tabular as in the design, `Fonts::middle` places a line around a
//! height, and `paragraph`, `label` and `label_centred` are gone (the widgets
//! place their own lines).

use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};
use rustybuzz::{Direction, Face, Feature, UnicodeBuffer, script};
use unicode_bidi::{BidiInfo, Level};

use crate::canvas::{Canvas, Rect};
use crate::rich::{BOLD, ITALIC, SUBSCRIPT, SUPERSCRIPT, UNDERLINE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Bold,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub px: f32,
    pub weight: Weight,
    pub ink: u8,
}

impl Style {
    pub const fn new(px: f32) -> Self {
        Style {
            px,
            weight: Weight::Regular,
            ink: 0,
        }
    }

    pub const fn bold(mut self) -> Self {
        self.weight = Weight::Bold;
        self
    }

    pub const fn ink(mut self, ink: u8) -> Self {
        self.ink = ink;
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Script {
    Latin,
    Bengali,
    Arabic,
}

fn script_of(c: char) -> Option<Script> {
    match u32::from(c) {
        0x0980..=0x09ff => Some(Script::Bengali),
        0x0600..=0x06ff | 0x0750..=0x077f | 0x08a0..=0x08ff | 0xfb50..=0xfdff | 0xfe70..=0xfeff => {
            Some(Script::Arabic)
        }
        _ if c.is_alphabetic() => Some(Script::Latin),
        // Spaces, digits, punctuation and joiners follow their neighbours.
        _ => None,
    }
}

/// Splits a run of one direction into pieces of one script, in reading order.
fn script_runs(text: &str) -> Vec<(Script, Range<usize>)> {
    let first = text.chars().find_map(script_of).unwrap_or(Script::Latin);
    let mut runs: Vec<(Script, Range<usize>)> = Vec::new();
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let kind = script_of(c);
        match runs.last_mut() {
            Some((current, range)) if kind.is_none_or(|k| k == *current) => range.end = end,
            _ => runs.push((kind.unwrap_or(first), at..end)),
        }
    }
    runs
}

struct FontFile(Vec<u8>);

impl FontFile {
    fn load(path: &Path) -> io::Result<Self> {
        let data = std::fs::read(path)?;
        if Face::from_slice(&data, 0).is_none() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not a font"));
        }
        Ok(FontFile(data))
    }

    fn face(&self) -> Face<'_> {
        // Checked when it was loaded.
        Face::from_slice(&self.0, 0).expect("a checked font")
    }
}

pub struct Fonts {
    folder: PathBuf,
    regular: FontFile,
    bold: FontFile,
    /// Only with Literata; Kashkol Serif has the Bengali letters itself.
    bengali: Option<(FontFile, FontFile)>,
    italic: Option<FontFile>,
    bold_italic: Option<FontFile>,
    urdu: Option<FontFile>,
    urdu_used: bool,
    urdu_missing: bool,
    rasterizer: Rasterizer,
}

/// One shaped line, ready to draw.
struct Glyph {
    script: Script,
    id: u16,
    x: f32,
    y: f32,
    /// Where its cluster starts in the text, and the pen's travel over it.
    cluster: usize,
    left: f32,
    right: f32,
    rtl: bool,
    /// The formatting flags of [`crate::rich`].
    bits: u8,
}

/// The formatting at a byte, from the spans' ends and flags.
fn bits_at(spans: &[(usize, u8)], at: usize) -> u8 {
    spans.iter().find(|s| at < s.0).map_or(0, |s| s.1)
}

/// How a raised or lowered letter is set: its share of the size, and how far
/// below the baseline it sits, in sizes.
fn raised(bits: u8) -> (f32, f32) {
    if bits & SUPERSCRIPT != 0 {
        (0.65, -0.36)
    } else if bits & SUBSCRIPT != 0 {
        (0.65, 0.14)
    } else {
        (1.0, 0.0)
    }
}

pub struct Line {
    /// The size it was shaped at, which a very long word may have reduced.
    px: f32,
    /// The bytes of the paragraph on this line.
    pub range: Range<usize>,
    glyphs: Vec<Glyph>,
    pub width: f32,
    pub ascent: f32,
    pub height: f32,
    pub rtl: bool,
}

impl Fonts {
    /// Uses Kashkol Serif if it is in `folder`, else Literata and Noto Serif Bengali.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let named = |name: &str| FontFile::load(&folder.join(name));
        let kashkol = (
            named("KashkolSerif-Regular.ttf"),
            named("KashkolSerif-Bold.ttf"),
        );
        let (regular, bold, bengali) = match kashkol {
            (Ok(regular), Ok(bold)) => (regular, bold, None),
            _ => (
                named("Literata-Regular.ttf")?,
                named("Literata-Bold.ttf")?,
                Some((
                    named("NotoSerifBengali-Regular.ttf")?,
                    named("NotoSerifBengali-Bold.ttf")?,
                )),
            ),
        };
        Ok(Fonts {
            folder: folder.to_owned(),
            regular,
            bold,
            bengali,
            italic: named("KashkolSerif-Italic.ttf").ok(),
            bold_italic: named("KashkolSerif-BoldItalic.ttf").ok(),
            urdu: None,
            urdu_used: false,
            urdu_missing: false,
            rasterizer: Rasterizer::new(1, 1),
        })
    }

    pub fn start_screen(&mut self) {
        self.urdu_used = false;
    }

    pub fn end_screen(&mut self) {
        if !self.urdu_used {
            self.urdu = None;
        }
        self.rasterizer = Rasterizer::new(0, 0);
    }

    /// Gives back everything that can be read again: the Urdu font and the
    /// drawing buffer. No glyphs are kept anywhere.
    pub fn release(&mut self) {
        self.urdu = None;
        self.rasterizer = Rasterizer::new(0, 0);
    }

    pub fn urdu_loaded(&self) -> bool {
        self.urdu.is_some()
    }

    fn need(&mut self, text: &str) {
        if !text.chars().any(|c| script_of(c) == Some(Script::Arabic)) {
            return;
        }
        self.urdu_used = true;
        if self.urdu.is_none() && !self.urdu_missing {
            match FontFile::load(&self.folder.join("NotoNastaliqUrdu-Regular.ttf")) {
                Ok(font) => self.urdu = Some(font),
                // Shown as empty boxes rather than ending the program.
                Err(_) => self.urdu_missing = true,
            }
        }
    }

    fn file(&self, script: Script, weight: Weight, bits: u8) -> &FontFile {
        let weight = if bits & BOLD != 0 {
            Weight::Bold
        } else {
            weight
        };
        // Only Latin letters have italics.
        if script == Script::Latin && bits & ITALIC != 0 {
            let italic = match weight {
                Weight::Regular => &self.italic,
                Weight::Bold => &self.bold_italic,
            };
            if let Some(italic) = italic {
                return italic;
            }
        }
        let pick = |regular, bold| match weight {
            Weight::Regular => regular,
            Weight::Bold => bold,
        };
        match (script, &self.urdu, &self.bengali) {
            (Script::Arabic, Some(urdu), _) => urdu,
            (Script::Bengali, _, Some((regular, bold))) => pick(regular, bold),
            _ => pick(&self.regular, &self.bold),
        }
    }

    /// Nastaliq hangs far below its baseline and looks large, so it is set smaller.
    fn size(script: Script, px: f32) -> f32 {
        if script == Script::Arabic {
            px * 0.85
        } else {
            px
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_run(
        &self,
        text: &str,
        offset: usize,
        kind: Script,
        rtl: bool,
        style: Style,
        spans: &[(usize, u8)],
        line: &mut Line,
    ) {
        let bits = bits_at(spans, offset);
        let face = self.file(kind, style.weight, bits).face();
        let (share, drop) = raised(bits);
        let px = Self::size(kind, style.px) * share;
        let scale = px / face.units_per_em() as f32;
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.set_direction(if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        buffer.set_script(match kind {
            Script::Latin => script::LATIN,
            Script::Bengali => script::BENGALI,
            Script::Arabic => script::ARABIC,
        });
        if kind == Script::Arabic
            && let Ok(urdu) = "ur".parse()
        {
            buffer.set_language(urdu);
        }
        let figures = [
            Feature::new(rustybuzz::ttf_parser::Tag::from_bytes(b"lnum"), 1, ..),
            Feature::new(rustybuzz::ttf_parser::Tag::from_bytes(b"tnum"), 1, ..),
        ];
        let shaped = rustybuzz::shape(&face, &figures, buffer);
        for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            line.glyphs.push(Glyph {
                cluster: offset + info.cluster as usize,
                left: line.width,
                right: line.width + position.x_advance as f32 * scale,
                rtl,
                script: kind,
                id: info.glyph_id as u16,
                x: line.width + position.x_offset as f32 * scale,
                y: -(position.y_offset as f32) * scale + drop * style.px,
                bits: bits_at(spans, offset + info.cluster as usize),
            });
            line.width += position.x_advance as f32 * scale;
        }
        // The merged font's own metrics leave far too much room, so only
        // Nastaliq, which needs it, is measured.
        if kind == Script::Arabic {
            let ascent = f32::from(face.ascender()) * scale;
            let descent = -f32::from(face.descender()) * scale;
            let below = (line.height - line.ascent).max(descent);
            line.ascent = line.ascent.max(ascent);
            line.height = line.ascent + below;
        }
    }

    /// Shapes `range` of a paragraph in the order it appears on the screen.
    fn line(
        &self,
        bidi: &BidiInfo,
        range: Range<usize>,
        style: Style,
        spans: &[(usize, u8)],
    ) -> Line {
        let mut line = Line {
            px: style.px,
            glyphs: Vec::new(),
            width: 0.0,
            ascent: style.px,
            height: style.px * 1.4,
            rtl: false,
            range: range.clone(),
        };
        let Some(paragraph) = bidi.paragraphs.first() else {
            return line;
        };
        line.rtl = paragraph.level.is_rtl();
        if range.is_empty() {
            return line;
        }
        let (levels, runs): (Vec<Level>, _) = bidi.visual_runs(paragraph, range);
        for run in runs {
            let rtl = levels[run.start].is_rtl();
            let mut pieces = script_runs(&bidi.text[run.clone()]);
            if rtl {
                pieces.reverse();
            }
            for (kind, piece) in pieces {
                let (start, end) = (run.start + piece.start, run.start + piece.end);
                // Cut where the face or size changes. Urdu has one face, and
                // stays whole so that its letters join.
                let shape = match kind {
                    Script::Arabic => SUPERSCRIPT | SUBSCRIPT,
                    _ => BOLD | ITALIC | SUPERSCRIPT | SUBSCRIPT,
                };
                let mut cuts = vec![start];
                for span in spans.iter().filter(|s| s.0 > start && s.0 < end) {
                    if bits_at(spans, span.0 - 1) & shape != bits_at(spans, span.0) & shape {
                        cuts.push(span.0);
                    }
                }
                cuts.push(end);
                let mut parts: Vec<_> = cuts.windows(2).map(|w| w[0]..w[1]).collect();
                if rtl {
                    parts.reverse();
                }
                for part in parts {
                    let at = part.start;
                    let text = &bidi.text[part];
                    self.shape_run(text, at, kind, rtl, style, spans, &mut line);
                }
            }
        }
        line
    }

    pub fn single(&mut self, text: &str, style: Style) -> Line {
        self.need(text);
        let bidi = BidiInfo::new(text, None);
        self.line(&bidi, 0..text.len(), style, &[])
    }

    /// Breaks `text` into at most `max_lines` lines no wider than `width`, ending
    /// with an ellipsis if text is left over.
    pub fn wrap(
        &mut self,
        text: &str,
        mut style: Style,
        width: f32,
        max_lines: usize,
    ) -> Vec<Line> {
        // A word too wide for a line first makes the text smaller, down to a
        // limit, and only then is cut.
        self.need(text);
        let smallest = style.px * SMALLEST;
        let widest = |fonts: &Fonts, style: Style| {
            text.split_whitespace()
                .map(|w| {
                    let bidi = BidiInfo::new(w, None);
                    fonts.line(&bidi, 0..w.len(), style, &[]).width
                })
                .fold(0.0_f32, f32::max)
        };
        while style.px > smallest && widest(self, style) > width {
            style.px = (style.px * 0.95).max(smallest);
        }
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            if lines.len() >= max_lines {
                break;
            }
            let paragraph = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
            if paragraph.is_empty() {
                continue;
            }
            self.need(&paragraph);
            let left = max_lines - lines.len();
            self.wrap_paragraph(&paragraph, &[], style, width, left, &mut lines);
        }
        lines
    }

    /// All the lines of one formatted paragraph.
    pub fn wrap_flat(
        &mut self,
        text: &str,
        spans: &[(usize, u8)],
        style: Style,
        width: f32,
    ) -> Vec<Line> {
        self.need(text);
        let mut lines = Vec::new();
        self.wrap_paragraph(text, spans, style, width, usize::MAX, &mut lines);
        lines
    }

    /// One line of a formatted paragraph: the bytes in `range`, in the order
    /// the whole paragraph gives them.
    pub fn flat_line(
        &mut self,
        text: &str,
        spans: &[(usize, u8)],
        range: Range<usize>,
        style: Style,
    ) -> Line {
        self.need(text);
        self.line(&BidiInfo::new(text, None), range, style, spans)
    }

    fn wrap_paragraph(
        &self,
        text: &str,
        spans: &[(usize, u8)],
        style: Style,
        width: f32,
        max_lines: usize,
        lines: &mut Vec<Line>,
    ) {
        let bidi = BidiInfo::new(text, None);
        let measure = |range: Range<usize>| self.line(&bidi, range, style, spans).width;
        let space = self.line(&BidiInfo::new(" ", None), 0..1, style, &[]).width;
        let mut start = 0;
        let mut made = 0;
        while start < text.len() && made < max_lines {
            let mut end = start;
            let mut used = 0.0;
            for word in text[start..].split_inclusive(' ') {
                let trimmed = word.trim_end();
                let advance = measure(end..end + trimmed.len());
                if used + advance > width {
                    break;
                }
                used += advance + space;
                end += word.len();
            }
            if end == start {
                // One word wider than the line: cut it between syllables.
                let word = text[start..].split(' ').next().unwrap_or_default();
                for at in break_points(word) {
                    if measure(start..start + at) > width && end > start {
                        break;
                    }
                    end = start + at;
                }
            }
            made += 1;
            let shown = start + text[start..end].trim_end().len();
            if made == max_lines && end < text.len() {
                lines.push(self.ellipsis(&text[start..shown], style, width));
                return;
            }
            lines.push(self.line(&bidi, start..shown, style, spans));
            start = end;
        }
    }

    fn ellipsis(&self, text: &str, style: Style, width: f32) -> Line {
        let mut cuts = break_points(text);
        loop {
            let end = cuts.pop().unwrap_or(0);
            let cut = format!("{}…", text[..end].trim_end());
            let line = self.line(&BidiInfo::new(&cut, None), 0..cut.len(), style, &[]);
            if line.width <= width || end == 0 {
                return line;
            }
        }
    }

    /// Every place in `text`, shaped as `line`, where a cursor may stand: how
    /// far right of the line's start, and the byte. Right-to-left pieces put
    /// their first letter on the right.
    pub fn stops(text: &str, line: &Line) -> Vec<(f32, usize)> {
        // Each cluster's extent, in the order of the text.
        let mut clusters: Vec<(usize, f32, f32, bool)> = Vec::new();
        for glyph in &line.glyphs {
            match clusters.iter_mut().find(|c| c.0 == glyph.cluster) {
                Some(c) => {
                    c.1 = c.1.min(glyph.left);
                    c.2 = c.2.max(glyph.right);
                }
                None => clusters.push((glyph.cluster, glyph.left, glyph.right, glyph.rtl)),
            }
        }
        clusters.sort_by_key(|c| c.0);
        let mut points = break_points(text);
        points.insert(0, 0);
        points.dedup();
        let edge = |at: usize| {
            // Before the cluster holding the byte, or behind the last one.
            match clusters.iter().rev().find(|c| c.0 <= at) {
                Some(&(start, left, right, rtl)) if at < text.len() => {
                    // Inside a ligature: in proportion to the bytes.
                    let end = clusters
                        .iter()
                        .find(|c| c.0 > start)
                        .map_or(text.len(), |c| c.0);
                    let share = (at - start) as f32 / (end - start).max(1) as f32;
                    if rtl {
                        right - share * (right - left)
                    } else {
                        left + share * (right - left)
                    }
                }
                Some(&(_, left, right, rtl)) => {
                    if rtl {
                        left
                    } else {
                        right
                    }
                }
                None => 0.0,
            }
        };
        points.into_iter().map(|at| (edge(at), at)).collect()
    }

    pub fn draw(&mut self, canvas: &mut Canvas, line: &Line, x: f32, baseline: f32, style: Style) {
        let mut rasterizer = std::mem::replace(&mut self.rasterizer, Rasterizer::new(0, 0));
        let style = Style {
            px: line.px,
            ..style
        };
        for glyph in &line.glyphs {
            let face = self.file(glyph.script, style.weight, glyph.bits).face();
            let size = Self::size(glyph.script, style.px) * raised(glyph.bits).0;
            let scale = size / face.units_per_em() as f32;
            if glyph.bits & UNDERLINE != 0 {
                let thick = (style.px * 0.06).round().max(1.0) as i32;
                let from = (x + glyph.left).floor() as i32;
                let to = (x + glyph.right).ceil() as i32;
                let under = (baseline + style.px * 0.14).round() as i32;
                canvas.fill(Rect::new(from, under, to - from, thick), style.ink);
            }
            // Urdu has no bold face: drawn twice, a hair apart.
            let thicken = glyph.script == Script::Arabic && glyph.bits & BOLD != 0;
            let origin = (x + glyph.x, baseline + glyph.y);
            let Some((left, top)) = rasterize(&mut rasterizer, &face, glyph.id, scale, origin)
            else {
                continue;
            };
            rasterizer.for_each_pixel_2d(|px, py, coverage| {
                let coverage = (coverage.clamp(0.0, 1.0) * 255.0) as u8;
                if coverage > 0 {
                    let (cx, cy) = (left + px as i32, top + py as i32);
                    canvas.blend(cx, cy, style.ink, coverage);
                    if thicken {
                        let by = (style.px / 40.0).round().max(1.0) as i32;
                        canvas.blend(cx + by, cy, style.ink, coverage);
                    }
                }
            });
        }
        self.rasterizer = rasterizer;
    }

    /// The baseline that centres `line` on the height `y`, as a browser does.
    pub fn middle(line: &Line, y: f32, style: Style) -> f32 {
        if line.ascent > line.px {
            y - line.height / 2.0 + line.ascent
        } else {
            y + 0.32 * line.px.min(style.px)
        }
    }
}

/// How far a long word may shrink the text before it is cut.
const SMALLEST: f32 = 0.75;

/// Whether an Arabic-script letter never joins the one after it.
fn ends_a_joined_part(c: char) -> bool {
    matches!(
        c,
        'ء' | 'آ'
            | 'أ'
            | 'ؤ'
            | 'إ'
            | 'ا'
            | 'د'
            | 'ذ'
            | 'ر'
            | 'ز'
            | 'و'
            | 'ڈ'
            | 'ڑ'
            | 'ژ'
            | 'ۃ'
            | 'ے'
            | 'ۓ'
    )
}

/// Byte offsets where a word may be cut: not before a combining mark or a joiner,
/// nor after a Bengali hasanta, nor between two joined Urdu letters.
fn break_points(word: &str) -> Vec<usize> {
    let mut points = Vec::new();
    let mut previous = None;
    // The last letter, past any marks.
    let mut letter = None;
    for (at, c) in word.char_indices() {
        let joined = matches!(u32::from(c),
            0x0300..=0x036f | 0x064b..=0x065f | 0x0670 | 0x06d6..=0x06ed
            | 0x0981..=0x0983 | 0x09bc | 0x09be..=0x09cd | 0x09d7 | 0x200c | 0x200d);
        let arabic = |c: char| script_of(c) == Some(Script::Arabic) && c.is_alphabetic();
        let inside_part = arabic(c) && letter.is_some_and(|p| arabic(p) && !ends_a_joined_part(p));
        if at > 0 && !joined && !inside_part && !matches!(previous, Some('\u{09cd}' | '\u{200d}')) {
            points.push(at);
        }
        previous = Some(c);
        if !joined {
            letter = Some(c);
        }
    }
    points.push(word.len());
    points
}

struct Outline<'a> {
    rasterizer: &'a mut Rasterizer,
    scale: f32,
    dx: f32,
    dy: f32,
    start: Point,
    at: Point,
}

/// Draws a glyph whose origin is at `(gx, gy)` into the rasterizer, and
/// returns where the rasterizer's top left corner is on the canvas.
fn rasterize(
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
    if !(w >= 1.0 && h >= 1.0 && w <= 512.0 && h <= 512.0) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_split_and_neutrals_stay_with_their_neighbour() {
        let runs = script_runs("প্রজেক্ট Hail, اردو");
        let kinds: Vec<Script> = runs.iter().map(|r| r.0).collect();
        assert_eq!(kinds, [Script::Bengali, Script::Latin, Script::Arabic]);
    }

    #[test]
    fn no_glyph_floods_its_rectangle() {
        let fonts = std::env::var_os("KASHKOL_FONTS").map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts"),
            std::path::PathBuf::from,
        );
        let data = std::fs::read(fonts.join("KashkolSerif-Regular.ttf")).unwrap();
        let face = Face::from_slice(&data, 0).unwrap();
        let mut rasterizer = Rasterizer::new(1, 1);
        let mut flooded = Vec::new();
        for glyph in 0..face.number_of_glyphs() {
            let Some(bounds) = face.glyph_bounding_box(GlyphId(glyph)) else {
                continue;
            };
            // Caption sizes, with the left edge on a whole pixel and a hair
            // to either side, where rounding goes wrong.
            for px in [26.0, 30.0, 34.0] {
                let scale = px / face.units_per_em() as f32;
                let edge = 800.0 - f32::from(bounds.x_min) * scale;
                for gx in [edge.next_down().next_down(), edge.next_down(), edge] {
                    if rasterize(&mut rasterizer, &face, glyph, scale, (gx, 200.0)).is_none() {
                        continue;
                    }
                    let mut corner = 0.0;
                    rasterizer.for_each_pixel(|_, coverage| corner = coverage);
                    if corner > 0.01 {
                        flooded.push((glyph, px, gx));
                    }
                }
            }
        }
        assert!(
            flooded.is_empty(),
            "{}, such as {:?}",
            flooded.len(),
            flooded.first()
        );
    }

    #[test]
    fn a_wide_word_shrinks_before_it_is_cut() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let mut fonts = Fonts::open(&folder).expect("the fonts");
        let style = Style::new(30.0);
        let wide = fonts.single("Extraordinarily", style).width;
        let lines = fonts.wrap("Extraordinarily", style, wide * 0.9, 2);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].px < 30.0 && lines[0].px >= 30.0 * SMALLEST);
        let lines = fonts.wrap("Extraordinarily", style, wide * 0.4, 2);
        assert_eq!((lines.len(), lines[0].px), (2, 30.0 * SMALLEST));
    }

    #[test]
    fn words_are_not_cut_inside_a_syllable() {
        // ক্ষি is one syllable.
        assert_eq!(break_points("ক্ষিক"), [12, 15]);
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;
    use std::path::Path;

    fn stops(text: &str) -> Vec<(f32, usize)> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let mut fonts = Fonts::open(&folder).expect("the fonts");
        let line = fonts.single(text, Style::new(40.0));
        Fonts::stops(text, &line)
    }

    #[test]
    fn the_cursor_runs_with_the_script() {
        let english = stops("abc");
        assert_eq!(english.len(), 4);
        assert!(english.windows(2).all(|w| w[0].0 < w[1].0));
        let urdu = stops("دریا");
        assert!(urdu.windows(2).all(|w| w[0].0 > w[1].0), "{urdu:?}");
        // In a mixed line the English goes right and the Urdu goes left.
        let mixed = stops("ab دری");
        assert!(mixed[0].0 < mixed[1].0);
        let urdu_part: Vec<_> = mixed.iter().filter(|s| s.1 >= 3 && s.1 < 9).collect();
        assert!(urdu_part.windows(2).all(|w| w[0].0 > w[1].0), "{mixed:?}");
    }

    #[test]
    fn no_cursor_inside_a_bangla_syllable() {
        // কি has one place before and one after.
        let at: Vec<usize> = stops("কিক").iter().map(|s| s.1).collect();
        assert_eq!(at, [0, 6, 9]);
    }
}
