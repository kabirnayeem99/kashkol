//! The page a book is laid out on when nothing else is chosen.

use super::{Align, PageStyle};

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
            width: 1072,
            height: 1448,
            margin_x: 70,
            margin_y: 70,
            margin_bottom: 70,
            font_size: 40,
            line_spacing: 100,
            space_width: 100,
            min_space: 80,
            two_columns: false,
            kerning: 3,
            gamma: 15,
            hinting: 2,
            word_expansion: 0,
            dpi: 96,
            book_styles: true,
            book_fonts: false,
            font_weight: 400,
            align: Align::Book,
            hyphenation: true,
            paper: 255,
            ink: 0,
            dither: false,
        }
    }
}
