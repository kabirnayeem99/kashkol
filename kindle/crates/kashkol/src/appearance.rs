//! How a book's pages look: the settings for its language, turned into what the
//! engine takes. Sizes are kept in the settings' own numbers and are turned
//! into pixels by the screen's density.

use kashkol_engine::{Align, PageStyle};
use reading_data::Appearance;
use reading_data::{Alignment, AppSettings, Margins, Spacing, TextAlignment};

/// The languages that each have an appearance of their own.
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

/// The steps of the weight control, in KOReader's numbers: 0 is normal, and
/// each 1 is a hundred of CSS weight.
pub const WEIGHTS: [f32; 7] = [-1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 3.0];

/// The "Bold" steps of the settings, 1 to 5, as weights.
const BOLD: [f32; 5] = [0.0, 0.5, 1.0, 2.0, 3.0];

/// KOReader's contrast steps: the engine's gamma index and what it is called.
pub const GAMMAS: [(u32, &str); 8] = [
    (10, "0.8"),
    (15, "1.0"),
    (25, "1.45"),
    (30, "1.9"),
    (36, "2.5"),
    (43, "4"),
    (49, "8"),
    (56, "15"),
];

/// Small, medium and large word spacing: the width of a space and how far it
/// may be narrowed, both in percent. Medium is how pages have always looked.
pub const WORD_SPACINGS: [(u32, u32); 3] = [(75, 50), (100, 80), (120, 90)];

/// None, some and more letter spacing to justify a line, in percent.
pub const EXPANSIONS: [u32; 3] = [0, 5, 15];

/// The status line under the page, which is part of the bottom margin.
const STRIP: u32 = 56;

/// What one control of the sheet sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Size(f32),
    Weight(f32),
    /// Percent
    Spacing(u32),
    /// Left and right, in pixels at 300 ppi, like the two below
    Side(u32),
    Top(u32),
    Bottom(u32),
    SameMargins(bool),
    Kerning(u32),
    Gamma(u32),
    Hinting(u32),
    /// An index into [`WORD_SPACINGS`]
    WordSpacing(u32),
    /// An index into [`EXPANSIONS`]
    Expansion(u32),
}

impl Value {
    /// Within what the engine and KOReader take.
    pub fn clamped(self) -> Value {
        match self {
            Value::Size(v) => Value::Size(v.clamp(12.0, 255.0)),
            Value::Weight(v) => Value::Weight(v.clamp(-3.0, 5.5)),
            Value::Spacing(v) => Value::Spacing(v.clamp(50, 200)),
            Value::Side(v) => Value::Side(v.min(260)),
            Value::Top(v) => Value::Top(v.min(260)),
            Value::Bottom(v) => Value::Bottom(v.clamp(STRIP, 260)),
            Value::Kerning(v) => Value::Kerning(v.min(3)),
            Value::Gamma(v) => Value::Gamma(v.min(56)),
            Value::Hinting(v) => Value::Hinting(v.min(2)),
            Value::WordSpacing(v) => Value::WordSpacing(v.min(2)),
            Value::Expansion(v) => Value::Expansion(v.min(2)),
            same @ Value::SameMargins(_) => same,
        }
    }

    /// The name in the settings, the name KOReader has for it, and the number.
    fn names(self) -> (&'static str, &'static str, f32) {
        let n = |v: u32| v as f32;
        match self {
            Value::Size(v) => ("size", "copt_font_size", v),
            Value::Weight(v) => ("weight", "copt_font_base_weight", v),
            Value::Spacing(v) => ("line", "copt_line_spacing", n(v)),
            Value::Side(v) => ("side", "copt_h_page_margins", n(v)),
            Value::Top(v) => ("top", "copt_t_page_margin", n(v)),
            Value::Bottom(v) => ("bottom", "copt_b_page_margin", n(v)),
            Value::SameMargins(v) => ("same", "copt_sync_t_b_page_margins", n(v.into())),
            Value::Kerning(v) => ("kerning", "copt_font_kerning", n(v)),
            Value::Gamma(v) => ("gamma", "copt_font_gamma", n(v)),
            Value::Hinting(v) => ("hinting", "copt_font_hinting", n(v)),
            Value::WordSpacing(v) => ("words", "copt_word_spacing", n(v)),
            Value::Expansion(v) => ("expansion", "copt_word_expansion", n(v)),
        }
    }

    /// Keeps it as this book's own.
    pub fn save_to_book(self, book: &mut Appearance) {
        let value = self.clamped();
        let (_, koreader, number) = value.names();
        let number = f64::from(number);
        match value {
            Value::Size(_) => book.font_size = Some(number),
            Value::Weight(_) => book.font_weight = Some(number),
            Value::Spacing(_) => book.line_spacing = Some(number),
            Value::Side(_) => book.side_margins = Some((number, number)),
            Value::Top(_) => book.top_margin = Some(number),
            Value::Bottom(_) => book.bottom_margin = Some(number),
            Value::SameMargins(on) => book.same_margins = Some(on),
            Value::Kerning(_) => book.kerning = Some(number),
            Value::Gamma(_) => book.gamma = Some(number),
            Value::Hinting(_) => book.hinting = Some(number),
            Value::WordSpacing(i) => {
                let (width, least) = WORD_SPACINGS[i as usize];
                book.word_spacing = Some((width.into(), least.into()));
            }
            Value::Expansion(i) => {
                book.word_expansion = Some(EXPANSIONS[i as usize].into());
            }
        }
        if !book.exact.iter().any(|n| n == koreader) {
            book.exact.push(koreader.into());
        }
    }

    /// Keeps it as the default for every book in `language`.
    pub fn save_as_default(self, settings: &mut AppSettings, language: Language) {
        let value = self.clamped();
        let (name, _, number) = value.names();
        let mut kept = Some(number);
        // What the older settings can say is said by them
        match value {
            Value::Size(size) if SIZES.contains(&(size as u32)) && size.fract() == 0.0 => {
                let face = face(settings, language);
                set_face(
                    settings,
                    language,
                    Face {
                        size: size as u32,
                        ..face
                    },
                );
                kept = None;
            }
            Value::Spacing(percent) => {
                if let Some(&step) = SPACINGS.iter().find(|&&s| spacing_percent(s) == percent) {
                    set_spacing(settings, language, step);
                    kept = None;
                }
            }
            _ => {}
        }
        let text = options_text(settings, language);
        let mut words: Vec<String> = text
            .split_whitespace()
            .filter(|word| word.split_once('=').is_none_or(|(n, _)| n != name))
            .map(Into::into)
            .collect();
        words.extend(kept.map(|number| format!("{name}={number}")));
        *match language {
            Language::English => &mut settings.english_text,
            Language::Bangla => &mut settings.bangla_text,
            Language::Urdu => &mut settings.urdu_text,
        } = words.join(" ");
    }
}

fn options_text(settings: &AppSettings, language: Language) -> &str {
    match language {
        Language::English => &settings.english_text,
        Language::Bangla => &settings.bangla_text,
        Language::Urdu => &settings.urdu_text,
    }
}

/// One of a language's finer defaults.
fn option(settings: &AppSettings, language: Language, name: &str) -> Option<f32> {
    options_text(settings, language)
        .split_whitespace()
        .filter_map(|word| word.split_once('='))
        .find(|(n, _)| *n == name)
        .and_then(|(_, v)| v.parse().ok())
        .filter(|v: &f32| v.is_finite())
}

/// The nearest of the `steps` to a number another program may have left.
fn nearest<T: Copy>(steps: &[T], value: f64, of: impl Fn(T) -> f64) -> T {
    let far = |step: T| (of(step) - value).abs();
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

/// The appearance of one book: its own choices where it has them, else the
/// settings for its language.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedAppearance {
    pub font: String,
    /// In halves.
    pub size: f32,
    /// Line spacing in percent.
    pub spacing: u32,
    /// Margins in pixels at 300 ppi; the bottom one with the status line.
    pub side: u32,
    pub top: u32,
    pub bottom: u32,
    pub same_margins: bool,
    /// One of [`WEIGHTS`] or a quarter between them.
    pub weight: f32,
    pub kerning: u32,
    /// The engine's gamma index.
    pub gamma: u32,
    pub hinting: u32,
    /// An index into [`WORD_SPACINGS`].
    pub word_spacing: u32,
    /// An index into [`EXPANSIONS`].
    pub expansion: u32,
    pub align: Alignment,
    /// The engine hyphenates English only.
    pub hyphenation: bool,
    /// The publisher's style sheet is followed.
    pub styles: bool,
    /// The fonts inside the book are used, which needs the style sheet.
    pub book_fonts: bool,
}

/// Bangla and Urdu need full shaping, and letter spacing would break the
/// joins of their letters.
pub fn shaped(language: Language) -> bool {
    language != Language::English
}

pub fn choice(settings: &AppSettings, language: Language, book: &Appearance) -> ResolvedAppearance {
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
    let exact = |name: &str| book.exact.iter().any(|n| n == name);
    let own = |name: &str, value: Option<f64>| value.filter(|_| exact(name));
    let default = |name: &str| option(settings, language, name);
    let number = |name: &str, koreader: &str, value: Option<f64>, or: u32| {
        own(koreader, value)
            .map(|v| v.round().max(0.0) as u32)
            .or_else(|| default(name).map(|v| v.round().max(0.0) as u32))
            .unwrap_or(or)
    };
    // Another program's sizes are whole.
    let size = book
        .font_size
        .map(|size| {
            if exact("copt_font_size") {
                (size * 2.0).round() / 2.0
            } else {
                size.round().clamp(SIZES[0].into(), SIZES[11].into())
            }
        })
        .map(|size| size as f32)
        .or_else(|| default("size"))
        .unwrap_or(face.size as f32);
    // KOReader keeps a book's weight as hundreds over normal.
    let weight = book
        .font_weight
        .map(|over| {
            if exact("copt_font_base_weight") {
                over as f32
            } else {
                nearest(&BOLD, over, f64::from)
            }
        })
        .or_else(|| default("weight"))
        .unwrap_or_else(|| BOLD[(settings.boldness.clamp(1, 5) - 1) as usize]);
    let line = book
        .line_spacing
        .map(|percent| {
            if exact("copt_line_spacing") {
                percent.round() as u32
            } else {
                let step = nearest(&SPACINGS, percent, |s| spacing_percent(s).into());
                spacing_percent(step)
            }
        })
        .or_else(|| default("line").map(|v| v as u32))
        .unwrap_or_else(|| spacing_percent(spacing(settings, language)));
    let side = book
        .side_margins
        .map(|(left, _)| {
            if exact("copt_h_page_margins") {
                left.round() as u32
            } else {
                let step = nearest(&MARGINS, left, |m| margin_width(m).into());
                margin_width(step)
            }
        })
        .or_else(|| default("side").map(|v| v as u32))
        .unwrap_or_else(|| margin_width(settings.margins));
    let top = number("top", "copt_t_page_margin", book.top_margin, 60);
    let same_margins = book
        .same_margins
        .filter(|_| exact("copt_sync_t_b_page_margins"))
        .or_else(|| default("same").map(|v| v != 0.0))
        .unwrap_or(true);
    let bottom = if same_margins {
        top.max(STRIP)
    } else {
        number("bottom", "copt_b_page_margin", book.bottom_margin, 60)
    };
    let full = shaped(language);
    ResolvedAppearance {
        font,
        size: size.clamp(12.0, 255.0),
        spacing: line.clamp(50, 200),
        side: side.min(260),
        top: top.min(260),
        bottom: bottom.clamp(STRIP, 260),
        same_margins,
        weight: weight.clamp(-3.0, 5.5),
        kerning: if full {
            3
        } else {
            number("kerning", "copt_font_kerning", book.kerning, 3).min(3)
        },
        gamma: number("gamma", "copt_font_gamma", book.gamma, 15).min(56),
        hinting: number("hinting", "copt_font_hinting", book.hinting, 2).min(2),
        word_spacing: own("copt_word_spacing", book.word_spacing.map(|w| w.0))
            .map(|width| {
                nearest(&[0, 1, 2], width, |i: u32| {
                    WORD_SPACINGS[i as usize].0.into()
                })
            })
            .or_else(|| default("words").map(|v| v as u32))
            .unwrap_or(1)
            .min(2),
        expansion: if full {
            0
        } else {
            own("copt_word_expansion", book.word_expansion)
                .map(|percent| nearest(&[0, 1, 2], percent, |i: u32| EXPANSIONS[i as usize].into()))
                .or_else(|| default("expansion").map(|v| v as u32))
                .unwrap_or(0)
                .min(2)
        },
        align: book.alignment.unwrap_or(match settings.alignment {
            TextAlignment::Justified => Alignment::Justified,
            TextAlignment::Left => Alignment::Left,
        }),
        hyphenation: book.hyphenation.unwrap_or(settings.hyphenation),
        styles,
        book_fonts: styles && book.publisher_fonts.unwrap_or(settings.book_fonts),
    }
}

impl ResolvedAppearance {
    /// The engine's size in pixels at 300 ppi, where 28 is 40.
    pub fn pixels(size: f32, percent: u32) -> u32 {
        ((size * percent as f32 * 10.0 + 350.0) / 700.0) as u32
    }
}

/// Makes `chosen` the defaults of `language`.
pub fn keep_as_defaults(
    settings: &mut AppSettings,
    language: Language,
    chosen: &ResolvedAppearance,
) {
    let face = face(settings, language);
    set_face(
        settings,
        language,
        Face {
            font: chosen.font.clone(),
            ..face
        },
    );
    settings.alignment = match chosen.align {
        Alignment::Justified => TextAlignment::Justified,
        Alignment::Left => TextAlignment::Left,
    };
    if language == Language::English {
        settings.hyphenation = chosen.hyphenation;
    }
    let step = BOLD.iter().position(|&w| w == chosen.weight);
    settings.boldness = step.map_or(1, |i| i as u32 + 1);
    settings.margins = nearest(&MARGINS, chosen.side.into(), |m| margin_width(m).into());
    let values = [
        Value::Size(chosen.size),
        Value::Weight(chosen.weight),
        Value::Spacing(chosen.spacing),
        Value::Side(chosen.side),
        Value::Top(chosen.top),
        Value::Bottom(chosen.bottom),
        Value::SameMargins(chosen.same_margins),
        Value::Kerning(chosen.kerning),
        Value::Gamma(chosen.gamma),
        Value::Hinting(chosen.hinting),
        Value::WordSpacing(chosen.word_spacing),
        Value::Expansion(chosen.expansion),
    ];
    for value in values {
        value.save_as_default(settings, language);
    }
}

/// The engine's page style for a book: `base` gives the page's size and what the
/// settings have no say in.
pub fn page_style(
    settings: &AppSettings,
    language: Language,
    book: &Appearance,
    base: &PageStyle,
    dpi: u32,
) -> PageStyle {
    let chosen = choice(settings, language, book);
    // Given for 300 ppi.
    let scale = |v: u32| (v * dpi + 150) / 300;
    let percent = face(settings, language).scale;
    let (space_width, min_space) = WORD_SPACINGS[chosen.word_spacing as usize];
    PageStyle {
        font: chosen.font,
        margin_x: scale(chosen.side),
        margin_y: scale(chosen.top),
        // The strip of the status line lies under the page and takes the
        // place of nearly all of the bottom margin. With the line switched
        // off, the space below is about the one above.
        margin_bottom: scale(chosen.bottom - STRIP),
        font_size: scale(ResolvedAppearance::pixels(chosen.size, percent)),
        line_spacing: chosen.spacing,
        font_weight: (400.0 + chosen.weight * 100.0).round() as u32,
        kerning: chosen.kerning,
        gamma: chosen.gamma,
        hinting: chosen.hinting,
        space_width,
        min_space,
        word_expansion: EXPANSIONS[chosen.expansion as usize],
        align: match chosen.align {
            Alignment::Justified => Align::Justified,
            Alignment::Left => Align::Left,
        },
        hyphenation: chosen.hyphenation,
        book_styles: chosen.styles,
        book_fonts: chosen.book_fonts,
        // Black on white also at night: the frame inverts what goes to the display.
        paper: 255,
        ink: 0,
        ..base.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(s: &AppSettings, language: Language, book: &Appearance, dpi: u32) -> PageStyle {
        page_style(s, language, book, &PageStyle::default(), dpi)
    }

    #[test]
    fn each_language_has_its_own_look() {
        let mut s = AppSettings::default();
        let none = Appearance::default();
        let en = style(&s, Language::of("en-GB"), &none, 300);
        assert_eq!((en.font.as_str(), en.font_size), ("Mutala", 40));
        let ur = style(&s, Language::of("urd"), &none, 300);
        assert_eq!((ur.font.as_str(), ur.font_size), ("Noto Nastaliq Urdu", 56));
        let mut bangla = face(&s, Language::Bangla);
        bangla.size = 36;
        set_face(&mut s, Language::of("bn"), bangla);
        set_spacing(&mut s, Language::Bangla, Spacing::Loose);
        let bn = style(&s, Language::Bangla, &none, 300);
        assert_eq!((bn.font_size, bn.line_spacing), (51, 115));
        let en = style(&s, Language::English, &none, 300);
        assert_eq!((en.font_size, en.line_spacing), (40, 100));
        assert_eq!(style(&s, Language::English, &none, 150).font_size, 20);
    }

    #[test]
    fn boldness_alignment_and_hyphenation_reach_the_engine() {
        let mut s = AppSettings::default();
        let none = Appearance::default();
        let plain = style(&s, Language::English, &none, 300);
        assert_eq!((plain.font_weight, plain.align), (400, Align::Justified));
        assert!(plain.hyphenation);
        s.boldness = 4;
        s.alignment = TextAlignment::Left;
        s.hyphenation = false;
        let changed = style(&s, Language::English, &none, 300);
        assert_eq!((changed.font_weight, changed.align), (600, Align::Left));
        assert!(!changed.hyphenation);
        let own = Appearance {
            font_weight: Some(0.5),
            alignment: Some(Alignment::Justified),
            hyphenation: Some(true),
            ..Appearance::default()
        };
        let book = style(&s, Language::English, &own, 300);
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
            let book = Appearance {
                font_face: Some(old.into()),
                ..Appearance::default()
            };
            let urdu = choice(&AppSettings::default(), Language::Urdu, &book);
            assert_eq!(urdu.font, "Mutala", "{old}");
        }
    }

    #[test]
    fn a_books_own_choices_come_before_the_settings() {
        let s = AppSettings::default();
        let book = Appearance {
            font_face: Some("A font Kashkol does not have".into()),
            font_size: Some(36.0),
            line_spacing: Some(112.0),
            side_margins: Some((10.0, 10.0)),
            ..Appearance::default()
        };
        let chosen = choice(&s, Language::English, &book);
        assert_eq!(chosen.font, "Mutala");
        assert_eq!((chosen.size, chosen.spacing, chosen.side), (36.0, 115, 40));
    }

    #[test]
    fn the_book_decides_about_its_fonts_before_the_settings() {
        let mut s = AppSettings::default();
        let fonts = |s: &AppSettings, publisher_fonts| {
            let book = Appearance {
                publisher_fonts,
                ..Appearance::default()
            };
            style(s, Language::English, &book, 167).book_fonts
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

    #[test]
    fn what_another_program_left_in_a_book_does_not_change_its_pages() {
        let s = AppSettings::default();
        // KOReader writes all of these into every book it opens
        let imported = Appearance {
            kerning: Some(1.0),
            gamma: Some(30.0),
            hinting: Some(0.0),
            word_spacing: Some((95.0, 75.0)),
            word_expansion: Some(15.0),
            top_margin: Some(15.0),
            bottom_margin: Some(15.0),
            same_margins: Some(false),
            ..Appearance::default()
        };
        let plain = style(&s, Language::English, &Appearance::default(), 300);
        assert_eq!(style(&s, Language::English, &imported, 300), plain);
        assert_eq!(
            (
                plain.kerning,
                plain.gamma,
                plain.hinting,
                plain.word_expansion
            ),
            (3, 15, 2, 0)
        );
        assert_eq!((plain.margin_y, plain.margin_bottom), (60, 4));
    }

    #[test]
    fn what_the_sheet_sets_reaches_the_engine_from_a_book_and_from_the_defaults() {
        let values = [
            Value::Size(28.5),
            Value::Weight(0.25),
            Value::Spacing(103),
            Value::Side(72),
            Value::Top(80),
            Value::Bottom(90),
            Value::SameMargins(false),
            Value::Kerning(1),
            Value::Gamma(30),
            Value::Hinting(0),
            Value::WordSpacing(0),
            Value::Expansion(1),
        ];
        let mut book = Appearance::default();
        let mut s = AppSettings::default();
        for value in values {
            value.save_to_book(&mut book);
            value.save_as_default(&mut s, Language::English);
        }
        let own = style(&AppSettings::default(), Language::English, &book, 300);
        let default = style(&s, Language::English, &Appearance::default(), 300);
        assert_eq!(own, default);
        assert_eq!(
            (own.font_size, own.font_weight, own.line_spacing),
            (41, 425, 103)
        );
        assert_eq!(
            (own.margin_x, own.margin_y, own.margin_bottom),
            (72, 80, 34)
        );
        assert_eq!((own.kerning, own.gamma, own.hinting), (1, 30, 0));
        assert_eq!(
            (own.space_width, own.min_space, own.word_expansion),
            (75, 50, 5)
        );
        // Bangla is always shaped in full and never letter spaced
        let bangla = style(&AppSettings::default(), Language::Bangla, &book, 300);
        assert_eq!((bangla.kerning, bangla.word_expansion), (3, 0));
        // A whole step of size is the older setting's again
        Value::Size(30.0).save_as_default(&mut s, Language::English);
        assert_eq!(s.english_size, 30);
        assert!(!s.english_text.contains("size="));
        let chosen = choice(&s, Language::English, &Appearance::default());
        let mut saved = AppSettings::default();
        keep_as_defaults(&mut saved, Language::English, &chosen);
        assert_eq!(
            choice(&saved, Language::English, &Appearance::default()),
            chosen
        );
    }
}
