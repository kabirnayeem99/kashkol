//! The page a highlight's note is typed on. Words not yet saved are kept in a
//! file, so that sleep, USB or a crash loses none of them.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reading_data::AnnotationId;
use ui::data::{Action, Purpose};
use ui::screens::Page;
use ui::ui::{Reply, Ui};
use ui::widgets::Act;

use super::book_search::Entry;
use super::words::{now, overlay};
use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::{Context, Outcome, Place, Refresh, Screen, Shared};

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
pub fn open(about: About, context: &mut Context) -> Outcome {
    let layout = context.layout;
    let Some(book) = context.book.as_deref_mut() else {
        return Outcome::Nothing;
    };
    open_in(about, book, context.shared, &layout)
}

/// The same from the reading screen itself, whose book is not in the context.
pub fn open_in(
    about: About,
    book: &mut dyn crate::screens::Book,
    shared: &Shared,
    layout: &Layout,
) -> Outcome {
    let language = book.language().to_owned();
    let Some(sidecar) = book.sidecar() else {
        return Outcome::Nothing;
    };
    let data = shared.sources.data.as_deref();
    let draft = data.map(|data| draft_of(data, sidecar.path(), about.start, about.end));
    let saved = about.note.unwrap_or_default().to_owned();
    let kept = draft.as_deref().and_then(|p| fs::read_to_string(p).ok());
    let words: Vec<&str> = about.words.split_whitespace().collect();
    let mut entry = Entry::new(&language, shared);
    entry.text = kept.clone().unwrap_or_else(|| saved.clone());
    entry.about = format!("“{}”", words.join(" "));
    let mut ui = Ui::new(overlay::look(layout));
    ui.open(Page::TextEntry(Purpose::Note));
    Outcome::Push(Box::new(NoteEditor {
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

    fn end(&mut self) -> Outcome {
        self.done = true;
        if let Some(path) = &self.draft {
            let _ = fs::remove_file(path);
        }
        Outcome::Back
    }

    fn cancel(&mut self) -> Outcome {
        if !self.changed() {
            return self.end();
        }
        self.asking = true;
        Outcome::Redraw(Refresh::Partial)
    }

    fn save(&mut self, context: &mut Context) -> Outcome {
        if !self.changed() {
            return self.end();
        }
        let note = self.entry.text.trim();
        let now = now(&context.shared.settings);
        let Some(sidecar) = context.book.as_deref_mut().and_then(|b| b.sidecar()) else {
            return Outcome::Nothing;
        };
        let note = Some(note).filter(|n| !n.is_empty());
        sidecar.edit_annotation(&self.id, &now, |a| a.set_note(note));
        if sidecar.save().is_err() {
            // Tried again when the book closes; the words stay here too.
            self.keep();
            self.done = true;
            return Outcome::Back;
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
        let damage = context.shared.with_ui(canvas, |c, fonts| {
            ui.render(c, fonts, entry)
                .iter()
                .map(|d| overlay::ours(d.area))
                .collect()
        });
        damage.unwrap_or_default()
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if self.asking {
            self.asking = false;
            return if overlay::delete_button(&context.layout, context.whole()).contains(x, y) {
                self.end()
            } else {
                Outcome::Redraw(Refresh::Partial)
            };
        }
        let panel = Some(Act::Open(Page::Panel));
        if (self.ui.nodes().iter()).any(|n| n.act == panel && n.area.contains(x, y)) {
            return Outcome::Open(Place::QuickPanel);
        }
        match self.ui.tap(x, y, &mut self.entry) {
            Reply::Nothing => Outcome::Nothing,
            Reply::Closed(_) | Reply::Do(Action::NoteCancel) => self.cancel(),
            Reply::Do(Action::Entered(_)) => self.save(context),
            _ => Outcome::Update(Refresh::Partial),
        }
    }

    /// A held finger lists the keyboard's languages, or takes a word.
    fn hold(&mut self, x: i32, y: i32, _: &mut Context) -> Outcome {
        if self.asking {
            return Outcome::Nothing;
        }
        match self.ui.long_press(x, y, &mut self.entry) {
            Reply::Nothing => Outcome::Nothing,
            _ => Outcome::Update(Refresh::Partial),
        }
    }

    fn swipe(&mut self, dy: i32, _: &mut Context) -> Outcome {
        if self.asking {
            return Outcome::Nothing;
        }
        match self.ui.swipe(0, dy) {
            Reply::Nothing => Outcome::Nothing,
            _ => Outcome::Update(Refresh::Partial),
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
    fn pause(&mut self) {
        self.keep();
    }
}
