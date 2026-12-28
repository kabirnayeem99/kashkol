//! The Aa sheet: how the open book looks. The same controls, on a page of
//! their own, set the appearance of every book in one language.
//!
//! A tap shows its choice on the sheet at once. The book is laid out again only
//! when the taps have stopped for a moment, so that several make one change.

use std::any::Any;
use std::thread;
use std::time::Duration;

use kashkol_engine::PageStyle;
use reading_data::{Alignment, AppSettings, Appearance};
use ui::canvas::{BLACK, PALE, Rect as Area, WHITE};
use ui::data::Shows;
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::screens::ScreenId;
use ui::widgets::{Kind, Node, Row, ScreenSize, Tail};

use crate::appearance::{
    FONTS, Face, GAMMAS, Language, MARGINS, ResolvedAppearance, SIZES, SPACINGS, Value, WEIGHTS,
    choice, face, keep_as_defaults, margin_width, page_style, set_face, shaped, spacing_percent,
};
use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::ScreenRequest::{self, Push};
use crate::screens::nodes::{self, Build};
use crate::screens::reading::FORCED_FONTS;
use crate::screens::settings_data::shows;
use crate::screens::view_sheet;
use crate::screens::{Context, Refresh, Screen, settings};

/// How long after the last tap the book is laid out.
const PAUSE: Duration = Duration::from_millis(600);

/// The sheet's height, for 300 ppi.
const SHEET: i32 = 930;
/// The height of the tabs, and of one control under them.
const TAB_BAR: i32 = 118;
const ROW: i32 = 112;
/// Between the line under the tabs and the first control.
const GAP: i32 = 8;
/// Segmented choices: where they begin, how wide all of them are together and how high each is.
/// They keep clear of the lines above and below; the whole height of the row takes the tap.
const CHOICES_X: i32 = 368;
const CHOICES_W: i32 = 644;
const CHOICE_H: i32 = 76;

/// The taps have stopped, unless there have been more since.
struct TapsStopped(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Book,
    Defaults(Language),
}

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

/// Name, size, line spacing and margins; the last two by their steps.
const THEMES: [(&str, u32, usize, usize); 3] = [
    ("Standard", 28, 1, 1),
    ("Compact", 24, 0, 0),
    ("Large", 36, 2, 1),
];

/// A value with − and + beside it. Holding one of them goes ten steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stepper {
    FineSize,
    FineWeight,
    LineHeight,
    Side,
    Top,
    Bottom,
    Contrast,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tap {
    Back,
    Tab(Tab),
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
    StatusLine,
    OwnAppearance,
    BookFonts(Option<bool>),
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
        self.b.text(name, (60, y + 6, 300, 100), 40, false, false);
        self.names.push((self.b.area(60, y + 6, 300, 100), about));
    }

    /// The line above a group of rows that belong together.
    fn rule(&mut self, y: i32) {
        self.b.fill(60, y, 952, 4, PALE);
    }

    fn segments(&mut self, labels: &[&str], on: Option<usize>, y: i32, tap: impl Fn(usize) -> Tap) {
        // Seven choices, or four long words, need more room than their
        // row's name leaves to the others
        let letters: usize = labels.iter().map(|l| l.chars().count()).sum();
        let (from, wide) = match labels.len() {
            4 if letters > 18 => (248, 764),
            0..=4 => (CHOICES_X, CHOICES_W),
            _ => (232, 780),
        };
        let mut x = from;
        for (i, (label, each)) in labels.iter().zip(shares(labels, wide)).enumerate() {
            let kind = Kind::Segment {
                label: (*label).into(),
                selected: on == Some(i),
                first: i == 0,
                last: i + 1 == labels.len(),
            };
            let area = self.b.area(x, y + (ROW - CHOICE_H) / 2 + 1, each, CHOICE_H);
            self.b.nodes.push(Node::new(area, kind));
            self.b.taps.push((self.b.area(x, y, each, ROW), tap(i)));
            x += each;
        }
    }

    fn fonts(&mut self, chosen: &str, y: i32) {
        self.name("Font", y, ABOUT_FONT);
        let on = FONTS.iter().position(|&f| f == chosen);
        self.segments(&["Mutala", "Nastaliq"], on, y, Tap::Font);
    }

    fn size(&mut self, size: f32, y: i32) {
        self.name("Size", y, ABOUT_SIZE);
        let step = SIZES.iter().filter(|&&s| s as f32 <= size).count();
        for (x, icon, by) in [(230, &icons::MINUS, -1), (906, &icons::PLUS, 1)] {
            let area = self.b.area(x, y + 6, 106, 100);
            let kind = Kind::Icon(Icon(icon), self.b.screen.s(56));
            self.b.nodes.push(Node::new(area, kind));
            self.b.taps.push((area, Tap::Size(by)));
        }
        for i in 0..SIZES.len() {
            let x = 356 + 45 * i as i32;
            self.b.fill(x, y + 45, 37, 22, BLACK);
            if i >= step {
                self.b.fill(x + 4, y + 49, 29, 14, WHITE);
            }
        }
    }

    fn stepper(&mut self, name: &str, value: &str, stepper: Stepper, y: i32) {
        self.b.text(name, (60, y + 6, 420, 100), 40, false, false);
        self.b.text(value, (646, y + 6, 260, 100), 40, false, true);
        for (x, icon, by) in [(540, &icons::MINUS, -1), (906, &icons::PLUS, 1)] {
            let area = self.b.area(x, y + 6, 106, 100);
            let kind = Kind::Icon(Icon(icon), self.b.screen.s(56));
            self.b.nodes.push(Node::new(area, kind));
            self.b.taps.push((area, Tap::Step(stepper, by)));
        }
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
        self.b.row(row, y + 2, 60, 952, tap);
    }

    fn font_tab(&mut self, chosen: &ResolvedAppearance, y: i32) {
        self.fonts(&chosen.font, y);
        self.rule(y + ROW);
        self.size(chosen.size, y + ROW);
        let size = format!("{}", chosen.size);
        self.stepper("Fine size", &size, Stepper::FineSize, y + 2 * ROW);
        let y = y + 3 * ROW;
        self.rule(y);
        let on = WEIGHTS.iter().position(|&w| w == chosen.weight);
        let labels = ["−1", "−½", "0", "+½", "+1", "+1½", "+3"];
        self.choices("Weight", ABOUT_WEIGHT, &labels, on, y, |i| {
            Tap::Set(Value::Weight(WEIGHTS[i]))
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
            Tap::Set(Value::Spacing(spacing_percent(SPACINGS[i])))
        });
        let line = format!("{} %", chosen.spacing);
        self.stepper("Line height", &line, Stepper::LineHeight, y + ROW);
        let on = MARGINS.iter().position(|&m| margin_width(m) == chosen.side);
        let labels = ["Narrow", "Normal", "Wide"];
        let at = y + 2 * ROW;
        self.rule(at);
        self.choices("Margins", ABOUT_MARGINS, &labels, on, at, |i| {
            Tap::Set(Value::Side(margin_width(MARGINS[i])))
        });
        let side = chosen.side.to_string();
        self.stepper("Left and right", &side, Stepper::Side, y + 3 * ROW);
        let top = chosen.top.to_string();
        let mut y = y + 4 * ROW;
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
            Tap::SameMargins,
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
                Tap::Set(Value::Kerning(i as u32))
            });
            y += ROW;
        }
        let labels = ["Small", "Medium", "Large"];
        let on = Some(chosen.word_spacing as usize);
        self.choices("Word spacing", ABOUT_WORDS, &labels, on, y, |i| {
            Tap::Set(Value::WordSpacing(i as u32))
        });
        y += ROW;
        if !full {
            let labels = ["None", "Some", "More"];
            let on = Some(chosen.expansion as usize);
            self.choices("Expansion", ABOUT_EXPANSION, &labels, on, y, |i| {
                Tap::Set(Value::Expansion(i as u32))
            });
            y += ROW;
        }
        self.rule(y);
        self.names
            .push((self.b.area(60, y + 6, 300, 100), ABOUT_CONTRAST));
        let gamma = GAMMAS.iter().find(|g| g.0 == chosen.gamma);
        let gamma = gamma.map_or("", |g| g.1);
        self.stepper("Contrast", gamma, Stepper::Contrast, y);
        y += ROW;
        let labels = ["Off", "Native", "Auto"];
        let on = Some(chosen.hinting as usize);
        self.choices("Hinting", ABOUT_HINTING, &labels, on, y, |i| {
            Tap::Set(Value::Hinting(i as u32))
        });
        y += ROW;
        if book {
            self.rule(y);
            let justified = chosen.align == Alignment::Justified;
            let on = Some(usize::from(!justified));
            let labels = ["Justified", "Left"];
            self.choices("Alignment", ABOUT_ALIGNMENT, &labels, on, y, |i| {
                Tap::Alignment([Alignment::Justified, Alignment::Left][i.min(1)])
            });
            y += ROW;
            if language == Language::English {
                self.names
                    .push((self.b.area(60, y + 6, 700, 100), ABOUT_HYPHENATION));
                let on = chosen.hyphenation;
                self.switch("Hyphenation", on, y, Tap::Hyphenation);
            }
        }
    }
}

/// How wide each segment of a row is. Up to three are alike; more would
/// leave the longer words no air, so they share by their words' lengths.
fn shares(labels: &[&str], wide: i32) -> Vec<i32> {
    let count = labels.len() as i32;
    if count <= 3 {
        return vec![wide / count; labels.len()];
    }
    // A half is twice as wide as other figures
    let letters = |label: &str| {
        let halves = label.matches('½').count();
        (label.chars().count() + halves) as i32
    };
    let all: i32 = labels.iter().map(|l| letters(l)).sum();
    let least = 60;
    let spare = wide - least * count;
    labels
        .iter()
        .map(|label| least + spare * letters(label) / all)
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

struct Sheet {
    target: Target,
    tab: Tab,
    language: Language,
    /// The book's own choices; for defaults, none.
    own: Appearance,
    /// The appearance the book has for those choices, as far as this sheet knows.
    applied: Option<PageStyle>,
    /// The last wait that was started.
    wait: u32,
    screen: Retained,
    /// The book cannot be read without its own fonts.
    forced: bool,
    taps: Vec<(Area, Tap)>,
    names: Vec<(Area, &'static str)>,
    /// What a held name said, shown in place of the tabs until a tap.
    about: Option<&'static str>,
}

impl Sheet {
    fn new(target: Target, language: Language, own: Appearance) -> Sheet {
        Sheet {
            target,
            tab: Tab::Font,
            language,
            own,
            applied: None,
            wait: 0,
            screen: Retained::default(),
            forced: false,
            taps: Vec::new(),
            names: Vec::new(),
            about: None,
        }
    }

    fn build(&self, metrics: ScreenMetrics, settings: &AppSettings) -> Sheetful {
        let (shape, high) = (metrics.screen, metrics.screen.height);
        let size = ScreenSize::new(shape.width, high, shape.dpi);
        let chosen = choice(settings, self.language, &self.own);
        let book = self.target == Target::Book;
        let top = if book { high - size.s(SHEET) } else { 0 };
        let mut sheet = Sheetful {
            b: Build::new(size, top),
            names: Vec::new(),
        };
        let b = &mut sheet.b;
        let white = Area::new(0, top, shape.width, high - top);
        b.nodes.push(Node::new(white, Kind::Fill(WHITE)));
        let (tabs, bar): (&[(Tab, &str)], i32) = if book {
            b.fill(0, 0, 1072, 4, BLACK);
            (&TABS, 0)
        } else {
            let title = match self.language {
                Language::English => "English books",
                Language::Bangla => "বাংলা books",
                Language::Urdu => "\u{200e}اردو books",
            };
            let back = b.area(12, 30, 120, 110);
            b.nodes
                .push(Node::new(back, Kind::Icon(Icon(&icons::PREVP), size.s(64))));
            b.taps.push((back, Tap::Back));
            b.text(title, (150, 30, 800, 110), 56, true, false);
            (&DEFAULT_TABS, 150)
        };
        if let Some(about) = self.about {
            let area = b.area(60, bar + 8, 952, 104);
            let kind = Kind::Note {
                text: about.into(),
                centred: true,
            };
            b.nodes.push(Node::new(area, kind));
        } else {
            let each = 1000 / tabs.len() as i32;
            for (i, (tab, name)) in tabs.iter().enumerate() {
                let x = 36 + each * i as i32;
                let on = *tab == self.tab;
                b.text(name, (x, bar + 8, each, 100), 40, on, true);
                if on {
                    b.fill(x + each / 2 - 80, bar + 104, 160, 10, BLACK);
                }
                b.taps.push((b.area(x, bar, each, 114), Tap::Tab(*tab)));
            }
        }
        b.fill(0, bar + 114, 1072, 4, PALE);
        let y = bar + TAB_BAR + GAP;
        match self.tab {
            Tab::Themes => {
                let own = &self.own;
                let mine = own.font_size.is_none()
                    && own.font_weight.is_none()
                    && own.alignment.is_none()
                    && own.line_spacing.is_none()
                    && own.side_margins.is_none()
                    && own.exact.is_empty();
                b.button("My settings", mine, (60, 150, 461), Tap::MySettings);
                for (i, &(name, size, spacing, margins)) in THEMES.iter().enumerate() {
                    let on = !mine
                        && chosen.size == size as f32
                        && chosen.spacing == spacing_percent(SPACINGS[spacing])
                        && chosen.side == margin_width(MARGINS[margins]);
                    let at = (
                        60 + 491 * ((i as i32 + 1) % 2),
                        150 + 136 * ((i as i32 + 1) / 2),
                    );
                    b.button(name, on, (at.0, at.1, 461), Tap::Theme(i));
                }
                b.row(
                    Row::new("Save current settings"),
                    450,
                    60,
                    952,
                    Tap::SaveAsMine,
                );
            }
            Tab::Font => sheet.font_tab(&chosen, y),
            Tab::Layout => sheet.layout_tab(&chosen, y),
            Tab::Text => sheet.text_tab(&chosen, self.language, book, y),
            Tab::More => {
                if shows(Shows::Group(ScreenId::StatusLine)) {
                    let mut row = Row::new("Status line");
                    row.chevron = true;
                    b.row(row, 125, 60, 952, Tap::StatusLine);
                }
                let mut row = Row::new("Ignore the publisher’s style");
                row.tail = Tail::Switch(!chosen.styles);
                b.row(row, 237, 60, 952, Tap::OwnAppearance);
                b.text("Use the book’s fonts", (60, 362, 800, 70), 40, false, false);
                if self.forced {
                    // Nothing to choose: the choice is greyed out.
                    let area = b.area(60, 440, 952, 106);
                    let kind = Kind::Note {
                        text: FORCED_FONTS.into(),
                        centred: false,
                    };
                    b.nodes.push(Node::new(area, kind));
                }
                let on = match self.own.publisher_fonts {
                    None => 0,
                    Some(true) => 1,
                    Some(false) => 2,
                };
                let labels = ["Same as Settings", "On", "Off"];
                for (i, (label, x, w)) in [
                    (labels[0], 60, 520),
                    (labels[1], 580, 216),
                    (labels[2], 796, 216),
                ]
                .into_iter()
                .enumerate()
                .filter(|_| !self.forced)
                {
                    let area = b.area(x, 450, w, CHOICE_H);
                    let kind = Kind::Segment {
                        label: label.into(),
                        selected: on == i,
                        first: i == 0,
                        last: i == 2,
                    };
                    b.nodes.push(Node::new(area, kind));
                    b.taps
                        .push((area, Tap::BookFonts([None, Some(true), Some(false)][i])));
                }
                let mut row = Row::new("Reading defaults");
                row.chevron = true;
                b.row(row, 570, 60, 952, Tap::ReadingDefaults);
            }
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
    fn settle(&mut self, context: &mut Context) {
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

    /// Lays the book out as chosen. False if nothing had to change.
    fn apply(&mut self, context: &mut Context) -> bool {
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
        let chosen = choice(settings, self.language, &self.own);
        let add = |v: u32, step: i32| (v as i32 + step * by).max(0) as u32;
        let (now, next) = match stepper {
            Stepper::FineSize => {
                // Halves that give the same pixels are passed over
                let percent = face(settings, self.language).scale;
                let mut size = chosen.size;
                for _ in 0..by.abs() {
                    let from = ResolvedAppearance::pixels(size, percent);
                    while ResolvedAppearance::pixels(size, percent) == from
                        && Value::Size(size + 0.5 * by.signum() as f32).clamped()
                            == Value::Size(size + 0.5 * by.signum() as f32)
                    {
                        size += 0.5 * by.signum() as f32;
                    }
                }
                (Value::Size(chosen.size), Value::Size(size))
            }
            Stepper::FineWeight => (
                Value::Weight(chosen.weight),
                Value::Weight(chosen.weight + 0.25 * by as f32),
            ),
            Stepper::LineHeight => (
                Value::Spacing(chosen.spacing),
                Value::Spacing(add(chosen.spacing, 1)),
            ),
            Stepper::Side => (Value::Side(chosen.side), Value::Side(add(chosen.side, 2))),
            Stepper::Top => (Value::Top(chosen.top), Value::Top(add(chosen.top, 2))),
            Stepper::Bottom => (
                Value::Bottom(chosen.bottom),
                Value::Bottom(add(chosen.bottom, 2)),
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

    fn act(&mut self, tap: Tap, context: &mut Context) -> ScreenRequest {
        let language = self.language;
        let chosen = choice(&context.shared.settings, language, &self.own);
        let book = self.target == Target::Book;
        match tap {
            Tap::Back => return ScreenRequest::Back,
            Tap::Tab(tab) => self.tab = tab,
            Tap::MySettings => {
                self.own = Appearance::default();
                self.keep_own(context, true, false);
            }
            Tap::Theme(i) => {
                let (_, size, spacing, margins) = THEMES[i.min(THEMES.len() - 1)];
                let values = [
                    Value::Size(size as f32),
                    Value::Spacing(spacing_percent(SPACINGS[spacing])),
                    Value::Side(margin_width(MARGINS[margins])),
                ];
                self.change(context, &values);
            }
            Tap::SaveAsMine => {
                self.change_defaults(context, |s, _| keep_as_defaults(s, language, &chosen));
                self.own = Appearance {
                    publisher_fonts: self.own.publisher_fonts,
                    ..Appearance::default()
                };
                self.keep_own(context, true, true);
            }
            Tap::Font(i) => {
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
            Tap::Size(by) => {
                let steps = SIZES.iter().map(|&s| s as f32);
                let size = if by > 0 {
                    steps.clone().find(|&s| s > chosen.size)
                } else {
                    steps.rev().find(|&s| s < chosen.size)
                };
                let Some(size) = size else {
                    return ScreenRequest::Nothing;
                };
                self.change(context, &[Value::Size(size)]);
            }
            Tap::Set(value) => self.change(context, &[value]),
            Tap::Step(stepper, by) => {
                let Some(value) = self.stepped(&context.shared.settings, stepper, by) else {
                    return ScreenRequest::Nothing;
                };
                self.change(context, &[value]);
            }
            Tap::SameMargins => {
                // The bottom one stays where it is until it is moved
                let values = [
                    Value::SameMargins(!chosen.same_margins),
                    Value::Bottom(chosen.bottom),
                ];
                self.change(context, &values);
            }
            Tap::Alignment(align) => {
                self.own.alignment = Some(align);
                self.keep_own(context, false, false);
            }
            Tap::Hyphenation => {
                self.own.hyphenation = Some(!chosen.hyphenation);
                self.keep_own(context, false, false);
            }
            Tap::OwnAppearance => {
                self.own.publisher_styles = Some(!chosen.styles);
                self.keep_own(context, false, false);
            }
            Tap::BookFonts(choice) => {
                self.own.publisher_fonts = choice;
                self.keep_own(context, false, true);
            }
            Tap::StatusLine => return Push(settings::open_at(context, ScreenId::StatusLine)),
            Tap::ReadingDefaults => {
                return ScreenRequest::Push(settings::open_at(context, ScreenId::ReadingDefaults));
            }
        }
        self.settle(context);
        ScreenRequest::Update(Refresh::Partial)
    }
}

impl Screen for Sheet {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.screen.forget();
        self.render(canvas, context);
        // A screen above may have changed the settings.
        self.settle(context);
    }

    fn area(&self, metrics: &ScreenMetrics) -> Option<Rect> {
        let height = metrics.scale(SHEET);
        let full = metrics.screen;
        (self.target == Target::Book)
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
            self.apply(context);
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
        if let Some(&(_, Tap::Step(stepper, by))) = tap {
            return self.act(Tap::Step(stepper, 10 * by), context);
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
            Some(&TapsStopped(wait)) if wait == self.wait && self.apply(context) => {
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
    let language = Language::of(book.language());
    let own = book.record().map(|s| s.appearance()).unwrap_or_default();
    let mut sheet = Sheet::new(Target::Book, language, own);
    sheet.applied = sheet.wanted(context);
    sheet.forced = context.book.as_ref().is_some_and(|b| b.fonts_forced());
    Some(Box::new(sheet))
}

/// The appearance of every book in `language`.
pub fn defaults(language: Language) -> Box<dyn Screen> {
    Box::new(Sheet::new(
        Target::Defaults(language),
        language,
        Appearance::default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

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
                        let mut sheet = Sheet::new(target, language, Appearance::default());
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
        let mut sheet = Sheet::new(Target::Book, Language::Bangla, Appearance::default());
        sheet.tab = Tab::More;
        let choices = |sheet: &Sheet| {
            let built = sheet.build(metrics, &settings).b;
            let taps = built.taps.iter();
            taps.filter(|t| matches!(t.1, Tap::BookFonts(_))).count()
        };
        assert_eq!(choices(&sheet), 3);
        sheet.forced = true;
        assert_eq!(choices(&sheet), 0);
    }
}
