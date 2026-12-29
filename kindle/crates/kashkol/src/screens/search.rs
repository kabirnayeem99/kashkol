//! Searching the library: the `ui` crate's field, keyboard and list, with the
//! books found as the words are typed.

use std::path::PathBuf;
use std::time::Duration;

use reading_data::{Searches, forget_searches, keep_search, searches};
use ui::data::{Action, Data, Key, Purpose, Value};
use ui::screens::ScreenId;
use ui::ui::{Reply, Ui};
use ui::widgets::{Act, Kind, ScreenSize};

use crate::canvas::{Canvas, DARK, Rect};
use crate::screens::details::BookDetailsScreen;
use crate::screens::settings::{battery, clock_and_date, now};
use crate::screens::settings_data::KeyboardLanguages;
use crate::screens::{Context, Refresh, Screen, ScreenName, ScreenRequest, draw_with_ui};
use crate::search::Index;
use crate::text::Placing;

/// A book as a row shows it.
struct SearchRow {
    title: Box<str>,
    /// The author and the series.
    note: Box<str>,
    path: PathBuf,
}

#[derive(Default)]
struct Found {
    typed: String,
    /// The keyboard's language, as [`Key::KeyboardLanguage`] numbers it.
    language: i64,
    /// Those the language key goes through.
    languages: KeyboardLanguages,
    books: Vec<SearchRow>,
    index: Index,
    results: Vec<u32>,
    /// More has been typed than the results are for.
    stale: bool,
    /// The library's list these were taken from.
    version: u64,
    clock: String,
    battery: Option<(u32, bool)>,
    past: Vec<String>,
}

impl Found {
    /// Takes the books anew if the library's list has changed.
    fn load(&mut self, context: &Context) {
        let library = &context.covers.library;
        (self.clock, _) = clock_and_date(now(), &context.shared.settings);
        self.languages = KeyboardLanguages::of(&context.shared.settings);
        if self.version == library.version {
            return;
        }
        self.version = library.version;
        self.index = Index::new(&library.catalogue.books);
        self.books = library
            .catalogue
            .books
            .iter()
            .zip(&context.covers.books)
            .map(|(book, path)| {
                let note = [&*book.authors, &*book.series]
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                SearchRow {
                    title: book.title.clone(),
                    note: note.into(),
                    path: path.clone(),
                }
            })
            .collect();
        self.find();
    }

    /// Makes the results those of what is typed. True if they are others.
    fn find(&mut self) -> bool {
        self.stale = false;
        let results = self.index.find(&self.typed);
        let others = results != self.results;
        self.results = results;
        others
    }

    fn found(&self, row: usize) -> Option<&SearchRow> {
        self.books.get(*self.results.get(row)? as usize)
    }
}

impl Data for Found {
    fn get(&self, key: Key) -> Value<'_> {
        match key {
            Key::Entry => Value::Text(&self.typed),
            Key::PastSearch(i) => self.past.get(i).map_or(Value::None, |s| Value::Text(s)),
            Key::KeyboardLanguage => Value::Int(self.language),
            Key::KeyboardLanguageOn(i) => self.languages.on(i),
            Key::Clock => Value::Text(&self.clock),
            Key::Battery => self.battery.map_or(Value::None, |b| Value::Int(b.0.into())),
            Key::Charging => Value::Bool(self.battery.is_some_and(|b| b.1)),
            Key::FoundCount => Value::Int(self.results.len() as i64),
            Key::FoundTitle(i) => self.found(i).map_or(Value::None, |b| Value::Text(&b.title)),
            Key::FoundNote(i) => self.found(i).map_or(Value::None, |b| Value::Text(&b.note)),
            _ => Value::None,
        }
    }

    fn set(&mut self, key: Key, value: Value<'_>) {
        match key {
            Key::Entry => {
                value.text().clone_into(&mut self.typed);
                // An emptied field takes its results with it at once.
                self.stale = !self.typed.is_empty();
                if !self.stale {
                    self.results.clear();
                }
            }
            Key::KeyboardLanguage => self.language = value.int(),
            _ => {}
        }
    }
}

/// How long typing pauses before the books are looked for.
const REST: Duration = Duration::from_millis(250);

struct Search {
    ui: Ui,
    found: Found,
    /// The book of each result row as drawn, which a finger means even when
    /// there are newer results.
    shown: Vec<(usize, PathBuf)>,
    /// The line that says nothing was found is on the canvas.
    said_none: bool,
    /// Where the searches are kept.
    data: Option<PathBuf>,
}

impl Search {
    fn keep(&self, search: &str) {
        if let Some(data) = &self.data {
            // Lost searches are no harm, and nothing of them goes to the log.
            let _ = keep_search(data, Searches::Library, search);
        }
    }

    /// The keyboard's own key puts it away, for more of the list.
    fn put_away_keyboard(&mut self) {
        let tab = self.ui.nodes().iter().find(|n| n.kind == Kind::Tab);
        if let Some(area) = tab.map(|n| n.area) {
            let (x, y) = (area.x + area.w / 2, area.y + area.h / 2);
            self.ui.tap(x, y, &mut self.found);
        }
    }
}

fn ours(area: ui::canvas::Rect) -> Rect {
    Rect::new(area.x, area.y, area.w, area.h)
}

impl Search {
    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        // The retained picture does not know of the line drawn over it.
        // What was said last stays until the results are looked for again.
        let waiting = self.found.stale;
        if self.said_none && !waiting {
            self.ui.forget();
            canvas.fill(context.whole(), crate::canvas::WHITE);
        }
        let (ui, found) = (&mut self.ui, &self.found);
        let mut areas: Vec<Rect> = draw_with_ui(canvas, context.fonts, |c, fonts| {
            ui.render(c, fonts, found)
                .iter()
                .map(|d| ours(d.area))
                .collect()
        });
        self.shown = (self.ui.nodes().iter())
            .filter_map(|node| match node.act {
                Some(Act::Do(Action::OpenFound(i))) => Some((i, found.found(i)?.path.clone())),
                _ => None,
            })
            .collect();
        let none = !found.typed.trim().is_empty() && found.results.is_empty();
        if waiting {
            return areas;
        }
        if none {
            let style = context.style(36).ink(DARK);
            let (middle, y) = (context.metrics.screen.width / 2, context.metrics.scale(320));
            context
                .fonts
                .label_centred(canvas, "No books found.", style, middle, y);
        }
        if none || self.said_none {
            areas = vec![context.whole()];
        }
        self.said_none = none;
        areas
    }

    /// The book a result row was drawn for.
    fn shown_in(&self, row: usize) -> Option<&PathBuf> {
        self.shown.iter().find(|r| r.0 == row).map(|r| &r.1)
    }

    /// The row of the results under a finger.
    fn row(&self, x: i32, y: i32) -> Option<usize> {
        self.ui.nodes().iter().find_map(|node| match node.act {
            Some(Act::Do(Action::OpenFound(i))) if node.area.contains(x, y) => Some(i),
            _ => None,
        })
    }

    fn reply(&mut self, reply: Reply) -> ScreenRequest {
        match reply {
            Reply::Nothing => ScreenRequest::Nothing,
            Reply::Closed(_) => ScreenRequest::Back,
            Reply::Do(Action::OpenFound(row)) => {
                let path = self.shown_in(row).cloned();
                path.map_or(ScreenRequest::Nothing, |path| {
                    self.keep(&self.found.typed);
                    ScreenRequest::Read(path)
                })
            }
            Reply::Do(Action::SearchPast(i)) => {
                if let Some(search) = self.found.past.get(i).cloned() {
                    self.keep(&search);
                    self.found.set(Key::Entry, Value::Text(&search));
                    self.found.find();
                    self.put_away_keyboard();
                }
                ScreenRequest::Update(Refresh::Partial)
            }
            Reply::Do(Action::ForgetSearches) => {
                if let Some(data) = &self.data {
                    let _ = forget_searches(data, Searches::Library);
                }
                self.found.past.clear();
                ScreenRequest::Update(Refresh::Partial)
            }
            Reply::Do(Action::Entered(_)) => {
                self.keep(&self.found.typed);
                self.put_away_keyboard();
                ScreenRequest::Update(Refresh::Partial)
            }
            _ => ScreenRequest::Update(Refresh::Partial),
        }
    }
}

impl Screen for Search {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.found.load(context);
        self.ui.forget();
        self.said_none = false;
        self.render(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.found.load(context);
        self.render(canvas, context)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        self.found.load(context);
        let panel = Some(Act::Open(ScreenId::Panel));
        if (self.ui.nodes().iter()).any(|n| n.act == panel && n.area.contains(x, y)) {
            return ScreenRequest::Open(ScreenName::QuickPanel);
        }
        let reply = self.ui.tap(x, y, &mut self.found);
        // Anything but typing, as putting the keyboard away, shows the results
        // in the same change.
        // A result row is taken first, from what is on the screen.
        let typing = matches!(
            reply,
            Reply::Changed(Key::Entry) | Reply::Do(Action::OpenFound(_)) | Reply::Nothing
        );
        if self.found.stale && !typing {
            self.found.find();
        }
        self.reply(reply)
    }

    fn resting(&self) -> Option<Duration> {
        self.found.stale.then_some(REST)
    }

    fn rested(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        // The same results are not drawn again, but that there are none has
        // to be said.
        let others = self.found.find();
        let none = !self.found.typed.trim().is_empty() && self.found.results.is_empty();
        if others || none != self.said_none {
            self.render(canvas, context)
        } else {
            Vec::new()
        }
    }

    fn hold(&mut self, x: i32, y: i32, _context: &mut Context) -> ScreenRequest {
        if let Some(path) = self.row(x, y).and_then(|row| self.shown_in(row)) {
            return ScreenRequest::Push(Box::new(BookDetailsScreen::new(path.clone())));
        }
        let reply = self.ui.long_press(x, y, &mut self.found);
        self.reply(reply)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        let reply = self.ui.swipe(context.metrics.screen.height / 2, dy);
        self.reply(reply)
    }
}

pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    let shape = context.metrics.screen;
    let mut ui = Ui::new(ScreenSize::new(shape.width, shape.height, shape.dpi));
    ui.open(ScreenId::TextEntry(Purpose::Search));
    let data = context.shared.sources.data.clone();
    let mut found = Found {
        // Not the version, so that the first look takes the books.
        version: context.covers.library.version.wrapping_sub(1),
        battery: battery(),
        past: data
            .as_deref()
            .map_or_else(Vec::new, |d| searches(d, Searches::Library)),
        ..Found::default()
    };
    found.load(context);
    Some(Box::new(Search {
        ui,
        found,
        shown: Vec::new(),
        said_none: false,
        data,
    }))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::catalogue::Book;

    /// Results follow each key, so a key has to stay quick in a large library.
    #[test]
    fn typing_stays_quick_with_5000_books() {
        let books: Vec<Book> = (0..5000)
            .map(|i| Book {
                title: format!("The {i} lanterns of the নদীর শহر").into(),
                authors: format!("Writer {}", i % 300).into(),
                ..Book::default()
            })
            .collect();
        let mut found = Found {
            index: Index::new(&books),
            ..Found::default()
        };
        let mut slowest = 0;
        for typed in ["l", "la", "lan", "lantern writer 7", "নদী", "absent"] {
            let start = Instant::now();
            found.set(Key::Entry, Value::Text(typed));
            slowest = slowest.max(start.elapsed().as_micros());
        }
        println!("slowest key: {slowest} us");
        assert!(slowest < 100_000);
        assert_eq!(found.get(Key::FoundCount), Value::Int(0));
    }
}
