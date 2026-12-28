//! How a book's pages look: the settings for its language, turned into what the
//! engine takes. Sizes are kept in the settings' own numbers and are turned
//! into pixels by the screen's density.

use kashkol_engine::{Align, Look};
use reading_data::Look as BookLook;
use reading_data::{Alignment, AppSettings, Margins, Spacing, TextAlignment};

/// The languages that each have a look of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Bangla,
    Urdu,
}

impl Language {
    /// From a book's language code; anything unknown reads as English.
    pub fn of(code: &str) -> Language {
        let code = code.trim().to_ascii_lowercase();
        let base = code.split(['-', '_']).next().unwrap_or_default();
        match base {
            "bn" | "ben" => Language::Bangla,
            "ur" | "urd" => Language::Urdu,
            _ => Language::English,
        }
    }
}

/// The steps of the size control.
pub const SIZES: [u32; 12] = [18, 20, 22, 24, 26, 28, 30, 33, 36, 40, 44, 50];

/// The text fonts that come with the app.
pub const FONTS: [&str; 2] = ["Mutala", "Noto Nastaliq Urdu"];

/// Older settings name the font by what it was called before, or name the font
/// it is made from.
fn family(name: &str) -> String {
    match name {
        "Literata" | "Kashkol Serif" => FONTS[0].into(),
        name => name.into(),
    }
}

/// One language's choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub font: String,
    pub size: u32,
    /// Percent; Nastaliq is small at the same size as the others.
    pub scale: u32,
}

pub fn face(settings: &AppSettings, language: Language) -> Face {
    let (font, size, scale) = match language {
        Language::English => (
            &settings.english_font,
            settings.english_size,
            settings.english_scale,
        ),
        Language::Bangla => (
            &settings.bangla_font,
            settings.bangla_size,
            settings.bangla_scale,
        ),
        Language::Urdu => (&settings.urdu_font, settings.urdu_size, settings.urdu_scale),
    };
    Face {
        font: family(font),
        size: size.clamp(SIZES[0], SIZES[11]),
        scale: scale.clamp(50, 250),
    }
}

pub fn set_face(settings: &mut AppSettings, language: Language, face: Face) {
    let (font, size, scale) = match language {
        Language::English => (
            &mut settings.english_font,
            &mut settings.english_size,
            &mut settings.english_scale,
        ),
        Language::Bangla => (
            &mut settings.bangla_font,
            &mut settings.bangla_size,
            &mut settings.bangla_scale,
        ),
        Language::Urdu => (
            &mut settings.urdu_font,
            &mut settings.urdu_size,
            &mut settings.urdu_scale,
        ),
    };
    (*font, *size, *scale) = (face.font, face.size, face.scale);
}

/// The steps of the margins and line spacing controls.
pub const MARGINS: [Margins; 3] = [Margins::Narrow, Margins::Normal, Margins::Wide];
pub const SPACINGS: [Spacing; 4] = [
    Spacing::Tight,
    Spacing::Normal,
    Spacing::Loose,
    Spacing::VeryLoose,
];

/// The side margin in pixels at 300 ppi.
pub fn margin_width(margins: Margins) -> u32 {
    match margins {
        Margins::Narrow => 40,
        Margins::Normal => 70,
        Margins::Wide => 110,
    }
}

/// The line spacing in percent of the font's own.
pub fn spacing_percent(spacing: Spacing) -> u32 {
    match spacing {
        Spacing::Tight => 90,
        Spacing::Normal => 100,
        Spacing::Loose => 115,
        Spacing::VeryLoose => 130,
    }
}

/// The CSS weights of the boldness steps, 1 to 5 in the settings.
pub const WEIGHTS: [u32; 5] = [400, 450, 500, 600, 700];

/// The step nearest to a number another program may have left.
fn nearest<T: Copy>(steps: &[T], value: f64, of: fn(T) -> u32) -> T {
    let far = |step: T| (f64::from(of(step)) - value).abs();
    let mut best = steps[0];
    for &step in steps {
        if far(step) < far(best) {
            best = step;
        }
    }
    best
}

pub fn spacing(settings: &AppSettings, language: Language) -> Spacing {
    match language {
        Language::English => settings.english_spacing,
        Language::Bangla => settings.bangla_spacing,
        Language::Urdu => settings.urdu_spacing,
    }
}

pub fn set_spacing(settings: &mut AppSettings, language: Language, spacing: Spacing) {
    *match language {
        Language::English => &mut settings.english_spacing,
        Language::Bangla => &mut settings.bangla_spacing,
        Language::Urdu => &mut settings.urdu_spacing,
    } = spacing;
}

/// How one book is to look: its own choices where it has them, else the
/// settings for its language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub font: String,
    pub size: u32,
    pub spacing: Spacing,
    pub margins: Margins,
    /// One of [`WEIGHTS`].
    pub weight: u32,
    pub align: Alignment,
    /// The engine hyphenates English only.
    pub hyphenation: bool,
    /// The publisher's style sheet is followed.
    pub styles: bool,
    /// The fonts inside the book are used, which needs the style sheet.
    pub book_fonts: bool,
}

pub fn choice(settings: &AppSettings, language: Language, book: &BookLook) -> Choice {
    let face = face(settings, language);
    let font = book
        .font_face
        .as_deref()
        .map(family)
        .filter(|name| FONTS.contains(&name.as_str()))
        .unwrap_or(face.font);
    let styles = book
        .publisher_styles
        .unwrap_or(!settings.ignore_publisher_style);
    Choice {
        font,
        size: book.font_size.map_or(face.size, |size| {
            (size.round() as u32).clamp(SIZES[0], SIZES[11])
        }),
        spacing: book.line_spacing.map_or_else(
            || spacing(settings, language),
            |percent| nearest(&SPACINGS, percent, spacing_percent),
        ),
        margins: book
            .side_margins
            .map_or(settings.margins, |m| nearest(&MARGINS, m.0, margin_width)),
        // KOReader keeps a book's weight as hundreds over normal.
        weight: book.font_weight.map_or_else(
            || WEIGHTS[(settings.boldness.clamp(1, 5) - 1) as usize],
            |over| nearest(&WEIGHTS, 400.0 + over * 100.0, |w| w),
        ),
        align: book.alignment.unwrap_or(match settings.alignment {
            TextAlignment::Justified => Alignment::Justified,
            TextAlignment::Left => Alignment::Left,
        }),
        hyphenation: book.hyphenation.unwrap_or(settings.hyphenation),
        styles,
        book_fonts: styles && book.publisher_fonts.unwrap_or(settings.book_fonts),
    }
}

/// The engine's look for a book: `base` gives the page's size and what the
/// settings have no say in.
pub fn page_look(
    settings: &AppSettings,
    language: Language,
    book: &BookLook,
    base: &Look,
    dpi: u32,
) -> Look {
    let chosen = choice(settings, language, book);
    // Given for 300 ppi.
    let scale = |v: u32| (v * dpi + 150) / 300;
    let percent = face(settings, language).scale;
    Look {
        // The strip of the status line lies under the page and takes the
        // place of nearly all of the bottom margin. With the line switched
        // off, the space below is about the one above.
        margin_bottom: scale(4),
        font: chosen.font,
        margin_x: scale(margin_width(chosen.margins)),
        margin_y: scale(60),
        // 28 is 40 px at 300 ppi.
        font_size: scale((chosen.size * percent * 10 + 350) / 700),
        line_spacing: spacing_percent(chosen.spacing),
        font_weight: chosen.weight,
        align: match chosen.align {
            Alignment::Justified => Align::Justified,
            Alignment::Left => Align::Left,
        },
        hyphenation: chosen.hyphenation,
        book_styles: chosen.styles,
        book_fonts: chosen.book_fonts,
        // Black on white also at night: the frame inverts what goes to the panel.
        paper: 255,
        ink: 0,
        ..base.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(s: &AppSettings, language: Language, book: &BookLook, dpi: u32) -> Look {
        page_look(s, language, book, &Look::default(), dpi)
    }

    #[test]
    fn each_language_has_its_own_look() {
        let mut s = AppSettings::default();
        let none = BookLook::default();
        let en = look(&s, Language::of("en-GB"), &none, 300);
        assert_eq!((en.font.as_str(), en.font_size), ("Mutala", 40));
        let ur = look(&s, Language::of("urd"), &none, 300);
        assert_eq!((ur.font.as_str(), ur.font_size), ("Noto Nastaliq Urdu", 56));
        let mut bangla = face(&s, Language::Bangla);
        bangla.size = 36;
        set_face(&mut s, Language::of("bn"), bangla);
        set_spacing(&mut s, Language::Bangla, Spacing::Loose);
        let bn = look(&s, Language::Bangla, &none, 300);
        assert_eq!((bn.font_size, bn.line_spacing), (51, 115));
        let en = look(&s, Language::English, &none, 300);
        assert_eq!((en.font_size, en.line_spacing), (40, 100));
        assert_eq!(look(&s, Language::English, &none, 150).font_size, 20);
    }

    #[test]
    fn boldness_alignment_and_hyphenation_reach_the_engine() {
        let mut s = AppSettings::default();
        let none = BookLook::default();
        let plain = look(&s, Language::English, &none, 300);
        assert_eq!((plain.font_weight, plain.align), (400, Align::Justified));
        assert!(plain.hyphenation);
        s.boldness = 4;
        s.alignment = TextAlignment::Left;
        s.hyphenation = false;
        let changed = look(&s, Language::English, &none, 300);
        assert_eq!((changed.font_weight, changed.align), (600, Align::Left));
        assert!(!changed.hyphenation);
        let own = BookLook {
            font_weight: Some(0.5),
            alignment: Some(Alignment::Justified),
            hyphenation: Some(true),
            ..BookLook::default()
        };
        let book = look(&s, Language::English, &own, 300);
        assert_eq!((book.font_weight, book.align), (450, Align::Justified));
        assert!(book.hyphenation);
    }

    #[test]
    fn the_fonts_old_names_mean_mutala_for_each_language_and_book() {
        for old in ["Kashkol Serif", "Literata"] {
            let mut s = AppSettings::default();
            (s.english_font, s.bangla_font, s.urdu_font) = (old.into(), old.into(), old.into());
            for language in [Language::English, Language::Bangla, Language::Urdu] {
                assert_eq!(face(&s, language).font, "Mutala", "{old}");
            }
            let book = BookLook {
                font_face: Some(old.into()),
                ..BookLook::default()
            };
            let urdu = choice(&AppSettings::default(), Language::Urdu, &book);
            assert_eq!(urdu.font, "Mutala", "{old}");
        }
    }

    #[test]
    fn a_books_own_choices_come_before_the_settings() {
        let s = AppSettings::default();
        let book = BookLook {
            font_face: Some("A font Kashkol does not have".into()),
            font_size: Some(36.0),
            line_spacing: Some(112.0),
            side_margins: Some((10.0, 10.0)),
            ..BookLook::default()
        };
        let chosen = choice(&s, Language::English, &book);
        assert_eq!(chosen.font, "Mutala");
        assert_eq!(
            (chosen.size, chosen.spacing, chosen.margins),
            (36, Spacing::Loose, Margins::Narrow)
        );
    }

    #[test]
    fn the_book_decides_about_its_fonts_before_the_settings() {
        let mut s = AppSettings::default();
        let fonts = |s: &AppSettings, publisher_fonts| {
            let book = BookLook {
                publisher_fonts,
                ..BookLook::default()
            };
            look(s, Language::English, &book, 167).book_fonts
        };
        assert!(fonts(&s, None));
        assert!(!fonts(&s, Some(false)));
        s.book_fonts = false;
        assert!(!fonts(&s, None));
        assert!(fonts(&s, Some(true)));
        s.book_fonts = true;
        s.ignore_publisher_style = true;
        assert!(!fonts(&s, Some(true)));
    }
}
