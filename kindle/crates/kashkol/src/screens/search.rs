//! Searching the library: the `ui` crate's field, keyboard and list, with the
//! books found as the words are typed.

use std::path::PathBuf;
use std::time::Duration;

use reading_data::Searches;
use ui::data::{Action, Data, Key, Purpose, Value};
use ui::parts::Build;
use ui::screens::ScreenId;
use ui::ui::{Reply, Ui};
use ui::widgets::{Act, Kind, ScreenSize};

use crate::canvas::{Canvas, Rect};
use crate::clock::{clock_and_date, now};
use crate::device::hardware::battery;
use crate::device::refresh::Refresh;
use crate::reader::search_parts::History;
use crate::screens::details::BookDetailsScreen;
use crate::screens::inbook;
use crate::screens::settings_data::KeyboardLanguages;
use crate::screens::{Context, Screen, ScreenName, ScreenRequest, components, draw_with_ui};
use crate::search::Found;

/// What changes while the page is up: the time, the keyboard's languages and
/// the books.
fn load(found: &mut Found, context: &Context) {
    (found.clock, _) = clock_and_date(now(), &context.shared.settings);
    found.languages = KeyboardLanguages::of(&context.shared.settings);
    found.load(&context.covers.library, &context.covers.books);
}

/// Where "No books found." stands, in design pixels.
const NONE_FROM: i32 = 270;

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
    history: History,
}

impl Search {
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
        let none = found.none();
        if waiting {
            return areas;
        }
        if none {
            let screen = inbook::screen_size(&context.metrics);
            let mut b = Build::<()>::new(screen, 0);
            b.empty(None, "No books found.", "", NONE_FROM);
            components(canvas, context, b.nodes);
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
                    self.history.keep(&self.found.typed);
                    ScreenRequest::Read(path)
                })
            }
            Reply::Do(Action::SearchPast(i)) => {
                if let Some(search) = self.found.past.get(i).cloned() {
                    self.history.keep(&search);
                    self.found.set(Key::Entry, Value::Text(&search));
                    self.found.find();
                    self.put_away_keyboard();
                }
                ScreenRequest::Update(Refresh::Partial)
            }
            Reply::Do(Action::ForgetSearches) => {
                self.history.forget();
                self.found.past.clear();
                ScreenRequest::Update(Refresh::Partial)
            }
            Reply::Do(Action::Entered(_)) => {
                self.history.keep(&self.found.typed);
                self.put_away_keyboard();
                ScreenRequest::Update(Refresh::Partial)
            }
            _ => ScreenRequest::Update(Refresh::Partial),
        }
    }
}

impl Screen for Search {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        load(&mut self.found, context);
        self.ui.forget();
        self.said_none = false;
        self.render(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        load(&mut self.found, context);
        self.render(canvas, context)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        load(&mut self.found, context);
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
        let none = self.found.none();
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
    let history = History::new(context.shared.sources.data.clone(), Searches::Library);
    let mut found = Found {
        // Not the version, so that the first look takes the books.
        version: context.covers.library.version.wrapping_sub(1),
        battery: battery(),
        past: history.list(),
        ..Found::default()
    };
    load(&mut found, context);
    Some(Box::new(Search {
        ui,
        found,
        shown: Vec::new(),
        said_none: false,
        history,
    }))
}
