//! How pages look, and what is chosen when nothing else is.

/// The paper of a page unless another is chosen
pub(crate) const WHITE: u8 = u8::MAX;

/// How pages look. Sizes are in pixels of the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct PageStyle {
    pub font: String,
    pub fallback_fonts: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub margin_x: u32,
    pub margin_y: u32,
    /// The margin under the text; `margin_y` is then only the one above it.
    pub margin_bottom: u32,
    pub font_size: u32,
    /// In percent of the normal one
    pub line_spacing: u32,
    /// The space between words in percent of the font's, and how far of that
    /// it may be squeezed to fill a line. A little looser than KOReader's 95 and 75
    pub space_width: u32,
    pub min_space: u32,
    pub two_columns: bool,
    /// KOReader's 0 (none) to 3 (HarfBuzz). Bangla and Arabic are fully shaped whatever it says
    pub kerning: u32,
    /// The index of a gamma step for the letters' edges; 15 is none
    pub gamma: u32,
    /// 0 none, 1 the font's, 2 automatic
    pub hinting: u32,
    /// Percent of letter spacing added to justify a line
    pub word_expansion: u32,
    /// For sizes the book gives, 96 is one screen pixel for one CSS pixel
    pub dpi: u32,
    pub book_styles: bool,
    /// The fonts that come in the book. When off their files are not read, except in a book whose
    /// text is unreadable without them, see `Document::book_fonts_forced`. Off by default, as some
    /// Bangla books bring a font that puts vowel signs in the wrong place
    pub book_fonts: bool,
    /// CSS weight of normal text: 400, or heavier or lighter as KOReader does
    pub font_weight: u32,
    pub align: Align,
    /// English only, and only with `Setup::hyphenation_folder`
    pub hyphenation: bool,
    /// Greys, 0 is black
    pub paper: u8,
    pub ink: u8,
    /// Pictures in 16 greys with a pattern, for e-ink
    pub dither: bool,
}

/// How the text of paragraphs is set
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    /// As the book has it
    #[default]
    Book,
    /// Against the left edge, the right one in right to left text
    Left,
    Justified,
}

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
