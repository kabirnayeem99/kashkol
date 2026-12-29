//! Searching the open book: the keyboard, the results with the words around
//! each, and on the page a bar that steps through them and leads back to where
//! the reader was.
//!
//! A short search is done before anything is shown. A long one goes through
//! the book in parts between touches, so that there are first results to see
//! and the way out stays open.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use kashkol_engine::{Document, Match};
use reading_data::{Searches, forget_searches, keep_search, searches};
use ui::canvas::{BLACK, Rect as Area};
use ui::data::{Action, Data, Key, Purpose, Value};
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::keyboard::Press;
use ui::screens::{ScreenId, State};
use ui::ui::{Reply, Ui};
use ui::widgets::{Act, Kind, Node, Row, corner};

use crate::canvas::{Canvas, Rect};
use crate::screens::inbook::{self, List};
use crate::screens::nodes::{self, Build};
use crate::screens::preparing;
use crate::screens::settings::{battery, clock_and_date, now};
use crate::screens::settings_data::KeyboardLanguages;
use crate::screens::words::overlay;
use crate::screens::{
    Context, Refresh, STATUS, Screen, ScreenName, ScreenRequest, Shared, ShownBook, draw_with_ui,
};

/// No more results than this are asked for.
const MOST: u32 = 1000;
/// Where the results start, and how high each is at least, in the design's
/// measure. Six fill the screen; a script with taller lines has fewer.
const LIST_FROM: i32 = 300;
const ROW: i32 = 190;
/// As long as one part of a long search should take, so that a touch is soon
/// answered.
const PART: Duration = Duration::from_millis(150);
/// The pages of the first part, and of the largest.
const FIRST_PART: u32 = 4;
const LARGEST_PART: u32 = 512;
/// Results enough to fill the screen.
const SCREENFUL: usize = 6;

/// What was searched for and found, and where the reader is in it.
#[derive(Clone, Default)]
pub struct Found {
    query: String,
    matches: Vec<Match>,
    /// Where each chapter starts, with its title.
    chapters: Vec<(u32, String)>,
    /// Where the reader was before searching
    from: Option<String>,
    /// The result shown on the page
    at: usize,
    /// The first result of the list
    top: usize,
    /// The bar, as last drawn
    bar: Rect,
}

/// What a tap on the bar leaves to the reading screen.
pub(super) enum Bar {
    /// Another page or nothing new to mark: draw again.
    Moved,
    Closed,
    List(Box<dyn Screen>),
}

/// The parts of the bar, in design pixels from its left end.
const PREVIOUS: (i32, i32) = (0, 120);
const COUNT: (i32, i32) = (120, 180);
const NEXT: (i32, i32) = (300, 120);
const LIST: (i32, i32) = (420, 220);
const BACK: (i32, i32) = (640, 242);
const CLOSE: (i32, i32) = (882, 118);

impl Found {
    fn page_of(document: &Document, found: &Match) -> u32 {
        document.page_of_place(&found.start).unwrap_or(found.page)
    }

    fn part(&self, context: &Context, part: (i32, i32)) -> Rect {
        let s = |v| context.metrics.scale(v);
        Rect::new(self.bar.x + s(part.0), self.bar.y, s(part.1), self.bar.h)
    }

    /// Marks the result on this page and lays the bar at the foot, or at the
    /// top if it would cover the mark.
    pub(super) fn draw(
        &mut self,
        canvas: &mut Canvas,
        context: &mut Context,
        document: &Document,
        page: u32,
    ) {
        let s = |v| context.metrics.scale(v);
        let height = context.metrics.screen.height;
        let boxes = self
            .matches
            .get(self.at)
            .map(|m| document.boxes(page, &m.start, &m.end))
            .unwrap_or_default();
        for b in &boxes {
            invert(canvas, Rect::new(b.x, b.y, b.width, b.height));
        }
        // Above the status line.
        let mut bar = Rect::new(s(36), height - s(200), s(1000), s(140));
        if boxes.iter().any(|b| b.y + b.height > bar.y) {
            bar.y = s(36);
        }
        self.bar = bar;
        let panel = Kind::Box {
            radius: s(corner::SMALL),
            border: s(4).max(1),
            ink: BLACK,
        };
        let area = |part| overlay::theirs(self.part(context, part));
        let icon = |part, shape| Node::new(area(part), Kind::Icon(Icon(shape), s(56)));
        let label = |part, label: &str| {
            let kind = Kind::Plain {
                label: label.into(),
                bold: false,
                centred: true,
            };
            Node::new(area(part), kind)
        };
        let count = Kind::Text {
            text: format!("{} of {}", self.at + 1, self.matches.len()),
            px: 36,
            bold: true,
            centred: true,
            lines: 1,
        };
        let nodes = vec![
            Node::new(overlay::theirs(bar), panel),
            icon(PREVIOUS, &icons::PREVP),
            Node::new(area(COUNT), count),
            icon(NEXT, &icons::NEXTP),
            label(LIST, "Results"),
            label(BACK, "Go back"),
            icon(CLOSE, &icons::CLOSE),
        ];
        overlay::render(canvas, context, |_| nodes);
    }

    /// A tap on the bar; `None` leaves it to the page.
    pub(super) fn tap(
        &mut self,
        book: &mut dyn ShownBook,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<Bar> {
        if !self.bar.contains(x, y) {
            return None;
        }
        let hit = |part| self.part(context, part).contains(x, y);
        let count = self.matches.len().max(1);
        let step = if hit(PREVIOUS) {
            count - 1
        } else if hit(NEXT) {
            1
        } else if hit(LIST) {
            let list = BookSearch::listing(self.clone(), context);
            return Some(Bar::List(Box::new(list)));
        } else if hit(BACK) {
            let from = self.from.as_deref();
            if let Some(page) = from.and_then(|p| book.document()?.page_of_place(p)) {
                book.go_to(page);
            }
            return Some(Bar::Closed);
        } else if hit(CLOSE) {
            return Some(Bar::Closed);
        } else {
            0
        };
        self.at = (self.at + step) % count;
        self.show(book);
        Some(Bar::Moved)
    }

    /// Turns to the result the reader is at.
    fn show(&self, book: &mut dyn ShownBook) {
        let page = self
            .matches
            .get(self.at)
            .and_then(|m| Some(Self::page_of(book.document()?, m)));
        if let Some(page) = page {
            book.go_to(page);
        }
    }

    /// A result's words, and which of them were searched for.
    fn excerpt(&self, i: usize) -> (String, std::ops::Range<usize>) {
        let found = &self.matches[i];
        let mut text = String::new();
        if !found.before.trim().is_empty() {
            text.push('…');
            text.push_str(found.before.trim_start());
        }
        let start = text.len();
        text.push_str(&found.text);
        let end = text.len();
        if !found.after.trim().is_empty() {
            text.push_str(found.after.trim_end());
            text.push('…');
        }
        (text, start..end)
    }

    fn place(&self, document: Option<&Document>, i: usize) -> String {
        let found = &self.matches[i];
        let page = document.map_or(found.page, |d| Self::page_of(d, found));
        let chapter = self.chapters.iter().rev().find(|c| c.0 <= page);
        match chapter {
            // The mark keeps the line's order when the title is Urdu.
            Some((_, title)) if !title.is_empty() => {
                format!("\u{200e}{title}\u{200e} · page {}", page + 1)
            }
            _ => format!("page {}", page + 1),
        }
    }
}

fn invert(canvas: &mut Canvas, area: Rect) {
    let (width, height) = (canvas.width, canvas.height);
    for y in area.y.max(0)..(area.y + area.h).min(height) {
        let row = (y * width) as usize;
        let from = row + area.x.clamp(0, width) as usize;
        let to = row + (area.x + area.w).clamp(0, width) as usize;
        for pixel in &mut canvas.pixels[from..to] {
            *pixel = 255 - *pixel;
        }
    }
}

/// What the keyboard page reads and writes.
#[derive(Default)]
pub(super) struct Entry {
    pub(super) text: String,
    /// The words the page is about.
    pub(super) about: String,
    language: i64,
    languages: KeyboardLanguages,
    clock: String,
    date: String,
    battery: Option<(u32, bool)>,
    wifi: bool,
    past: Vec<String>,
}

impl Data for Entry {
    fn get(&self, key: Key) -> Value<'_> {
        match key {
            Key::Entry => Value::Text(&self.text),
            Key::ActionName => Value::Text(&self.about),
            Key::PastSearch(i) => self.past.get(i).map_or(Value::None, |s| Value::Text(s)),
            Key::KeyboardLanguage => Value::Int(self.language),
            Key::KeyboardLanguageOn(i) => self.languages.on(i),
            Key::Clock => Value::Text(&self.clock),
            Key::Date => Value::Text(&self.date),
            Key::WifiOn => Value::Bool(self.wifi),
            Key::WifiBars => Value::Int(3),
            Key::Battery => self.battery.map_or(Value::None, |b| Value::Int(b.0.into())),
            Key::Charging => Value::Bool(self.battery.is_some_and(|b| b.1)),
            _ => Value::None,
        }
    }

    fn set(&mut self, key: Key, value: Value<'_>) {
        match key {
            Key::Entry => value.text().clone_into(&mut self.text),
            Key::KeyboardLanguage => self.language = value.int(),
            _ => {}
        }
    }
}

impl Entry {
    /// An empty one, with the keyboard in the book's `language`.
    pub(super) fn new(language: &str, shared: &Shared) -> Entry {
        let (clock, date) = clock_and_date(now(), &shared.settings);
        Entry {
            language: keyboard_of(language),
            languages: KeyboardLanguages::of(&shared.settings),
            clock,
            date,
            battery: battery(),
            wifi: shared.wifi,
            ..Entry::default()
        }
    }
}

/// The keyboard starts in the book's language.
fn keyboard_of(language: &str) -> i64 {
    match language.split(['-', '_']).next() {
        Some("bn" | "ben") => 1,
        Some("ur" | "urd") => 2,
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Typing,
    Searching,
    Results,
}

#[derive(Clone, Copy, Debug)]
enum Tap {
    Back,
    Field,
    /// The cross: an empty field and the keyboard.
    Clear,
    Row(usize),
    Scroll(usize),
}

struct BookSearch {
    view: View,
    ui: Ui,
    entry: Entry,
    found: Found,
    screen: Retained,
    /// The height of a result's row, by the lines of what is searched.
    row: i32,
    /// How far a search has come.
    next: u32,
    part: u32,
    /// A screenful of results has been drawn, and is to be shown now.
    listed: bool,
    show: bool,
    taps: Vec<(Area, Tap)>,
    /// Where the searches are kept.
    data: Option<PathBuf>,
}

impl BookSearch {
    fn new(view: View, found: Found, context: &Context) -> BookSearch {
        let screen = inbook::screen_size(&context.metrics);
        let language = context.book.as_deref().map(|b| b.language());
        let mut entry = Entry::new(language.unwrap_or_default(), context.shared);
        entry.text.clone_from(&found.query);
        BookSearch {
            view,
            ui: Ui::new(screen),
            entry,
            found,
            screen: Retained::default(),
            row: ROW,
            next: 0,
            part: FIRST_PART,
            listed: false,
            show: false,
            taps: Vec::new(),
            data: context.shared.sources.data.clone(),
        }
    }

    fn listing(found: Found, context: &Context) -> BookSearch {
        BookSearch::new(View::Results, found, context)
    }

    fn keyboard(&mut self) -> ScreenRequest {
        self.view = View::Typing;
        // The words are there to be changed.
        self.entry.text.clone_from(&self.found.query);
        self.ui = Ui::new(self.ui.screen_size());
        self.ui.open(ScreenId::TextEntry(Purpose::BookSearch));
        self.entry.past = self
            .data
            .as_deref()
            .map_or_else(Vec::new, |d| searches(d, Searches::Books));
        ScreenRequest::Redraw(Refresh::Partial)
    }

    /// Asks for `text`, from where the reader is now.
    fn search(&mut self, text: &str) -> ScreenRequest {
        let text = text.trim();
        if text.is_empty() {
            return ScreenRequest::Nothing;
        }
        self.found = Found {
            query: ui::keyboard::normalise(text),
            from: self.found.from.take(),
            ..Found::default()
        };
        if let Some(data) = &self.data {
            // Lost searches are no harm, and nothing of them goes to the log.
            let _ = keep_search(data, Searches::Books, &self.found.query);
        }
        self.view = View::Searching;
        (self.next, self.part) = (0, FIRST_PART);
        (self.listed, self.show) = (false, false);
        ScreenRequest::Redraw(Refresh::Partial)
    }

    /// Searches the next part of the book.
    fn find(&mut self, context: &Context) {
        let Some(document) = context.book.as_deref().and_then(|b| b.document()) else {
            self.view = View::Results;
            return;
        };
        if self.next == 0 {
            let chapters = document.contents().unwrap_or_default();
            self.found.chapters = chapters.into_iter().map(|c| (c.page, c.title)).collect();
        }
        let pages = document.page_count().unwrap_or(0);
        let wanted = MOST.saturating_sub(self.found.matches.len() as u32);
        let to = self.next.saturating_add(self.part).min(pages);
        let start = Instant::now();
        let found = document.search_pages(&self.found.query, wanted, self.next..to);
        let took = start.elapsed().max(Duration::from_millis(1));
        let failed = found.is_err();
        self.found.matches.extend(found.unwrap_or_default());
        self.next = to;
        // As many pages as take the time of a part, going up no faster than
        // four times.
        let fits = u128::from(self.part) * PART.as_micros() / took.as_micros();
        let most = self.part.saturating_mul(4).min(LARGEST_PART);
        self.part = u32::try_from(fits).unwrap_or(most).clamp(1, most);
        if failed || to >= pages || self.found.matches.len() >= MOST as usize {
            self.view = View::Results;
        }
    }

    fn list(&self) -> List {
        List {
            from: LIST_FROM,
            each: self.row,
            count: self.found.matches.len(),
        }
    }

    /// The status line, the arrow and the field are those of the keyboard's
    /// page, so that nothing moves between typing and the results.
    fn header(&mut self, context: &mut Context) -> Build<Tap> {
        self.entry.text.clone_from(&self.found.query);
        let screen = inbook::screen_size(&context.metrics);
        let entry = &self.entry;
        let state = State {
            hidden: true,
            ..State::new(ScreenId::TextEntry(Purpose::BookSearch))
        };
        let nodes = ui::screens::build(screen, context.fonts, entry, &state).fixed;
        let mut b = Build::new(screen, 0);
        b.nodes = nodes;
        for node in &b.nodes {
            let tap = match (&node.act, &node.kind) {
                (Some(Act::Back), _) => Tap::Back,
                (Some(Act::Key(Press::Clear)), _) => Tap::Clear,
                (Some(Act::Cursor), _) | (_, Kind::Box { .. }) => Tap::Field,
                _ => continue,
            };
            b.taps.push((node.area, tap));
        }
        b
    }

    fn build(&mut self, context: &mut Context) -> Build<Tap> {
        let mut b = self.header(context);
        let count = match (self.view, self.found.matches.len()) {
            (View::Searching, 0) => "Searching…".to_owned(),
            (View::Searching, n) => format!("Searching… {n} so far"),
            (_, 0) => "No results.".to_owned(),
            (_, 1) => "1 result".to_owned(),
            (_, n) if n >= MOST as usize => format!("The first {n} results"),
            (_, n) => format!("{n} results"),
        };
        b.text(&count, (60, 218, 952, 56), 32, false, false);
        // Before the rows are laid out: its lines decide their height.
        let (screen, query) = (b.screen, &self.found.query);
        let high = ui::widgets::excerpt_row(screen, context.fonts, query, screen.s(952));
        self.row = (high * 300 / context.metrics.screen.dpi).max(ROW);
        let document = context.book.as_deref().and_then(|b| b.document());
        let list = self.list();
        let mut top = self.found.top;
        let mut places = Vec::new();
        let found = &self.found;
        let row = |i: usize| {
            places.push(i);
            let mut row = Row::new("");
            row.one_line = true;
            (row, 0)
        };
        list.lay(&mut b, &mut top, row, Tap::Row, Tap::Scroll);
        // The rows only make room and take taps; the words are drawn over them.
        for (n, i) in places.into_iter().enumerate() {
            let (text, strong) = found.excerpt(i);
            let area = b.area(60, LIST_FROM + self.row * n as i32, 952, self.row - 4);
            let kind = Kind::Excerpt {
                text,
                strong,
                place: found.place(document, i),
            };
            b.nodes.push(Node::new(area, kind));
        }
        self.found.top = top;
        b
    }

    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        if self.view == View::Typing {
            let (ui, entry) = (&mut self.ui, &self.entry);
            return draw_with_ui(canvas, context.fonts, |c, fonts| {
                ui.render(c, fonts, entry)
                    .iter()
                    .map(|d| overlay::ours(d.area))
                    .collect()
            });
        }
        let built = self.build(context);
        self.taps = built.taps;
        nodes::render(
            &mut self.screen,
            canvas,
            context.fonts,
            built.screen,
            built.nodes,
        )
    }

    fn scroll(&mut self, to: usize) -> ScreenRequest {
        if to == self.found.top {
            return ScreenRequest::Nothing;
        }
        self.found.top = to;
        ScreenRequest::Update(Refresh::Partial)
    }

    fn typed(&mut self, x: i32, y: i32) -> ScreenRequest {
        // The status bar's handle leads to the app's own quick panel.
        let panel = Some(Act::Open(ScreenId::Panel));
        if (self.ui.nodes().iter()).any(|n| n.act == panel && n.area.contains(x, y)) {
            return ScreenRequest::Open(ScreenName::QuickPanel);
        }
        match self.ui.tap(x, y, &mut self.entry) {
            Reply::Nothing => ScreenRequest::Nothing,
            Reply::Closed(_) => ScreenRequest::Back,
            Reply::Do(Action::SearchPast(i)) => {
                let text = self.entry.past.get(i).cloned().unwrap_or_default();
                self.search(&text)
            }
            Reply::Do(Action::ForgetSearches) => {
                if let Some(data) = &self.data {
                    let _ = forget_searches(data, Searches::Books);
                }
                self.entry.past.clear();
                ScreenRequest::Update(Refresh::Partial)
            }
            Reply::Do(_) => {
                let text = self.entry.text.clone();
                self.search(&text)
            }
            _ => ScreenRequest::Update(Refresh::Partial),
        }
    }
}

impl Screen for BookSearch {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        // A search that is soon done is done before anything is shown, so
        // that the results take the keyboard's place in the one change.
        let start = Instant::now();
        while self.view == View::Searching && start.elapsed() < context.shared.search_wait {
            self.find(context);
        }
        self.listed = self.found.matches.len() >= SCREENFUL;
        self.screen.forget();
        self.ui.forget();
        self.render(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if self.view == View::Typing {
            return self.typed(x, y);
        }
        if y < context.metrics.scale(STATUS) {
            return ScreenRequest::Open(ScreenName::QuickPanel);
        }
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        let Some(&(_, tap)) = tap else {
            return ScreenRequest::Nothing;
        };
        match tap {
            Tap::Back => ScreenRequest::Back,
            Tap::Field => self.keyboard(),
            Tap::Clear => {
                let request = self.keyboard();
                self.entry.text.clear();
                request
            }
            Tap::Row(i) => {
                let Some(book) = context.book.as_deref_mut() else {
                    return ScreenRequest::Nothing;
                };
                self.found.at = i;
                self.found.show(book);
                book.show_found(std::mem::take(&mut self.found));
                ScreenRequest::Back
            }
            Tap::Scroll(to) => self.scroll(to),
        }
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        if self.view == View::Typing {
            return ScreenRequest::Nothing;
        }
        let screen = inbook::screen_size(&context.metrics);
        let to = self.list().turned(screen, self.found.top, dy < 0);
        self.scroll(to)
    }

    fn has_idle_work(&self) -> bool {
        self.view == View::Searching
    }

    fn has_partial_picture(&mut self) -> bool {
        std::mem::take(&mut self.show)
    }

    fn do_idle_work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        if self.view != View::Searching {
            return Vec::new();
        }
        self.find(context);
        let first = !self.listed && self.found.matches.len() >= SCREENFUL;
        if first {
            (self.listed, self.show) = (true, true);
        }
        // Parts that add nothing to see are not drawn.
        if first || self.view == View::Results {
            self.render(canvas, context)
        } else {
            Vec::new()
        }
    }

    /// A held finger lists the keyboard's languages, or takes a word.
    fn hold(&mut self, x: i32, y: i32, _: &mut Context) -> ScreenRequest {
        if self.view != View::Typing {
            return ScreenRequest::Nothing;
        }
        match self.ui.long_press(x, y, &mut self.entry) {
            Reply::Nothing => ScreenRequest::Nothing,
            _ => ScreenRequest::Update(Refresh::Partial),
        }
    }
}

/// The search screen, searching for `text` at once if there is any.
pub(super) fn open_with(
    text: &str,
    book: &mut dyn ShownBook,
    context: &Context,
) -> Option<Box<dyn Screen>> {
    if let Some(screen) = preparing::instead(book) {
        return Some(screen);
    }
    let from = book.document()?.place(book.page()).ok();
    let found = Found {
        from,
        ..Found::default()
    };
    let mut screen = BookSearch::new(View::Typing, found, context);
    // The context has no book while the reading screen itself asks.
    screen.entry.language = keyboard_of(book.language());
    screen.keyboard();
    if !text.trim().is_empty() {
        screen.search(text);
    }
    Some(Box::new(screen))
}

pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    let book = context.book.take()?;
    let screen = open_with("", book, context);
    context.book = Some(book);
    screen
}
