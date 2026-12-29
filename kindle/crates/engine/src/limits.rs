//! A page style as the engine is given it, each value kept within what it
//! can lay out.

use super::engine::{c, KkLook};
use super::{page_style, PageStyle};

/// Paper darker than this grey is that of night mode
const MIDDLE_GREY: u8 = 0x80;
/// Times a grey gives the colour 0xRRGGBB of it
const GREY_AS_RGB: u32 = 0x01_0101;

// The least and the most the engine is given of each value of a page style.
// Past them it lays out nothing usable
const SMALLEST_SIDE: u32 = 100;
const LARGEST_SIDE: u32 = 4_000;
/// A margin takes at most this share of its side: a third
const MARGIN_SHARE: u32 = 3;
const LINE_SPACINGS: (u32, u32) = (50, 300);
const SPACE_WIDTHS: (u32, u32) = (10, 500);
const MIN_SPACES: (u32, u32) = (25, 100);
const DPIS: (u32, u32) = (48, 600);
const FONT_WEIGHTS: (u32, u32) = (100, 950);
/// The last of crengine's gamma table
const MOST_GAMMA: u32 = 56;
const MOST_WORD_EXPANSION: u32 = 20;

impl PageStyle {
    pub(crate) fn size(&self) -> (u32, u32) {
        (
            self.width.clamp(SMALLEST_SIDE, LARGEST_SIDE),
            self.height.clamp(SMALLEST_SIDE, LARGEST_SIDE),
        )
    }

    pub(crate) fn with<T>(&self, f: impl FnOnce(&KkLook) -> T) -> T {
        let int = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
        let (font, fallback) = (c(&self.font), c(&self.fallback_fonts.join("|")));
        let dark = self.paper < MIDDLE_GREY;
        let color = |grey: u8| u32::from(if dark { !grey } else { grey }) * GREY_AS_RGB;
        f(&KkLook {
            font: font.as_ptr(),
            fallback_fonts: fallback.as_ptr(),
            width: int(self.size().0),
            height: int(self.size().1),
            margin_x: int(self.margin_x.min(self.width / MARGIN_SHARE)),
            margin_y: int(self.margin_y.min(self.height / MARGIN_SHARE)),
            margin_bottom: int(self.margin_bottom.min(self.height / MARGIN_SHARE)),
            font_size: int(self.font_size),
            line_spacing: int(self.line_spacing.clamp(LINE_SPACINGS.0, LINE_SPACINGS.1)),
            space_width: int(self.space_width.clamp(SPACE_WIDTHS.0, SPACE_WIDTHS.1)),
            min_space: int(self.min_space.clamp(MIN_SPACES.0, MIN_SPACES.1)),
            columns: if self.two_columns { 2 } else { 1 },
            dpi: int(self.dpi.clamp(DPIS.0, DPIS.1)),
            book_styles: self.book_styles.into(),
            book_fonts: self.book_fonts.into(),
            font_weight: int(self.font_weight.clamp(FONT_WEIGHTS.0, FONT_WEIGHTS.1)),
            align: self.align as i32,
            hyphenation: self.hyphenation.into(),
            paper: color(self.paper),
            ink: color(self.ink),
            invert: dark.into(),
            kerning: int(self.kerning.min(page_style::BEST_KERNING)),
            gamma: int(self.gamma.min(MOST_GAMMA)),
            hinting: int(self.hinting.min(page_style::LIGHT_HINTING)),
            word_expansion: int(self.word_expansion.min(MOST_WORD_EXPANSION)),
        })
    }
}
