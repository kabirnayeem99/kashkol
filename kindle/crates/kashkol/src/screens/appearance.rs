//! The Aa sheet: how the open book looks. The same controls, on a page of
//! their own, set the look of every book in one language.
//!
//! A tap shows its choice on the sheet at once. The book is laid out again only
//! when the taps have stopped for a moment, so that several make one change.

use std::any::Any;
use std::thread;
use std::time::Duration;

use kashkol_engine::Look as PageLook;
use reading_data::{Alignment, AppSettings, Look as BookLook, TextAlignment};
use ui::canvas::{BLACK, PALE, Rect as Area, WHITE};
use ui::data::Shows;
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::screens::Page;
use ui::widgets::{Kind, Look, Node, Row, Tail};

use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::reading_look::{
    Choice, FONTS, Face, Language, MARGINS, SIZES, SPACINGS, WEIGHTS, choice, face, page_look,
    set_face, set_spacing, spacing,
};
use crate::screens::nodes::{self, Build};
use crate::screens::reading::FORCED_FONTS;
use crate::screens::settings_data::shows;
use crate::screens::view_sheet;
use crate::screens::{Context, Outcome, Refresh, Screen, Shared, settings};

/// How long after the last tap the book is laid out.
const PAUSE: Duration = Duration::from_millis(600);

/// The sheet's height, for 300 ppi.
const SHEET: i32 = 817;

/// The taps have stopped, unless there have been more since.
struct Settled(u32);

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
    More,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::Themes, "Themes"),
    (Tab::Font, "Font"),
    (Tab::Layout, "Layout"),
    (Tab::More, "More"),
];

/// Name, size, line spacing and margins; the last two by their steps.
const THEMES: [(&str, u32, usize, usize); 3] = [
    ("Standard", 28, 1, 1),
    ("Compact", 24, 0, 0),
    ("Large", 36, 2, 1),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tap {
    Back,
    Tab(Tab),
    MySettings,
    Theme(usize),
    SaveAsMine,
    Font(usize),
    Size(i32),
    Margins(usize),
    Spacing(usize),
    Bold(usize),
    Alignment(Alignment),
    Hyphenation,
    StatusLine,
    OwnLook,
    BookFonts(Option<bool>),
    ReadingDefaults,
}

impl Build<Tap> {
    fn fonts(&mut self, chosen: &str, y: i32) {
        self.text("Font family", (60, y, 600, 60), 40, false, false);
        for (i, name) in FONTS.iter().enumerate() {
            let mut row = Row::new(name);
            row.tail = Tail::Radio(chosen == *name);
            row.rule = false;
            self.row(row, y + 60 + 110 * i as i32, 60, 952, Tap::Font(i));
        }
    }

    fn size(&mut self, size: u32, y: i32) {
        self.fill(60, y, 952, 4, PALE);
        self.text("Size", (60, y + 12, 170, 106), 40, false, false);
        let step = SIZES.iter().filter(|&&s| s <= size).count();
        for (x, icon, by) in [(230, &icons::MINUS, -1), (906, &icons::PLUS, 1)] {
            let area = self.area(x, y + 12, 106, 106);
            self.nodes
                .push(Node::new(area, Kind::Icon(Icon(icon), self.look.s(56))));
            self.taps.push((area, Tap::Size(by)));
        }
        for i in 0..SIZES.len() {
            let x = 356 + 45 * i as i32;
            self.fill(x, y + 54, 37, 22, BLACK);
            if i >= step {
                self.fill(x + 4, y + 58, 29, 14, WHITE);
            }
        }
    }

    fn bold(&mut self, weight: u32, y: i32) {
        self.fill(60, y, 952, 4, PALE);
        self.text("Bold", (60, y + 18, 230, 106), 40, false, false);
        let on = WEIGHTS.iter().position(|&w| w == weight);
        self.segments(&["1", "2", "3", "4", "5"], on, 300, y + 18, 142);
        self.choose(5, Tap::Bold);
    }

    /// Alignment, and for English books hyphenation, which the engine does
    /// for no other language.
    fn lines(&mut self, chosen: &Choice, y: i32, english: bool) {
        self.fill(60, y, 952, 4, PALE);
        self.text("Alignment", (60, y + 18, 230, 106), 40, false, false);
        let justified = chosen.align == Alignment::Justified;
        let on = Some(usize::from(!justified));
        self.segments(&["Justified", "Left"], on, 300, y + 18, 356);
        self.choose(2, |i| {
            Tap::Alignment([Alignment::Justified, Alignment::Left][i.min(1)])
        });
        if english {
            let mut row = Row::new("Hyphenation");
            row.tail = Tail::Switch(chosen.hyphenation);
            self.row(row, y + 140, 60, 952, Tap::Hyphenation);
        }
    }

    fn margins_and_spacing(&mut self, chosen: &Choice, y: i32, margins: bool) {
        let mut y = y;
        if margins {
            self.fill(60, y, 952, 4, PALE);
            self.text("Margins", (60, y + 18, 230, 106), 40, false, false);
            let on = MARGINS.iter().position(|&m| m == chosen.margins);
            self.segments(&["Narrow", "Normal", "Wide"], on, 300, y + 18, 236);
            self.choose(3, Tap::Margins);
            y += 140;
        }
        self.fill(60, y, 952, 4, PALE);
        self.text("Spacing", (60, y + 18, 230, 106), 40, false, false);
        let on = SPACINGS.iter().position(|&s| s == chosen.spacing);
        self.segments(&["Tight", "Normal", "Loose", "Wider"], on, 300, y + 18, 178);
        self.choose(4, Tap::Spacing);
    }
}

struct Sheet {
    target: Target,
    tab: Tab,
    language: Language,
    /// The book's own choices; for defaults, none.
    own: BookLook,
    /// The look the book has for those choices, as far as this sheet knows.
    applied: Option<PageLook>,
    /// The last wait that was started.
    wait: u32,
    screen: Retained,
    /// The book cannot be read without its own fonts.
    forced: bool,
    taps: Vec<(Area, Tap)>,
}

impl Sheet {
    fn new(target: Target, language: Language, own: BookLook) -> Sheet {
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
        }
    }

    fn build(&self, layout: Layout, settings: &AppSettings) -> Build<Tap> {
        let key = layout.key;
        let look = Look::new(key.width, key.height, key.dpi);
        let chosen = choice(settings, self.language, &self.own);
        let book = self.target == Target::Book;
        let top = if book { key.height - look.s(SHEET) } else { 0 };
        let mut b = Build::new(look, top);
        let white = Area::new(0, top, key.width, key.height - top);
        b.nodes.push(Node::new(white, Kind::Fill(WHITE)));
        if !book {
            let title = match self.language {
                Language::English => "English books",
                Language::Bangla => "বাংলা books",
                Language::Urdu => "\u{200e}اردو books",
            };
            let back = b.area(12, 30, 120, 110);
            b.nodes
                .push(Node::new(back, Kind::Icon(Icon(&icons::PREVP), look.s(64))));
            b.taps.push((back, Tap::Back));
            b.text(title, (150, 30, 800, 110), 56, true, false);
            b.fonts(&chosen.font, 180);
            b.size(chosen.size, 480);
            b.margins_and_spacing(&chosen, 615, false);
            return b;
        }
        b.fill(0, 0, 1072, 4, BLACK);
        for (i, (tab, name)) in TABS.iter().enumerate() {
            let x = 36 + 250 * i as i32;
            let on = *tab == self.tab;
            b.text(name, (x, 8, 250, 100), 40, on, true);
            if on {
                b.fill(x + 40, 104, 170, 10, BLACK);
            }
            b.taps.push((b.area(x, 0, 250, 114), Tap::Tab(*tab)));
        }
        b.fill(0, 114, 1072, 4, PALE);
        match self.tab {
            Tab::Themes => {
                let own = &self.own;
                let mine = own.font_size.is_none()
                    && own.font_weight.is_none()
                    && own.alignment.is_none()
                    && own.line_spacing.is_none()
                    && own.side_margins.is_none();
                b.button("My settings", mine, (60, 150, 461), Tap::MySettings);
                for (i, &(name, size, spacing, margins)) in THEMES.iter().enumerate() {
                    let on = !mine
                        && chosen.size == size
                        && chosen.spacing == SPACINGS[spacing]
                        && chosen.margins == MARGINS[margins];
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
            Tab::Font => {
                b.fonts(&chosen.font, 140);
                b.size(chosen.size, 430);
                b.bold(chosen.weight, 560);
            }
            Tab::Layout => {
                b.margins_and_spacing(&chosen, 140, true);
                b.lines(&chosen, 420, self.language == Language::English);
            }
            Tab::More => {
                if shows(Shows::Group(Page::StatusLine)) {
                    let mut row = Row::new("Status line");
                    row.chevron = true;
                    b.row(row, 125, 60, 952, Tap::StatusLine);
                }
                let mut row = Row::new("Ignore the publisher’s style");
                row.tail = Tail::Switch(!chosen.styles);
                b.row(row, 237, 60, 952, Tap::OwnLook);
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
                    let area = b.area(x, 440, w, 106);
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
        b
    }

    fn render(&mut self, canvas: &mut Canvas, layout: Layout, shared: &mut Shared) -> Vec<Rect> {
        let built = self.build(layout, &shared.settings);
        self.taps = built.taps;
        nodes::render(&mut self.screen, canvas, shared, built.look, built.nodes)
    }

    /// The look the open book should have now.
    fn wanted(&self, context: &mut Context) -> Option<PageLook> {
        let book = context.book.as_ref()?;
        Some(page_look(
            &context.shared.settings,
            self.language,
            &self.own,
            book.look(),
            context.layout.key.dpi as u32,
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
            post.send(Settled(wait));
        });
    }

    /// Lays the book out as chosen. False if nothing had to change.
    fn apply(&mut self, context: &mut Context) -> bool {
        let wanted = self.wanted(context);
        if wanted == self.applied {
            return false;
        }
        let (Some(look), Some(book)) = (wanted, context.book.as_mut()) else {
            return false;
        };
        let done = book.set_look(look.clone());
        self.forced = book.fonts_forced();
        // One that cannot be had is not tried at every tap.
        self.applied = Some(look);
        done
    }

    /// Keeps the book's own choices with the book.
    fn keep_own(&self, context: &mut Context, reset: bool, fonts: bool) {
        let Some(sidecar) = context.book.as_mut().and_then(|b| b.sidecar()) else {
            return;
        };
        if reset {
            sidecar.reset_look();
        }
        sidecar.set_look(&self.own);
        if fonts {
            sidecar.use_publisher_fonts(self.own.publisher_fonts);
        }
    }

    /// Changes the settings for this language and has them written.
    fn change_defaults(&self, context: &mut Context, change: impl FnOnce(&mut AppSettings, Face)) {
        let face = face(&context.shared.settings, self.language);
        change(&mut context.shared.settings, face);
        context.shared.save_settings();
    }

    fn act(&mut self, tap: Tap, context: &mut Context) -> Outcome {
        let language = self.language;
        let chosen = choice(&context.shared.settings, language, &self.own);
        let book = self.target == Target::Book;
        match tap {
            Tap::Back => return Outcome::Back,
            Tap::Tab(tab) => self.tab = tab,
            Tap::MySettings => {
                self.own = BookLook::default();
                self.keep_own(context, true, false);
            }
            Tap::Theme(i) => {
                let (_, size, spacing, margins) = THEMES[i.min(THEMES.len() - 1)];
                self.own.font_size = Some(size.into());
                self.own.line_spacing = Some(percent(SPACINGS[spacing]));
                self.own.side_margins = Some(sides(MARGINS[margins]));
                self.keep_own(context, false, false);
            }
            Tap::SaveAsMine => {
                self.change_defaults(context, |s, face| {
                    let face = Face {
                        font: chosen.font.clone(),
                        size: chosen.size,
                        ..face
                    };
                    set_face(s, language, face);
                    set_spacing(s, language, chosen.spacing);
                    s.margins = chosen.margins;
                    let step = WEIGHTS.iter().position(|&w| w == chosen.weight);
                    s.boldness = step.map_or(1, |i| i as u32 + 1);
                    s.alignment = match chosen.align {
                        Alignment::Justified => TextAlignment::Justified,
                        Alignment::Left => TextAlignment::Left,
                    };
                    if language == Language::English {
                        s.hyphenation = chosen.hyphenation;
                    }
                });
                self.own.font_weight = None;
                self.own.alignment = None;
                self.own.hyphenation = None;
                self.own.font_face = None;
                self.own.font_size = None;
                self.own.line_spacing = None;
                self.own.side_margins = None;
                self.own.publisher_styles = None;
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
                let now = SIZES.iter().filter(|&&s| s <= chosen.size).count() as i32 - 1;
                let size = SIZES[(now + by).clamp(0, SIZES.len() as i32 - 1) as usize];
                if size == chosen.size {
                    return Outcome::Nothing;
                }
                if book {
                    self.own.font_size = Some(size.into());
                    self.keep_own(context, false, false);
                } else {
                    self.change_defaults(context, |s, face| {
                        set_face(s, language, Face { size, ..face });
                    });
                }
            }
            Tap::Margins(i) => {
                let margins = MARGINS[i.min(MARGINS.len() - 1)];
                self.own.side_margins = Some(sides(margins));
                self.keep_own(context, false, false);
            }
            Tap::Spacing(i) => {
                let step = SPACINGS[i.min(SPACINGS.len() - 1)];
                if book {
                    self.own.line_spacing = Some(percent(step));
                    self.keep_own(context, false, false);
                } else if step != spacing(&context.shared.settings, language) {
                    self.change_defaults(context, |s, _| set_spacing(s, language, step));
                }
            }
            Tap::Bold(i) => {
                let weight = WEIGHTS[i.min(WEIGHTS.len() - 1)];
                self.own.font_weight = Some((f64::from(weight) - 400.0) / 100.0);
                self.keep_own(context, false, false);
            }
            Tap::Alignment(align) => {
                self.own.alignment = Some(align);
                self.keep_own(context, false, false);
            }
            Tap::Hyphenation => {
                self.own.hyphenation = Some(!chosen.hyphenation);
                self.keep_own(context, false, false);
            }
            Tap::OwnLook => {
                self.own.publisher_styles = Some(!chosen.styles);
                self.keep_own(context, false, false);
            }
            Tap::BookFonts(choice) => {
                self.own.publisher_fonts = choice;
                self.keep_own(context, false, true);
            }
            Tap::StatusLine => return Outcome::Push(settings::open_at(context, Page::StatusLine)),
            Tap::ReadingDefaults => {
                return Outcome::Push(settings::open_at(context, Page::ReadingDefaults));
            }
        }
        self.settle(context);
        Outcome::Update(Refresh::Partial)
    }
}

/// A step of spacing as the book keeps it.
fn percent(step: reading_data::Spacing) -> f64 {
    crate::reading_look::spacing_percent(step).into()
}

/// A step of margins as the book keeps them, left and right.
fn sides(step: reading_data::Margins) -> (f64, f64) {
    let width = f64::from(crate::reading_look::margin_width(step));
    (width, width)
}

impl Screen for Sheet {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.screen.forget();
        self.render(canvas, context.layout, context.shared);
        // A screen above may have changed the settings.
        self.settle(context);
    }

    fn area(&self, layout: &Layout) -> Option<Rect> {
        let height = layout.scale(SHEET);
        (self.target == Target::Book)
            .then(|| Rect::new(0, layout.key.height - height, layout.key.width, height))
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context.layout, context.shared)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if let Some(area) = self.area(&context.layout)
            && y < area.y
        {
            // Closing does not wait.
            self.apply(context);
            return Outcome::Back;
        }
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        match tap {
            Some(&(_, tap)) => self.act(tap, context),
            None => Outcome::Nothing,
        }
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> Outcome {
        match event.downcast_ref() {
            Some(&Settled(wait)) if wait == self.wait && self.apply(context) => {
                Outcome::Redraw(Refresh::Page)
            }
            _ => Outcome::Nothing,
        }
    }

    fn release(&mut self) {
        self.screen.forget();
    }
}

/// The sheet over the open book.
pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    let book = context.book.as_mut()?;
    if let Some(view) = book.fixed_view() {
        return Some(view_sheet::open(view));
    }
    let language = Language::of(book.language());
    let own = book.sidecar().map(|s| s.look()).unwrap_or_default();
    let mut sheet = Sheet::new(Target::Book, language, own);
    sheet.applied = sheet.wanted(context);
    sheet.forced = context.book.as_ref().is_some_and(|b| b.fonts_forced());
    Some(Box::new(sheet))
}

/// The look of every book in `language`.
pub fn defaults(language: Language) -> Box<dyn Screen> {
    Box::new(Sheet::new(
        Target::Defaults(language),
        language,
        BookLook::default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_that_needs_its_fonts_has_no_choice_of_them() {
        let layout = Layout::compute(crate::layout::Key::PW4);
        let settings = AppSettings::default();
        let mut sheet = Sheet::new(Target::Book, Language::Bangla, BookLook::default());
        sheet.tab = Tab::More;
        let choices = |sheet: &Sheet| {
            let built = sheet.build(layout, &settings);
            let taps = built.taps.iter();
            taps.filter(|t| matches!(t.1, Tap::BookFonts(_))).count()
        };
        assert_eq!(choices(&sheet), 3);
        sheet.forced = true;
        assert_eq!(choices(&sheet), 0);
    }
}
