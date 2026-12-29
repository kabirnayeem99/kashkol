//! The Aa sheet: how the open book looks. The same controls, on a page of
//! their own, set the appearance of every book in one language.
//!
//! A tap shows its choice on the sheet at once. The book is laid out again only
//! when the taps have stopped for a moment, so that several make one change.

use std::any::Any;

use reading_data::{Alignment, AppSettings, Appearance};
use ui::canvas::{BLACK, PALE, Rect as Area, WHITE};
use ui::data::Shows;
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::parts::Lead;
use ui::screens::ScreenId;
use ui::size::{self, height, icon, line, space, text};
use ui::widgets::{Row, ScreenSize, Tail};

use crate::appearance_choices::{Choices, Pick, Stepper, THEMES, TapsStopped, Target};
use crate::canvas::{Canvas, Rect};
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::reader::appearance::{
    FONTS, GAMMAS, Language, MARGINS, ResolvedAppearance, SIZES, SPACINGS, Value, WEIGHTS,
    margin_width, shaped, spacing_percent,
};
use crate::screens::ScreenRequest::{self, Push};
use crate::screens::nodes::{self, Build};
use crate::screens::reading::FORCED_FONTS;
use crate::screens::settings_data::shows;
use crate::screens::view_sheet;
use crate::screens::{Context, Screen, settings};

/// Holding a stepper goes this many steps.
const HELD: i32 = 10;
/// The sheet's height, for 300 ppi.
const SHEET: i32 = 930;
/// From the top of the tabs to the line's end, and one control under them.
const TAB_BAR: i32 = 118;
const ROW: i32 = 112;
/// A name, a value or a sign in its row: from the row's top, and a name's width.
const NAME_DOWN: i32 = 6;
const NAME_WIDE: i32 = 300;
const LONG_NAME_WIDE: i32 = 420;
/// Segmented choices: where they begin, how wide all of them are together and
/// how high each is. They keep clear of the lines above and below; the whole
/// height of the row takes the tap.
const CHOICES: (i32, i32) = (368, 644);
const CHOICE_H: i32 = 76;
/// Where and how wide they are with more to show: four long words, which have
/// more letters than this, or many choices.
const LONG_WORDS: usize = 18;
/// Up to this many choices keep the usual width.
const USUAL_CHOICES: usize = 4;
/// Up to this many segments are alike wide, and the least one is wide when
/// they are not.
const ALIKE: i32 = 3;
const LEAST_SEGMENT: i32 = 60;
const WIDE_CHOICES: (i32, i32) = (248, 764);
const MANY_CHOICES: (i32, i32) = (232, 780);
/// The minus and plus of the size and of a stepper, and a stepper's value.
const SIZE_SIGNS: [i32; 2] = [230, 906];
const STEPPER_SIGNS: [i32; 2] = [540, 906];
const VALUE: (i32, i32) = (646, 260);
/// The size's little squares: the first, how far apart, and each box.
const PIP_X: i32 = 356;
const PIP_STEP: i32 = 45;
const PIP: (i32, i32, i32) = (45, 37, 22);
/// The themes: two buttons a line, this far apart.
const THEMES_TOP: i32 = 150;
const THEME_LINE: i32 = 136;
const BUTTON_WIDE: i32 = 461;
const BUTTON_APART: i32 = 491;
const SAVE_ROW: i32 = 450;
/// The rows of the More tab.
const STATUS_ROW: i32 = 125;
const STYLE_ROW: i32 = 237;
const FONTS_WORDS: (i32, i32) = (362, 70);
const FORCED_WORDS: i32 = 440;
const FONT_CHOICES: i32 = 431;
const SAME_WIDE: i32 = 520;
const SWITCH_WIDE: i32 = 216;
const DEFAULTS_ROW: i32 = 570;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Themes,
    Font,
    Layout,
    Text,
    More,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::Themes, "Themes"),
    (Tab::Font, "Font"),
    (Tab::Layout, "Layout"),
    (Tab::Text, "Text"),
    (Tab::More, "More"),
];

/// The tabs of a language's defaults.
const DEFAULT_TABS: [(Tab, &str); 3] = [
    (Tab::Font, "Font"),
    (Tab::Layout, "Layout"),
    (Tab::Text, "Text"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tap {
    Back,
    Tab(Tab),
    Pick(Pick),
    StatusLine,
    ReadingDefaults,
}

const ABOUT_FONT: &str = "The typeface of the book’s text.";
const ABOUT_SIZE: &str = "How large the letters are; Fine size moves by half a step.";
const ABOUT_WEIGHT: &str = "How thick the strokes of the letters are.";
const ABOUT_SPACING: &str = "The room between one line and the next.";
const ABOUT_MARGINS: &str = "The white space around the text, in the screen’s pixels.";
const ABOUT_KERNING: &str = "How pairs of letters are fitted; Best also joins them.";
const ABOUT_WORDS: &str = "How wide the space between two words is.";
const ABOUT_EXPANSION: &str = "Spreads letters a little, to close gaps in justified lines.";
const ABOUT_CONTRAST: &str = "How light or heavy the soft edges of the letters are drawn.";
const ABOUT_HINTING: &str = "How the outlines of letters are fitted to the pixels.";
const ABOUT_ALIGNMENT: &str = "Whether lines reach both margins or only the left one.";
const ABOUT_HYPHENATION: &str = "Breaks long words at the end of a line.";

/// A sheet being put together: its pieces, and the names that explain themselves when held.
struct Sheetful {
    b: Build<Tap>,
    names: Vec<(Area, &'static str)>,
}

impl Sheetful {
    fn name(&mut self, name: &str, y: i32, about: &'static str) {
        self.label(name, y, NAME_WIDE);
        self.explains(y, NAME_WIDE, about);
    }

    fn label(&mut self, name: &str, y: i32, wide: i32) {
        let area = (size::MARGIN, y + NAME_DOWN, wide, height::TOUCH);
        self.b.text(name, area, text::BODY, false, false);
    }

    /// Holding this much of a row says what it means.
    fn explains(&mut self, y: i32, wide: i32, about: &'static str) {
        let area = self
            .b
            .area(size::MARGIN, y + NAME_DOWN, wide, height::TOUCH);
        self.names.push((area, about));
    }

    /// The line above a group of rows that belong together.
    fn rule(&mut self, y: i32) {
        self.b.fill(size::MARGIN, y, size::INSIDE, line::RULE, PALE);
    }

    fn segments(&mut self, labels: &[&str], on: Option<usize>, y: i32, tap: impl Fn(usize) -> Tap) {
        // Seven choices, or four long words, need more room than their
        // row's name leaves to the others
        let letters: usize = labels.iter().map(|l| l.chars().count()).sum();
        let (from, wide) = match labels.len() {
            USUAL_CHOICES if letters > LONG_WORDS => WIDE_CHOICES,
            0..=USUAL_CHOICES => CHOICES,
            _ => MANY_CHOICES,
        };
        let each: Vec<_> = (labels.iter().copied()).zip(shares(labels, wide)).collect();
        self.b.choices((from, y), (ROW, CHOICE_H), &each, on, tap);
    }

    /// Minus and plus at `places`.
    fn signs(&mut self, places: [i32; 2], y: i32, tap: impl Fn(i32) -> Tap) {
        for (x, sign, by) in [(places[0], &icons::MINUS, -1), (places[1], &icons::PLUS, 1)] {
            let area = (x, y + NAME_DOWN, height::TOUCH, height::TOUCH);
            self.b.icon_button(Icon(sign), area, icon::CONTROL, tap(by));
        }
    }

    fn fonts(&mut self, chosen: &str, y: i32) {
        self.name("Font", y, ABOUT_FONT);
        let on = FONTS.iter().position(|&f| f == chosen);
        let tap = |i| Tap::Pick(Pick::Font(i));
        self.segments(&["Mutala", "Nastaliq"], on, y, tap);
    }

    fn size(&mut self, size: f32, y: i32) {
        self.name("Size", y, ABOUT_SIZE);
        let step = SIZES.iter().filter(|&&s| s as f32 <= size).count();
        self.signs(SIZE_SIGNS, y, |by| Tap::Pick(Pick::Size(by)));
        let (down, wide, high) = PIP;
        let edge = line::RULE;
        for i in 0..SIZES.len() {
            let x = PIP_X + PIP_STEP * i as i32;
            self.b.fill(x, y + down, wide, high, BLACK);
            if i >= step {
                let (w, h) = (wide - 2 * edge, high - 2 * edge);
                self.b.fill(x + edge, y + down + edge, w, h, WHITE);
            }
        }
    }

    fn stepper(&mut self, name: &str, value: &str, stepper: Stepper, y: i32) {
        self.label(name, y, LONG_NAME_WIDE);
        let area = (VALUE.0, y + NAME_DOWN, VALUE.1, height::TOUCH);
        self.b.text(value, area, text::BODY, false, true);
        self.signs(STEPPER_SIGNS, y, |by| Tap::Pick(Pick::Step(stepper, by)));
    }

    fn choices(
        &mut self,
        name: &str,
        about: &'static str,
        labels: &[&str],
        on: Option<usize>,
        y: i32,
        tap: impl Fn(usize) -> Tap,
    ) {
        self.name(name, y, about);
        self.segments(labels, on, y, tap);
    }

    fn switch(&mut self, name: &str, on: bool, y: i32, tap: Tap) {
        let mut row = Row::new(name);
        row.tail = Tail::Switch(on);
        row.rule = false;
        self.b.list_row(row, y + line::THIN, Some(tap));
    }

    fn font_tab(&mut self, chosen: &ResolvedAppearance, y: i32) {
        self.fonts(&chosen.font, y);
        self.rule(y + ROW);
        self.size(chosen.size, y + ROW);
        let size = format!("{}", chosen.size);
        let y = y + 2 * ROW;
        self.stepper("Fine size", &size, Stepper::FineSize, y);
        let y = y + ROW;
        self.rule(y);
        let on = WEIGHTS.iter().position(|&w| w == chosen.weight);
        let labels = ["−1", "−½", "0", "+½", "+1", "+1½", "+3"];
        self.choices("Weight", ABOUT_WEIGHT, &labels, on, y, |i| {
            Tap::Pick(Pick::Set(Value::Weight(WEIGHTS[i])))
        });
        let weight = signed(chosen.weight);
        self.stepper("Fine weight", &weight, Stepper::FineWeight, y + ROW);
    }

    fn layout_tab(&mut self, chosen: &ResolvedAppearance, y: i32) {
        let on = SPACINGS
            .iter()
            .position(|&s| spacing_percent(s) == chosen.spacing);
        let labels = ["Tight", "Normal", "Loose", "Wider"];
        self.choices("Spacing", ABOUT_SPACING, &labels, on, y, |i| {
            Tap::Pick(Pick::Set(Value::Spacing(spacing_percent(SPACINGS[i]))))
        });
        let line = format!("{} %", chosen.spacing);
        let y = y + ROW;
        self.stepper("Line height", &line, Stepper::LineHeight, y);
        let on = MARGINS.iter().position(|&m| margin_width(m) == chosen.side);
        let labels = ["Narrow", "Normal", "Wide"];
        let at = y + ROW;
        self.rule(at);
        self.choices("Margins", ABOUT_MARGINS, &labels, on, at, |i| {
            Tap::Pick(Pick::Set(Value::Side(margin_width(MARGINS[i]))))
        });
        let side = chosen.side.to_string();
        let y = at + ROW;
        self.stepper("Left and right", &side, Stepper::Side, y);
        let top = chosen.top.to_string();
        let mut y = y + ROW;
        if chosen.same_margins {
            self.stepper("Top and bottom", &top, Stepper::Top, y);
        } else {
            self.stepper("Top", &top, Stepper::Top, y);
            y += ROW;
            let bottom = chosen.bottom.to_string();
            self.stepper("Bottom", &bottom, Stepper::Bottom, y);
        }
        self.switch(
            "Same top and bottom",
            chosen.same_margins,
            y + ROW,
            Tap::Pick(Pick::SameMargins),
        );
    }

    /// The rest of KOReader's options. Bangla and Urdu are always fully
    /// shaped and never letter spaced, so they are not asked about that. A
    /// language's defaults have no alignment or hyphenation of their own.
    fn text_tab(&mut self, chosen: &ResolvedAppearance, language: Language, book: bool, y: i32) {
        let mut y = y;
        let full = shaped(language);
        if !full {
            let labels = ["Off", "Fast", "Good", "Best"];
            let on = Some(chosen.kerning as usize);
            self.choices("Kerning", ABOUT_KERNING, &labels, on, y, |i| {
                Tap::Pick(Pick::Set(Value::Kerning(i as u32)))
            });
            y += ROW;
        }
        let labels = ["Small", "Medium", "Large"];
        let on = Some(chosen.word_spacing as usize);
        self.choices("Word spacing", ABOUT_WORDS, &labels, on, y, |i| {
            Tap::Pick(Pick::Set(Value::WordSpacing(i as u32)))
        });
        y += ROW;
        if !full {
            let labels = ["None", "Some", "More"];
            let on = Some(chosen.expansion as usize);
            self.choices("Expansion", ABOUT_EXPANSION, &labels, on, y, |i| {
                Tap::Pick(Pick::Set(Value::Expansion(i as u32)))
            });
            y += ROW;
        }
        self.rule(y);
        self.explains(y, NAME_WIDE, ABOUT_CONTRAST);
        let gamma = GAMMAS.iter().find(|g| g.0 == chosen.gamma);
        let gamma = gamma.map_or("", |g| g.1);
        self.stepper("Contrast", gamma, Stepper::Contrast, y);
        y += ROW;
        let labels = ["Off", "Native", "Auto"];
        let on = Some(chosen.hinting as usize);
        self.choices("Hinting", ABOUT_HINTING, &labels, on, y, |i| {
            Tap::Pick(Pick::Set(Value::Hinting(i as u32)))
        });
        y += ROW;
        if book {
            self.rule(y);
            let justified = chosen.align == Alignment::Justified;
            let on = Some(usize::from(!justified));
            let labels = ["Justified", "Left"];
            self.choices("Alignment", ABOUT_ALIGNMENT, &labels, on, y, |i| {
                Tap::Pick(Pick::Alignment(
                    [Alignment::Justified, Alignment::Left][i.min(1)],
                ))
            });
            y += ROW;
            if language == Language::English {
                // A switch's name has most of its row.
                self.explains(y, size::INSIDE - LONG_NAME_WIDE, ABOUT_HYPHENATION);
                let on = chosen.hyphenation;
                self.switch("Hyphenation", on, y, Tap::Pick(Pick::Hyphenation));
            }
        }
    }
}

/// How wide each segment of a row is. Up to three are alike; more would
/// leave the longer words no air, so they share by their words' lengths.
fn shares(labels: &[&str], wide: i32) -> Vec<i32> {
    let count = labels.len() as i32;
    if count <= ALIKE {
        return vec![wide / count; labels.len()];
    }
    // A half is twice as wide as other figures
    let letters = |label: &str| {
        let halves = label.matches('½').count();
        (label.chars().count() + halves) as i32
    };
    let all: i32 = labels.iter().map(|l| letters(l)).sum();
    let spare = wide - LEAST_SEGMENT * count;
    labels
        .iter()
        .map(|label| LEAST_SEGMENT + spare * letters(label) / all)
        .collect()
}

/// A weight as KOReader writes it.
fn signed(weight: f32) -> String {
    if weight > 0.0 {
        format!("+{weight}")
    } else {
        format!("{weight}").replace('-', "−")
    }
}

/// The rest: the status line, the publisher's say and the way to the defaults.
fn more_tab(b: &mut Build<Tap>, chosen: &ResolvedAppearance, choices: &Choices) {
    if shows(Shows::Group(ScreenId::StatusLine)) {
        let mut row = Row::new("Status line");
        row.chevron = true;
        b.list_row(row, STATUS_ROW, Some(Tap::StatusLine));
    }
    let mut row = Row::new("Ignore the publisher’s style");
    row.tail = Tail::Switch(!chosen.styles);
    b.list_row(row, STYLE_ROW, Some(Tap::Pick(Pick::OwnAppearance)));
    let words = (size::MARGIN, FONTS_WORDS.0, size::INSIDE, FONTS_WORDS.1);
    b.text("Use the book’s fonts", words, text::BODY, false, false);
    if choices.forced {
        // Nothing to choose: the choice is greyed out.
        let area = (size::MARGIN, FORCED_WORDS, size::INSIDE, height::TOUCH);
        b.note(FORCED_FONTS, area, false);
    } else {
        let on = match choices.own.publisher_fonts {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        };
        let each = [
            ("Same as Settings", SAME_WIDE),
            ("On", SWITCH_WIDE),
            ("Off", SWITCH_WIDE),
        ];
        let at = (size::MARGIN, FONT_CHOICES);
        b.choices(at, (ROW, CHOICE_H), &each, Some(on), |i| {
            Tap::Pick(Pick::BookFonts([None, Some(true), Some(false)][i]))
        });
    }
    let mut row = Row::new("Reading defaults");
    row.chevron = true;
    b.list_row(row, DEFAULTS_ROW, Some(Tap::ReadingDefaults));
}

struct Sheet {
    tab: Tab,
    choices: Choices,
    screen: Retained,
    taps: Vec<(Area, Tap)>,
    names: Vec<(Area, &'static str)>,
    /// What a held name said, shown in place of the tabs until a tap.
    about: Option<&'static str>,
}

impl Sheet {
    fn new(choices: Choices) -> Sheet {
        Sheet {
            tab: Tab::Font,
            choices,
            screen: Retained::default(),
            taps: Vec::new(),
            names: Vec::new(),
            about: None,
        }
    }

    fn build(&self, metrics: ScreenMetrics, settings: &AppSettings) -> Sheetful {
        let shape = metrics.screen;
        let size = ScreenSize::new(shape.width, shape.height, shape.dpi);
        let chosen = self.choices.resolved(settings);
        let language = self.choices.language;
        let book = self.choices.target == Target::Book;
        let mut sheet = Sheetful {
            b: if book {
                Build::sheet(size, SHEET)
            } else {
                Build::page(size)
            },
            names: Vec::new(),
        };
        let b = &mut sheet.b;
        let (tabs, bar): (&[(Tab, &str)], i32) = if book {
            (&TABS, 0)
        } else {
            let title = match language {
                Language::English => "English books",
                Language::Bangla => "বাংলা books",
                Language::Urdu => "\u{200e}اردو books",
            };
            b.title_bar(title, Lead::Back(Tap::Back));
            (&DEFAULT_TABS, height::TITLE_BAR)
        };
        if let Some(about) = self.about {
            let area = (size::MARGIN, bar + space::XS, size::INSIDE, height::TOUCH);
            b.note(about, area, true);
            let under = bar + TAB_BAR - line::RULE;
            b.fill(0, under, size::PAGE, line::RULE, PALE);
        } else {
            let names: Vec<_> = tabs.iter().map(|t| (t.1, None)).collect();
            let on = tabs.iter().position(|t| t.0 == self.tab);
            b.tabs(&names, on.unwrap_or(0), bar, |i| Tap::Tab(tabs[i].0));
        }
        let y = bar + TAB_BAR + space::XS;
        match self.tab {
            Tab::Themes => {
                let mine = self.choices.is_mine();
                let mine_at = (size::MARGIN, THEMES_TOP, BUTTON_WIDE);
                b.button("My settings", mine, mine_at, Tap::Pick(Pick::MySettings));
                for (i, &(name, ..)) in THEMES.iter().enumerate() {
                    let on = self.choices.theme_is(i, &chosen);
                    let place = i as i32 + 1;
                    let at = (
                        size::MARGIN + BUTTON_APART * (place % 2),
                        THEMES_TOP + THEME_LINE * (place / 2),
                        BUTTON_WIDE,
                    );
                    b.button(name, on, at, Tap::Pick(Pick::Theme(i)));
                }
                let row = Row::new("Save current settings");
                b.list_row(row, SAVE_ROW, Some(Tap::Pick(Pick::SaveAsMine)));
            }
            Tab::Font => sheet.font_tab(&chosen, y),
            Tab::Layout => sheet.layout_tab(&chosen, y),
            Tab::Text => sheet.text_tab(&chosen, language, book, y),
            Tab::More => more_tab(b, &chosen, &self.choices),
        }
        sheet
    }

    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let built = self.build(context.metrics, &context.shared.settings);
        self.names = built.names;
        let b = built.b;
        self.taps = b.taps;
        nodes::render(&mut self.screen, canvas, context.fonts, b.screen, b.nodes)
    }

    fn act(&mut self, tap: Tap, context: &mut Context) -> ScreenRequest {
        match tap {
            Tap::Back => return ScreenRequest::Back,
            Tap::Tab(tab) => self.tab = tab,
            Tap::Pick(pick) => {
                if !self.choices.pick(pick, context) {
                    return ScreenRequest::Nothing;
                }
            }
            Tap::StatusLine => return Push(settings::open_at(context, ScreenId::StatusLine)),
            Tap::ReadingDefaults => {
                return ScreenRequest::Push(settings::open_at(context, ScreenId::ReadingDefaults));
            }
        }
        self.choices.settle(context);
        ScreenRequest::Update(Refresh::Partial)
    }
}

impl Screen for Sheet {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.screen.forget();
        self.render(canvas, context);
        // A screen above may have changed the settings.
        self.choices.settle(context);
    }

    fn area(&self, metrics: &ScreenMetrics) -> Option<Rect> {
        let height = metrics.scale(SHEET);
        let full = metrics.screen;
        (self.choices.target == Target::Book)
            .then(|| Rect::new(0, full.height - height, full.width, height))
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if let Some(area) = self.area(&context.metrics)
            && y < area.y
        {
            // Closing does not wait.
            self.choices.apply(context);
            return ScreenRequest::Back;
        }
        if self.about.take().is_some() {
            return ScreenRequest::Update(Refresh::Partial);
        }
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        match tap {
            Some(&(_, tap)) => self.act(tap, context),
            None => ScreenRequest::Nothing,
        }
    }

    /// Ten steps of a stepper, or what a name means.
    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        if let Some(&(_, Tap::Pick(Pick::Step(stepper, by)))) = tap {
            return self.act(Tap::Pick(Pick::Step(stepper, HELD * by)), context);
        }
        let name = self.names.iter().find(|(area, _)| area.contains(x, y));
        let Some(&(_, about)) = name else {
            return ScreenRequest::Nothing;
        };
        self.about = Some(about);
        ScreenRequest::Update(Refresh::Partial)
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        match event.downcast_ref() {
            Some(&TapsStopped(wait)) if self.choices.stopped(wait, context) => {
                ScreenRequest::Redraw(Refresh::Page)
            }
            _ => ScreenRequest::Nothing,
        }
    }

    fn free_memory(&mut self) {
        self.screen.forget();
    }
}

/// The sheet over the open book.
pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    let book = context.book.as_mut()?;
    if let Some(view) = book.page_fit() {
        return Some(view_sheet::open(view));
    }
    Some(Box::new(Sheet::new(Choices::of_open_book(context)?)))
}

/// The appearance of every book in `language`.
pub fn defaults(language: Language) -> Box<dyn Screen> {
    Box::new(Sheet::new(Choices::new(
        Target::Defaults(language),
        language,
        Appearance::default(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::widgets::Kind;

    #[test]
    fn every_segments_word_has_air_on_both_sides() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let mut fonts = ui::text::Fonts::open(&folder).unwrap();
        let settings = AppSettings::default();
        let mut measured = 0;
        for (width, height, dpi) in [(600, 800, 167), (758, 1024, 212), (1072, 1448, 300)] {
            let metrics = ScreenMetrics::compute(crate::layout::ScreenShape {
                width,
                height,
                dpi,
                rotation: 3,
            });
            for language in [Language::English, Language::Bangla, Language::Urdu] {
                for target in [Target::Book, Target::Defaults(language)] {
                    for (tab, _) in TABS {
                        let choices = Choices::new(target, language, Appearance::default());
                        let mut sheet = Sheet::new(choices);
                        sheet.tab = tab;
                        let built = sheet.build(metrics, &settings).b;
                        for node in &built.nodes {
                            let Kind::Segment { label, .. } = &node.kind else {
                                continue;
                            };
                            let mut style = built.screen.text(38);
                            style.weight = ui::text::Weight::Bold;
                            let word = fonts.single(label, style).width.ceil() as i32;
                            let air = (node.area.w - word) / 2;
                            // 20 free, inside the frame
                            assert!(air >= built.screen.s(24), "{label}: {air} px at {dpi} ppi");
                            measured += 1;
                        }
                    }
                }
            }
        }
        assert!(measured > 300, "{measured}");
    }

    #[test]
    fn a_book_that_needs_its_fonts_has_no_choice_of_them() {
        let metrics = ScreenMetrics::compute(crate::layout::ScreenShape::PW4);
        let settings = AppSettings::default();
        let mut sheet = Sheet::new(Choices::new(
            Target::Book,
            Language::Bangla,
            Appearance::default(),
        ));
        sheet.tab = Tab::More;
        let choices = |sheet: &Sheet| {
            let built = sheet.build(metrics, &settings).b;
            let taps = built.taps.iter();
            taps.filter(|t| matches!(t.1, Tap::Pick(Pick::BookFonts(_))))
                .count()
        };
        assert_eq!(choices(&sheet), 3);
        sheet.choices.forced = true;
        assert_eq!(choices(&sheet), 0);
    }
}
