//! The page a highlight's note is typed on. Words not yet saved are kept in a
//! file, so that sleep, USB or a crash loses none of them.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reading_data::AnnotationId;
use ui::data::{Action, Purpose};
use ui::screens::ScreenId;
use ui::ui::{Reply, Ui};
use ui::widgets::Act;

use super::book_search::Entry;
use super::words::{now, overlay};
use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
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
    /// The note as it is saved.
    saved: String,
    ui: Ui,
    entry: Entry,
    /// Where unsaved words are kept, and what is in there.
    draft: Option<PathBuf>,
    drafted: String,
    /// Whether to drop the changes is asked.
    asking: bool,
    /// Saved or dropped: nothing more is to be kept.
    done: bool,
}

/// A name for the draft that stays the same from one run to the next.
fn draft_of(data: &Path, book: &str, start: &str, end: &str) -> PathBuf {
    let parts = [book, start, end];
    let hash = parts
        .iter()
        .flat_map(|p| p.bytes().chain([0]))
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
        });
    data.join("drafts").join(format!("note-{hash:016x}.txt"))
}

/// Takes away the unsaved words of a highlight that is no more.
pub fn forget(data: Option<&Path>, book: &str, start: &str, end: &str) {
    if let Some(data) = data {
        // Mostly there is none.
        let _ = fs::remove_file(draft_of(data, book, start, end));
    }
}

fn write_draft(path: &Path, text: &str) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(path);
    fs::create_dir_all(folder)?;
    let new = path.with_extension("new");
    let mut file = fs::File::create(&new)?;
    std::io::Write::write_all(&mut file, text.as_bytes())?;
    file.sync_all()?;
    fs::rename(new, path)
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
    let draft = data.map(|data| draft_of(data, record.path(), about.start, about.end));
    let saved = about.note.unwrap_or_default().to_owned();
    let kept = draft.as_deref().and_then(|p| fs::read_to_string(p).ok());
    let words: Vec<&str> = about.words.split_whitespace().collect();
    let mut entry = Entry::new(&language, shared);
    entry.text = kept.clone().unwrap_or_else(|| saved.clone());
    entry.about = format!("“{}”", words.join(" "));
    let mut ui = Ui::new(overlay::screen_size(metrics));
    ui.open(ScreenId::TextEntry(Purpose::Note));
    ScreenRequest::Push(Box::new(NoteEditor {
        id: about.id,
        drafted: kept.unwrap_or_else(|| saved.clone()),
        saved,
        ui,
        entry,
        draft,
        asking: false,
        done: false,
    }))
}

impl NoteEditor {
    fn changed(&self) -> bool {
        self.entry.text.trim() != self.saved.trim()
    }

    fn keep(&mut self) {
        if self.done || self.entry.text == self.drafted {
            return;
        }
        let Some(path) = &self.draft else {
            return;
        };
        // One that fails is tried again at the next rest.
        let kept = if self.changed() {
            write_draft(path, &self.entry.text).is_ok()
        } else {
            let _ = fs::remove_file(path);
            true
        };
        if kept {
            self.drafted.clone_from(&self.entry.text);
        }
    }

    fn end(&mut self) -> ScreenRequest {
        self.done = true;
        if let Some(path) = &self.draft {
            let _ = fs::remove_file(path);
        }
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
        let note = self.entry.text.trim();
        let now = now(&context.shared.settings);
        let Some(record) = context.book.as_deref_mut().and_then(|b| b.record()) else {
            return ScreenRequest::Nothing;
        };
        let note = Some(note).filter(|n| !n.is_empty());
        record.edit_annotation(&self.id, &now, |a| a.set_note(note));
        if record.save().is_err() {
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
        (!self.done && self.entry.text != self.drafted).then_some(REST)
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
