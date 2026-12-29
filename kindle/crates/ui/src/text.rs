//! Shaping (rustybuzz), right-to-left order (unicode-bidi) and drawing of text.
//!
//! The Latin and Bengali fonts stay loaded. The italics are read when first set.
//! The Urdu font, Mutala Nastaliq, is read when Urdu text is first drawn, its
//! bold only for bold Urdu, and Noto Nastaliq Urdu only for a letter the Urdu
//! font lacks. All are dropped after a screen without Urdu.
//!
//! Taken over from the app's `text.rs`. What differs: the rasteriser and a
//! shaping buffer are kept and reused (so `draw` takes `&mut self`), digits are
//! lining and equally wide as in the design, `Fonts::middle` places a line around a
//! height, and `paragraph`, `label` and `label_centred` are gone (the widgets
//! place their own lines).

use file::FontFile;
use scripts::{Script, break_points, script_of, script_runs};
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use urdu::{URDU_ABOVE, URDU_BELOW, URDU_SIZE, Urdu};

use ab_glyph_rasterizer::Rasterizer;
use rustybuzz::{Direction, Feature, UnicodeBuffer, script};
use unicode_bidi::{BidiInfo, Level};

use crate::canvas::{Canvas, Rect};
use crate::rich::{BOLD, ITALIC, LARGE_URDU, SUBSCRIPT, SUPERSCRIPT, UNDERLINE};
use outline::rasterize;
pub use sample::sample;

mod file;
mod outline;
mod sample;
mod scripts;
mod urdu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Bold,
}

/// Which font an ellipsis comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dots {
    /// That of the text before it, as other punctuation.
    Neighbour,
    /// The main font, whatever surrounds it.
    Main,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub px: f32,
    pub weight: Weight,
    pub ink: u8,
    pub dots: Dots,
}

impl Style {
    pub const fn new(px: f32) -> Self {
        Style {
            px,
            weight: Weight::Regular,
            ink: 0,
            dots: Dots::Neighbour,
        }
    }

    /// The ellipsis of the main font.
    pub const fn own(px: f32) -> Self {
        let mut style = Style::new(px);
        style.dots = Dots::Main;
        style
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

pub struct Fonts {
    folder: PathBuf,
    regular: FontFile,
    bold: FontFile,
    /// Only with Literata; Mutala has the Bengali letters itself.
    bengali: Option<(FontFile, FontFile)>,
    italic: Option<FontFile>,
    bold_italic: Option<FontFile>,
    italic_read: bool,
    urdu: Urdu,
    urdu_used: bool,
    /// How many screens have been started and not ended.
    screens: u32,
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

/// A raised or lowered letter's share of the size, and how far it sits above
/// or below the baseline, in sizes.
const RAISED_SIZE: f32 = 0.65;
const ABOVE_BASELINE: f32 = 0.36;
const BELOW_BASELINE: f32 = 0.14;
/// The height of a line with nothing in it, in sizes.
const EMPTY_LINE_HIGH: f32 = 1.4;
/// Words too wide are tried this much smaller each time.
const SHRINK_STEP: f32 = 0.95;
/// The underline's thickness and place under the baseline, in sizes.
const UNDERLINE_THICK: f32 = 0.06;
const UNDERLINE_DOWN: f32 = 0.14;
/// From the middle of a line to its baseline, in sizes.
const MIDDLE_TO_BASELINE: f32 = 0.32;

/// How a raised or lowered letter is set: its share of the size, and how far
/// below the baseline it sits, in sizes.
fn raised(bits: u8) -> (f32, f32) {
    if bits & SUPERSCRIPT != 0 {
        (RAISED_SIZE, -ABOVE_BASELINE)
    } else if bits & SUBSCRIPT != 0 {
        (RAISED_SIZE, BELOW_BASELINE)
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
    /// The part of the width that is ink of the last letter past its place: a
    /// Nastaliq kaf's stroke reaches far to the right.
    overhang: f32,
    pub ascent: f32,
    pub height: f32,
    pub rtl: bool,
}

impl Fonts {
    /// Uses Mutala if it is in `folder`, else Literata and Noto Serif Bengali.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let named = |name: &str| FontFile::load(&folder.join(name));
        let kashkol = (named("Mutala-Regular.ttf"), named("Mutala-Bold.ttf"));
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
            italic: None,
            bold_italic: None,
            italic_read: false,
            urdu: Urdu::new(),
            urdu_used: false,
            screens: 0,
            rasterizer: Rasterizer::new(1, 1),
        })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// A screen drawn inside another is part of that one.
    pub fn start_screen(&mut self) {
        if self.screens == 0 {
            self.urdu_used = false;
        }
        self.screens += 1;
    }

    pub fn end_screen(&mut self) {
        self.screens = self.screens.saturating_sub(1);
        if self.screens > 0 {
            return;
        }
        if !self.urdu_used {
            self.urdu.drop_fonts();
        }
        self.rasterizer = Rasterizer::new(0, 0);
    }

    /// Gives back everything that can be read again: the Urdu fonts, the italics
    /// and the drawing buffer. No glyphs are kept anywhere.
    pub fn release(&mut self) {
        self.urdu.drop_fonts();
        self.italic = None;
        self.bold_italic = None;
        self.italic_read = false;
        self.rasterizer = Rasterizer::new(0, 0);
    }

    pub fn urdu_loaded(&self) -> bool {
        self.urdu.regular.font.is_some()
    }

    /// Reads what the Urdu in `text` needs, bold if any of it is.
    fn need(&mut self, text: &str, bold: bool) {
        if !text.chars().any(|c| script_of(c) == Some(Script::Arabic)) {
            return;
        }
        self.urdu_used = true;
        self.urdu.regular.read(&self.folder);
        if bold {
            self.urdu.bold.read(&self.folder);
        }
        let face = self.urdu.regular.font.as_ref().map(FontFile::face);
        if Urdu::lacks(face, text) {
            self.urdu.noto.read(&self.folder);
        }
    }

    /// [`Fonts::need`] for a formatted text.
    fn need_spans(&mut self, text: &str, spans: &[(usize, u8)], style: Style) {
        let bold = style.weight == Weight::Bold
            || text.char_indices().any(|(at, c)| {
                script_of(c) == Some(Script::Arabic) && bits_at(spans, at) & BOLD != 0
            });
        self.need(text, bold);
    }

    /// Reads the italics if a span asks for them.
    fn need_italic(&mut self, spans: &[(usize, u8)]) {
        if self.italic_read || !spans.iter().any(|s| s.1 & ITALIC != 0) {
            return;
        }
        let named = |name: &str| FontFile::load(&self.folder.join(name)).ok();
        self.italic = named("Mutala-Italic.ttf");
        self.bold_italic = named("Mutala-BoldItalic.ttf");
        self.italic_read = true;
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
        let urdu = match script {
            Script::Arabic if weight == Weight::Bold => {
                let bold = self.urdu.bold.font.as_ref();
                bold.or(self.urdu.regular.font.as_ref())
            }
            Script::Arabic => self.urdu.regular.font.as_ref(),
            Script::Rare => self.urdu.noto.font.as_ref(),
            Script::Latin | Script::Bengali => None,
        };
        match (urdu, script, &self.bengali) {
            (Some(urdu), ..) => urdu,
            (None, Script::Bengali, Some((regular, bold))) => pick(regular, bold),
            _ => pick(&self.regular, &self.bold),
        }
    }

    /// Nastaliq hangs far below its baseline and looks large, so it is set
    /// smaller; but not as small where the bits ask for [`LARGE_URDU`].
    fn size(script: Script, px: f32, bits: u8) -> f32 {
        match script {
            Script::Arabic | Script::Rare => px * URDU_SIZE * enlarged(bits),
            Script::Latin | Script::Bengali => px,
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
        let px = Self::size(kind, style.px, bits) * share;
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
            Script::Arabic | Script::Rare => script::ARABIC,
        });
        let urdu = matches!(kind, Script::Arabic | Script::Rare);
        if urdu && let Ok(urdu) = "ur".parse() {
            buffer.set_language(urdu);
        }
        let figures = [
            Feature::new(rustybuzz::ttf_parser::Tag::from_bytes(b"lnum"), 1, ..),
            Feature::new(rustybuzz::ttf_parser::Tag::from_bytes(b"tnum"), 1, ..),
        ];
        let shaped = rustybuzz::shape(face, &figures, buffer);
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
        // Nastaliq needs more room than a line of the other scripts. The fonts'
        // own line boxes leave far too much, so it is given here.
        if urdu {
            let room = style.px * share * enlarged(bits);
            let ascent = URDU_ABOVE * room;
            let descent = URDU_BELOW * room;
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
            overhang: 0.0,
            ascent: style.px,
            height: style.px * EMPTY_LINE_HIGH,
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
            let mut pieces = script_runs(&bidi.text[run.clone()], style.dots);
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
                let mut parts: Vec<_> = cuts
                    .windows(2)
                    .flat_map(|w| self.by_font(bidi.text, kind, w[0]..w[1]))
                    .collect();
                if rtl {
                    parts.reverse();
                }
                for (kind, part) in parts {
                    let at = part.start;
                    let text = &bidi.text[part];
                    self.shape_run(text, at, kind, rtl, style, spans, &mut line);
                }
            }
        }
        self.take_in_overhang(style, &mut line);
        line
    }

    pub fn single(&mut self, text: &str, style: Style) -> Line {
        self.need(text, style.weight == Weight::Bold);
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
        let bold = style.weight == Weight::Bold;
        self.need(text, bold);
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
            style.px = (style.px * SHRINK_STEP).max(smallest);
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
            self.need(&paragraph, bold);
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
        self.need_spans(text, spans, style);
        self.need_italic(spans);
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
        self.need_spans(text, spans, style);
        self.need_italic(spans);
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
        // Only the line's last letter may reach past it, so the words are summed
        // without that.
        let advance_of = |line: Line| line.width - line.overhang;
        let measure = |range: Range<usize>| advance_of(self.line(&bidi, range, style, spans));
        let width_of = |alone: &str| {
            let bidi = BidiInfo::new(alone, None);
            advance_of(self.line(&bidi, 0..alone.len(), style, &[]))
        };
        let space = width_of(" ");
        // Between Urdu words the space is the Urdu font's, which is wider.
        let urdu = text.chars().any(|c| script_of(c) == Some(Script::Arabic));
        let urdu_space = urdu.then(|| width_of("ا ") - width_of("ا"));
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
                let arabic = trimmed
                    .chars()
                    .any(|c| script_of(c) == Some(Script::Arabic));
                used += advance + urdu_space.filter(|_| arabic).unwrap_or(space);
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
            let mut shown = start + text[start..end].trim_end().len();
            let mut line = self.line(&bidi, start..shown, style, spans);
            // Urdu words may be wider together than one by one: the last one
            // then goes to the next line.
            while urdu && line.width > width {
                let Some(space_at) = text[start..shown].rfind(' ') else {
                    break;
                };
                end = start + space_at + 1;
                shown = start + text[start..end].trim_end().len();
                line = self.line(&bidi, start..shown, style, spans);
            }
            if made == max_lines && end < text.len() {
                lines.push(self.ellipsis(&text[start..shown], style, width));
                return;
            }
            lines.push(line);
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
            let size = Self::size(glyph.script, style.px, glyph.bits) * raised(glyph.bits).0;
            let scale = size / face.units_per_em() as f32;
            if glyph.bits & UNDERLINE != 0 {
                let thick = (style.px * UNDERLINE_THICK).round().max(1.0) as i32;
                let from = (x + glyph.left).floor() as i32;
                let to = (x + glyph.right).ceil() as i32;
                let under = (baseline + style.px * UNDERLINE_DOWN).round() as i32;
                canvas.fill(Rect::new(from, under, to - from, thick), style.ink);
            }
            let origin = (x + glyph.x, baseline + glyph.y);
            let Some((left, top)) = rasterize(&mut rasterizer, face, glyph.id, scale, origin)
            else {
                continue;
            };
            rasterizer.for_each_pixel_2d(|px, py, coverage| {
                let coverage = (coverage.clamp(0.0, 1.0) * f32::from(u8::MAX)) as u8;
                if coverage > 0 {
                    let (cx, cy) = (left + px as i32, top + py as i32);
                    canvas.blend(cx, cy, style.ink, coverage);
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
            y + MIDDLE_TO_BASELINE * line.px.min(style.px)
        }
    }
}

/// How much larger the Urdu of a word card is than Urdu of the same size
/// elsewhere, so that it is as large as on a book's page.
const URDU_ON_CARD: f32 = 1.33;

/// What the bits make of the size of Urdu.
fn enlarged(bits: u8) -> f32 {
    if bits & LARGE_URDU != 0 {
        URDU_ON_CARD
    } else {
        1.0
    }
}

/// How far a long word may shrink the text before it is cut.
const SMALLEST: f32 = 0.75;

#[cfg(test)]
mod tests;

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
