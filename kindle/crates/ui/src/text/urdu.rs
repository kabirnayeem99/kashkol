//! The Urdu fonts: read when first needed, and what only Nastaliq asks of a
//! line.

use std::ops::Range;
use std::path::Path;

use rustybuzz::Face;

use super::file::FontFile;
use super::scripts::{Script, script_of};
use super::{Fonts, Line, Style, raised};

/// The room a line of Urdu takes above and below its baseline, in sizes of the
/// text: what Noto Nastaliq's own line box takes at this size.
pub(super) const URDU_ABOVE: f32 = 1.904 * URDU_SIZE;
pub(super) const URDU_BELOW: f32 = 0.596 * URDU_SIZE;

/// Both Nastaliq fonts are set this much smaller than the other scripts: at
/// their own size the tall letters are cut at the top and bottom of a line.
pub(super) const URDU_SIZE: f32 = 0.85;

/// A font read when first needed and dropped with the Urdu.
pub(super) struct Later {
    name: &'static str,
    pub(super) font: Option<FontFile>,
    /// It could not be read, and is not asked for again.
    pub(super) missing: bool,
}

impl Later {
    pub(super) const fn new(name: &'static str) -> Self {
        Later {
            name,
            font: None,
            missing: false,
        }
    }

    pub(super) fn read(&mut self, folder: &Path) {
        if self.font.is_none() && !self.missing {
            match FontFile::load(&folder.join(self.name)) {
                Ok(font) => self.font = Some(font),
                // Shown as empty boxes rather than ending the program.
                Err(_) => self.missing = true,
            }
        }
    }
}

/// The Urdu fonts.
pub(super) struct Urdu {
    pub(super) regular: Later,
    pub(super) bold: Later,
    /// For the letters the other two lack.
    pub(super) noto: Later,
}

impl Urdu {
    pub(super) const fn new() -> Self {
        Urdu {
            regular: Later::new("MutalaNastaliq-Regular.ttf"),
            bold: Later::new("MutalaNastaliq-Bold.ttf"),
            noto: Later::new("NotoNastaliqUrdu-Regular.ttf"),
        }
    }

    pub(super) fn drop_fonts(&mut self) {
        self.regular.font = None;
        self.bold.font = None;
        self.noto.font = None;
    }

    /// Whether `text` has a letter the Urdu font cannot show.
    pub(super) fn lacks(face: Option<&Face<'_>>, text: &str) -> bool {
        text.chars()
            .filter(|&c| script_of(c) == Some(Script::Arabic))
            .any(|c| face.is_none_or(|face| face.glyph_index(c).is_none()))
    }
}

impl Fonts {
    /// Widens `line` by the Urdu ink that reaches past its end, so that text
    /// set against the right edge of its place is not cut.
    pub(super) fn take_in_overhang(&self, style: Style, line: &mut Line) {
        let past = line
            .glyphs
            .iter()
            .filter(|g| matches!(g.script, Script::Arabic | Script::Rare))
            .filter_map(|g| {
                let face = self.file(g.script, style.weight, g.bits).face();
                let ink = face.glyph_bounding_box(rustybuzz::ttf_parser::GlyphId(g.id))?;
                let size = Self::size(g.script, style.px, g.bits) * raised(g.bits).0;
                let scale = size / face.units_per_em() as f32;
                Some(g.x + f32::from(ink.x_max) * scale - line.width)
            })
            .fold(0.0_f32, f32::max);
        line.overhang = past;
        line.width += past;
    }

    /// Urdu with a letter the Urdu font lacks is split between words, so that
    /// only those words are drawn with Noto, their letters joined.
    pub(super) fn by_font(
        &self,
        text: &str,
        kind: Script,
        range: Range<usize>,
    ) -> Vec<(Script, Range<usize>)> {
        if kind != Script::Arabic {
            return vec![(kind, range)];
        }
        let face = self.urdu.regular.font.as_ref().map(FontFile::face);
        if self.urdu.noto.font.is_none() || !Urdu::lacks(face, &text[range.clone()]) {
            return vec![(kind, range)];
        }
        let mut parts: Vec<(Script, Range<usize>)> = Vec::new();
        let mut at = range.start;
        for word in text[range].split_inclusive(' ') {
            let end = at + word.len();
            let kind = if Urdu::lacks(face, word) {
                Script::Rare
            } else {
                Script::Arabic
            };
            match parts.last_mut() {
                Some((last, range)) if *last == kind => range.end = end,
                _ => parts.push((kind, at..end)),
            }
            at = end;
        }
        parts
    }
}
