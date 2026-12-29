//! `PageStyle` and `Setup` as arguments of a program, for the second process that
//! runs `lay_out`

use crate::{Align, PageStyle, Setup};
use std::ffi::OsString;
use std::path::PathBuf;

/// The numbers of a page style on the command line, one for each field below
const NUMBERS: usize = 23;
impl PageStyle {
    /// The numbers, then the font and the fallbacks
    pub fn to_args(&self) -> Vec<OsString> {
        let numbers = [
            self.width,
            self.height,
            self.margin_x,
            self.margin_y,
            self.margin_bottom,
            self.font_size,
            self.line_spacing,
            self.space_width,
            self.min_space,
            self.two_columns.into(),
            self.dpi,
            self.book_styles.into(),
            self.book_fonts.into(),
            self.font_weight,
            self.align as u32,
            self.hyphenation.into(),
            self.paper.into(),
            self.ink.into(),
            self.dither.into(),
            self.kerning,
            self.gamma,
            self.hinting,
            self.word_expansion,
        ];
        let numbers = numbers.map(|n| n.to_string()).join(",");
        [numbers, self.font.clone()]
            .into_iter()
            .chain(self.fallback_fonts.iter().cloned())
            .map(OsString::from)
            .collect()
    }

    pub fn from_args(args: &[OsString]) -> Option<PageStyle> {
        let mut words = args.iter().map(|a| a.to_str().map(str::to_owned));
        let numbers = words
            .next()??
            .split(',')
            .map(|n| n.parse().ok())
            .collect::<Option<Vec<u32>>>()?;
        let [width, height, margin_x, margin_y, margin_bottom, font_size, line_spacing, space_width, min_space, two, dpi, styles, fonts, font_weight, align, hyphenation, paper, ink, dither, kerning, gamma, hinting, word_expansion] =
            <[u32; NUMBERS]>::try_from(numbers).ok()?;
        Some(PageStyle {
            width,
            height,
            margin_x,
            margin_y,
            margin_bottom,
            font_size,
            line_spacing,
            space_width,
            min_space,
            two_columns: two != 0,
            kerning,
            gamma,
            hinting,
            word_expansion,
            dpi,
            book_styles: styles != 0,
            book_fonts: fonts != 0,
            font_weight,
            align: match align {
                1 => Align::Left,
                2 => Align::Justified,
                _ => Align::Book,
            },
            hyphenation: hyphenation != 0,
            paper: paper.try_into().ok()?,
            ink: ink.try_into().ok()?,
            dither: dither != 0,
            font: words.next()??,
            fallback_fonts: words.collect::<Option<_>>()?,
        })
    }
}

impl Setup {
    /// The memory factor, the hyphenation folder or an empty argument, then the
    /// fonts. Not the cache: the second process has one of its own
    pub fn to_args(&self) -> Vec<OsString> {
        let hyphenation = self.hyphenation_folder.clone().unwrap_or_default();
        [self.memory_factor.to_string().into(), hyphenation.into()]
            .into_iter()
            .chain(self.fonts.iter().map(|f| f.clone().into()))
            .collect()
    }

    pub fn from_args(args: &[OsString], cache: Option<(PathBuf, u32)>) -> Option<Setup> {
        let (factor, rest) = args.split_first()?;
        let (hyphenation, fonts) = rest.split_first()?;
        Some(Setup {
            fonts: fonts.iter().map(PathBuf::from).collect(),
            cache,
            hyphenation_folder: (!hyphenation.is_empty()).then(|| hyphenation.into()),
            memory_factor: factor.to_str()?.parse().ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let style = PageStyle {
            align: Align::Justified,
            font_size: 46,
            dither: true,
            ..PageStyle::default()
        };
        assert_eq!(PageStyle::from_args(&style.to_args()), Some(style));
        let setup = Setup {
            fonts: vec!["a b.ttf".into()],
            hyphenation_folder: None,
            cache: None,
            memory_factor: 0.0,
        };
        let back = Setup::from_args(&setup.to_args(), None).unwrap();
        assert_eq!((back.fonts, back.hyphenation_folder), (setup.fonts, None));
    }
}
