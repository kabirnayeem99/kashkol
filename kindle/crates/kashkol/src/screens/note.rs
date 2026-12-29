//! The page a highlight's note is typed on. Words not yet saved are kept in a
//! file, so that sleep, USB or a crash loses none of them.

use std::time::Duration;

use reading_data::AnnotationId;
use ui::data::{Action, Purpose};
use ui::screens::ScreenId;
use ui::ui::{Reply, Ui};
use ui::widgets::Act;

use super::book_search::Entry;
use super::words::overlay;
use crate::canvas::{Canvas, Rect};
use crate::clock::record_time as now;
use crate::layout::ScreenMetrics;
pub use crate::notes::forget;
use crate::notes::{self, Draft};
use crate::screens::{Context, Refresh, Screen, ScreenName, ScreenRequest, Shared, draw_with_ui};

/// How long the finger rests before the words are put in their file.
const REST: Duration = Duration::from_secs(1);

/// A highlight a note is for.
pub struct About<'a> {
    pub id: AnnotationId,
    pub start: &'a str,
    pub end: &'a str,
    pub words: &'a str,
    pub note: Option<&'a str>,
}

struct NoteEditor {
    id: AnnotationId,
    ui: Ui,
    entry: Entry,
    draft: Draft,
    /// Whether to drop the changes is asked.
    asking: bool,
    /// Saved or dropped: nothing more is to be kept.
    done: bool,
}

/// The editor for a highlight of the open book. Nothing is done where nothing
/// is kept of it.
pub fn open(about: About, context: &mut Context) -> ScreenRequest {
    let metrics = context.metrics;
    let Some(book) = context.book.as_deref_mut() else {
        return ScreenRequest::Nothing;
    };
    open_in(about, book, context.shared, &metrics)
}

/// The same from the reading screen itself, whose book is not in the context.
pub fn open_in(
    about: About,
    book: &mut dyn crate::screens::ShownBook,
    shared: &Shared,
    metrics: &ScreenMetrics,
) -> ScreenRequest {
    let language = book.language().to_owned();
    let Some(record) = book.record() else {
        return ScreenRequest::Nothing;
    };
    let data = shared.sources.data.as_deref();
    let saved = about.note.unwrap_or_default().to_owned();
    let place = (record.path(), about.start, about.end);
    let (draft, text) = Draft::open(data, place, saved);
    let words: Vec<&str> = about.words.split_whitespace().collect();
    let mut entry = Entry::new(&language, shared);
    entry.text = text;
    entry.about = format!("“{}”", words.join(" "));
    let mut ui = Ui::new(overlay::screen_size(metrics));
    ui.open(ScreenId::TextEntry(Purpose::Note));
    ScreenRequest::Push(Box::new(NoteEditor {
        id: about.id,
        ui,
        entry,
        draft,
        asking: false,
        done: false,
    }))
}

impl NoteEditor {
    fn changed(&self) -> bool {
        self.draft.changed(&self.entry.text)
    }

    fn keep(&mut self) {
        if !self.done {
            self.draft.keep(&self.entry.text);
        }
    }

    fn end(&mut self) -> ScreenRequest {
        self.done = true;
        self.draft.discard();
        ScreenRequest::Back
    }

    fn cancel(&mut self) -> ScreenRequest {
        if !self.changed() {
            return self.end();
        }
        self.asking = true;
        ScreenRequest::Redraw(Refresh::Partial)
    }

    fn save(&mut self, context: &mut Context) -> ScreenRequest {
        if !self.changed() {
            return self.end();
        }
        let now = now(&context.shared.settings);
        let Some(record) = context.book.as_deref_mut().and_then(|b| b.record()) else {
            return ScreenRequest::Nothing;
        };
        if !notes::save(record, &self.id, &self.entry.text, &now) {
            // Tried again when the book closes; the words stay here too.
            self.keep();
            self.done = true;
            return ScreenRequest::Back;
        }
        self.end()
    }
}

impl Screen for NoteEditor {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.ui.forget();
        self.update(canvas, context);
        if self.asking {
            let whole = context.whole();
            overlay::ask_to_discard(canvas, context, whole);
        }
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let (ui, entry) = (&mut self.ui, &self.entry);
        draw_with_ui(canvas, context.fonts, |c, fonts| {
            ui.render(c, fonts, entry)
                .iter()
                .map(|d| overlay::ours(d.area))
                .collect()
        })
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if self.asking {
            self.asking = false;
            return if overlay::delete_button(&context.metrics, context.whole()).contains(x, y) {
                self.end()
            } else {
                ScreenRequest::Redraw(Refresh::Partial)
            };
        }
        let panel = Some(Act::Open(ScreenId::Panel));
        if (self.ui.nodes().iter()).any(|n| n.act == panel && n.area.contains(x, y)) {
            return ScreenRequest::Open(ScreenName::QuickPanel);
        }
        match self.ui.tap(x, y, &mut self.entry) {
            Reply::Nothing => ScreenRequest::Nothing,
            Reply::Closed(_) | Reply::Do(Action::NoteCancel) => self.cancel(),
            Reply::Do(Action::Entered(_)) => self.save(context),
            _ => ScreenRequest::Update(Refresh::Partial),
        }
    }

    /// A held finger lists the keyboard's languages, or takes a word.
    fn hold(&mut self, x: i32, y: i32, _: &mut Context) -> ScreenRequest {
        if self.asking {
            return ScreenRequest::Nothing;
        }
        match self.ui.long_press(x, y, &mut self.entry) {
            Reply::Nothing => ScreenRequest::Nothing,
            _ => ScreenRequest::Update(Refresh::Partial),
        }
    }

    fn swipe(&mut self, dy: i32, _: &mut Context) -> ScreenRequest {
        if self.asking {
            return ScreenRequest::Nothing;
        }
        match self.ui.swipe(0, dy) {
            Reply::Nothing => ScreenRequest::Nothing,
            _ => ScreenRequest::Update(Refresh::Partial),
        }
    }

    fn resting(&self) -> Option<Duration> {
        (!self.done && self.draft.behind(&self.entry.text)).then_some(REST)
    }

    fn rested(&mut self, _: &mut Canvas, _: &mut Context) -> Vec<Rect> {
        self.keep();
        Vec::new()
    }

    /// Before sleep, USB and leaving.
    fn save_now(&mut self) {
        self.keep();
    }
}
