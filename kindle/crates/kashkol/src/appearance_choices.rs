//! What a tap on the Aa sheet or on a language's reading defaults changes,
//! where the change is kept, and when the open book is laid out again.

use std::thread;
use std::time::Duration;

use kashkol_engine::PageStyle;
use reading_data::{Alignment, AppSettings, Appearance};

use crate::reader::appearance::{
    BookLanguage, FONTS, Face, GAMMAS, Language, MARGINS, ResolvedAppearance, SIZES, SPACINGS,
    Value, choice, face, keep_as_defaults, margin_width, page_style, set_face, spacing_percent,
};
use crate::screens::Context;

/// How long after the last tap the book is laid out.
const PAUSE: Duration = Duration::from_millis(600);

/// Name, size, line spacing and margins; the last two by their steps.
pub const THEMES: [(&str, u32, usize, usize); 3] = [
    ("Standard", 28, 1, 1),
    ("Compact", 24, 0, 0),
    ("Large", 36, 2, 1),
];

/// The finest steps of size and weight, and of margins in screen pixels.
const HALF_SIZE: f32 = 0.5;
const QUARTER_WEIGHT: f32 = 0.25;
const MARGIN_STEP: u32 = 2;

/// The taps have stopped, unless there have been more since.
pub struct TapsStopped(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Book,
    Defaults(Language),
}

/// A value with minus and plus beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stepper {
    FineSize,
    FineWeight,
    LineHeight,
    Side,
    Top,
    Bottom,
    Contrast,
}

/// What can be chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    MySettings,
    Theme(usize),
    SaveAsMine,
    Font(usize),
    Size(i32),
    Set(Value),
    Step(Stepper, i32),
    Alignment(Alignment),
    Hyphenation,
    SameMargins,
    OwnAppearance,
    BookFonts(Option<bool>),
}

pub struct Choices {
    pub target: Target,
    pub language: Language,
    /// The book's own choices; for defaults, none.
    pub own: Appearance,
    /// The appearance the book has for those choices, as far as is known.
    applied: Option<PageStyle>,
    /// The last wait that was started.
    wait: u32,
    /// The book cannot be read without its own fonts.
    pub forced: bool,
}

impl Choices {
    pub fn new(target: Target, language: Language, own: Appearance) -> Choices {
        Choices {
            target,
            language,
            own,
            applied: None,
            wait: 0,
            forced: false,
        }
    }

    /// Those of the open book, whose sheet is being opened.
    pub fn of_open_book(context: &mut Context) -> Option<Choices> {
        let book = context.book.as_mut()?;
        let language = Language::of(book.language());
        let own = book.record().map(|s| s.appearance()).unwrap_or_default();
        let mut choices = Choices::new(Target::Book, language, own);
        choices.applied = choices.wanted(context);
        choices.forced = context.book.as_ref().is_some_and(|b| b.fonts_forced());
        Some(choices)
    }

    pub fn resolved(&self, settings: &AppSettings) -> ResolvedAppearance {
        choice(settings, self.language, &self.own)
    }

    /// The book has no choices of its own over the settings.
    pub fn is_mine(&self) -> bool {
        let own = &self.own;
        own.font_size.is_none()
            && own.font_weight.is_none()
            && own.alignment.is_none()
            && own.line_spacing.is_none()
            && own.side_margins.is_none()
            && own.exact.is_empty()
    }

    /// Whether `chosen` is what theme `i` sets.
    pub fn theme_is(&self, i: usize, chosen: &ResolvedAppearance) -> bool {
        let (_, size, spacing, margins) = THEMES[i];
        !self.is_mine()
            && chosen.size == size as f32
            && chosen.spacing == spacing_percent(SPACINGS[spacing])
            && chosen.side == margin_width(MARGINS[margins])
    }

    /// The page style the open book should have now.
    fn wanted(&self, context: &mut Context) -> Option<PageStyle> {
        let book = context.book.as_ref()?;
        Some(page_style(
            &context.shared.settings,
            self.language,
            &self.own,
            book.style(),
            context.metrics.screen.dpi as u32,
        ))
    }

    /// Starts the wait after which the book is laid out, if it has to be.
    pub fn settle(&mut self, context: &mut Context) {
        if self.target != Target::Book || self.wanted(context) == self.applied {
            return;
        }
        self.wait = self.wait.wrapping_add(1);
        let (wait, post) = (self.wait, context.shared.post.clone());
        thread::spawn(move || {
            thread::sleep(PAUSE);
            post.send(TapsStopped(wait));
        });
    }

    /// Whether this wait is the last one, and laying out changed the book.
    pub fn stopped(&mut self, wait: u32, context: &mut Context) -> bool {
        wait == self.wait && self.apply(context)
    }

    /// Lays the book out as chosen. False if nothing had to change.
    pub fn apply(&mut self, context: &mut Context) -> bool {
        let wanted = self.wanted(context);
        if wanted == self.applied {
            return false;
        }
        let (Some(style), Some(book)) = (wanted, context.book.as_mut()) else {
            return false;
        };
        let done = book.set_style(style.clone());
        self.forced = book.fonts_forced();
        // One that cannot be had is not tried at every tap.
        self.applied = Some(style);
        done
    }

    /// Keeps the book's own choices with the book.
    fn keep_own(&self, context: &mut Context, reset: bool, fonts: bool) {
        let Some(record) = context.book.as_mut().and_then(|b| b.record()) else {
            return;
        };
        if reset {
            record.reset_appearance();
        }
        record.set_appearance(&self.own);
        if fonts {
            record.use_publisher_fonts(self.own.publisher_fonts);
        }
    }

    /// Changes the settings for this language and has them written.
    fn change_defaults(&self, context: &mut Context, change: impl FnOnce(&mut AppSettings, Face)) {
        let face = face(&context.shared.settings, self.language);
        change(&mut context.shared.settings, face);
        context.shared.save_settings();
    }

    /// Keeps one value for the book, or for its language.
    fn change(&mut self, context: &mut Context, values: &[Value]) {
        if self.target == Target::Book {
            for value in values {
                value.save_to_book(&mut self.own);
            }
            self.keep_own(context, false, false);
        } else {
            let language = self.language;
            self.change_defaults(context, |s, _| {
                for value in values {
                    value.save_as_default(s, language);
                }
            });
        }
    }

    /// What `by` steps of a stepper come to; nothing at its end.
    fn stepped(&self, settings: &AppSettings, stepper: Stepper, by: i32) -> Option<Value> {
        let chosen = self.resolved(settings);
        let add = |v: u32, step: u32| (v as i32 + step as i32 * by).max(0) as u32;
        let (now, next) = match stepper {
            Stepper::FineSize => {
                // Halves that give the same pixels are passed over
                let percent = face(settings, self.language).scale;
                let half = HALF_SIZE * by.signum() as f32;
                let mut size = chosen.size;
                for _ in 0..by.abs() {
                    let from = ResolvedAppearance::pixels(size, percent);
                    while ResolvedAppearance::pixels(size, percent) == from
                        && Value::Size(size + half).clamped() == Value::Size(size + half)
                    {
                        size += half;
                    }
                }
                (Value::Size(chosen.size), Value::Size(size))
            }
            Stepper::FineWeight => (
                Value::Weight(chosen.weight),
                Value::Weight(chosen.weight + QUARTER_WEIGHT * by as f32),
            ),
            Stepper::LineHeight => (
                Value::Spacing(chosen.spacing),
                Value::Spacing(add(chosen.spacing, 1)),
            ),
            Stepper::Side => (
                Value::Side(chosen.side),
                Value::Side(add(chosen.side, MARGIN_STEP)),
            ),
            Stepper::Top => (
                Value::Top(chosen.top),
                Value::Top(add(chosen.top, MARGIN_STEP)),
            ),
            Stepper::Bottom => (
                Value::Bottom(chosen.bottom),
                Value::Bottom(add(chosen.bottom, MARGIN_STEP)),
            ),
            Stepper::Contrast => {
                let at = GAMMAS.iter().position(|g| g.0 == chosen.gamma).unwrap_or(1);
                let to = (at as i32 + by.signum()).clamp(0, GAMMAS.len() as i32 - 1);
                (
                    Value::Gamma(chosen.gamma),
                    Value::Gamma(GAMMAS[to as usize].0),
                )
            }
        };
        let next = next.clamped();
        (next != now).then_some(next)
    }

    /// Makes a choice. False if it changed nothing.
    pub fn pick(&mut self, pick: Pick, context: &mut Context) -> bool {
        let language = self.language;
        let chosen = self.resolved(&context.shared.settings);
        let book = self.target == Target::Book;
        match pick {
            Pick::MySettings => {
                self.own = Appearance::default();
                self.keep_own(context, true, false);
            }
            Pick::Theme(i) => {
                let (_, size, spacing, margins) = THEMES[i.min(THEMES.len() - 1)];
                let values = [
                    Value::Size(size as f32),
                    Value::Spacing(spacing_percent(SPACINGS[spacing])),
                    Value::Side(margin_width(MARGINS[margins])),
                ];
                self.change(context, &values);
            }
            Pick::SaveAsMine => {
                self.change_defaults(context, |s, _| keep_as_defaults(s, language, &chosen));
                self.own = Appearance {
                    publisher_fonts: self.own.publisher_fonts,
                    ..Appearance::default()
                };
                self.keep_own(context, true, true);
            }
            Pick::Font(i) => {
                let font = FONTS[i.min(FONTS.len() - 1)].to_owned();
                if book {
                    self.own.font_face = Some(font);
                    self.keep_own(context, false, false);
                } else {
                    self.change_defaults(context, |s, face| {
                        set_face(s, language, Face { font, ..face });
                    });
                }
            }
            Pick::Size(by) => {
                let steps = SIZES.iter().map(|&s| s as f32);
                let size = if by > 0 {
                    steps.clone().find(|&s| s > chosen.size)
                } else {
                    steps.rev().find(|&s| s < chosen.size)
                };
                let Some(size) = size else {
                    return false;
                };
                self.change(context, &[Value::Size(size)]);
            }
            Pick::Set(value) => self.change(context, &[value]),
            Pick::Step(stepper, by) => {
                let Some(value) = self.stepped(&context.shared.settings, stepper, by) else {
                    return false;
                };
                self.change(context, &[value]);
            }
            Pick::SameMargins => {
                // The bottom one stays where it is until it is moved
                let values = [
                    Value::SameMargins(!chosen.same_margins),
                    Value::Bottom(chosen.bottom),
                ];
                self.change(context, &values);
            }
            Pick::Alignment(align) => {
                self.own.alignment = Some(align);
                self.keep_own(context, false, false);
            }
            Pick::Hyphenation => {
                self.own.hyphenation = Some(!chosen.hyphenation);
                self.keep_own(context, false, false);
            }
            Pick::OwnAppearance => {
                self.own.publisher_styles = Some(!chosen.styles);
                self.keep_own(context, false, false);
            }
            Pick::BookFonts(fonts) => {
                self.own.publisher_fonts = fonts;
                self.keep_own(context, false, true);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stepper_stops_at_its_end_and_a_theme_is_seen() {
        let settings = AppSettings::default();
        let mut choices = Choices::new(Target::Book, Language::English, Appearance::default());
        assert!(choices.is_mine());
        assert!(!choices.theme_is(0, &choices.resolved(&settings)));
        // Far past either end, a step still comes to a value that changes
        // something, and from there to nothing.
        let far = choices.stepped(&settings, Stepper::Contrast, 1).unwrap();
        assert!(matches!(far, Value::Gamma(_)));
        let (_, size, spacing, margins) = THEMES[2];
        for value in [
            Value::Size(size as f32),
            Value::Spacing(spacing_percent(SPACINGS[spacing])),
            Value::Side(margin_width(MARGINS[margins])),
        ] {
            value.save_to_book(&mut choices.own);
        }
        assert!(choices.theme_is(2, &choices.resolved(&settings)));
    }
}
