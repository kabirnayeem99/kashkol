//! The page a book is laid out on when nothing else is chosen.

use super::{Align, PageStyle, WHITE};

// The screen of a Kindle Paperwhite 4, in pixels
const SCREEN_WIDTH: u32 = 1072;
const SCREEN_HEIGHT: u32 = 1448;
const MARGIN: u32 = 70;
const FONT_SIZE: u32 = 40;
const OWN_PERCENT: u32 = 100;
const MIN_SPACE: u32 = 80;
/// The best kerning crengine has, with HarfBuzz
pub(crate) const BEST_KERNING: u32 = 3;
/// The plain gamma of crengine's table
pub(crate) const PLAIN_GAMMA: u32 = 15;
pub(crate) const LIGHT_HINTING: u32 = 2;
/// What the engine takes a screen to be
const DPI: u32 = 96;
const REGULAR_WEIGHT: u32 = 400;

impl Default for PageStyle {
    /// For a Kindle Paperwhite 4
    fn default() -> PageStyle {
        PageStyle {
            font: "Mutala".into(),
            // Each covers letters the others lack. Mutala comes before Noto, so
            // that the digits and brackets of Urdu text are Mutala's
            fallback_fonts: ["Mutala Nastaliq", "Mutala", "Noto Nastaliq Urdu"]
                .map(Into::into)
                .into(),
            width: SCREEN_WIDTH,
            height: SCREEN_HEIGHT,
            margin_x: MARGIN,
            margin_y: MARGIN,
            margin_bottom: MARGIN,
            font_size: FONT_SIZE,
            line_spacing: OWN_PERCENT,
            space_width: OWN_PERCENT,
            min_space: MIN_SPACE,
            two_columns: false,
            kerning: BEST_KERNING,
            gamma: PLAIN_GAMMA,
            hinting: LIGHT_HINTING,
            word_expansion: 0,
            dpi: DPI,
            book_styles: true,
            book_fonts: false,
            font_weight: REGULAR_WEIGHT,
            align: Align::Book,
            hyphenation: true,
            paper: WHITE,
            ink: 0,
            dither: false,
        }
    }
}
