//! What the settings' Library page does: looking through the books folder
//! again, in the background, with its progress shown.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ui::data::{Key, Value};

use crate::catalogue::Control;
use crate::cover_cache::CoverCache;
use crate::device::events::Post;
use crate::library::LibraryScanned;
use crate::view::books_count;

/// Time to show how far the check is.
pub(crate) struct Tick;

/// How often: each time is a refresh of the panel.
const TICK: Duration = Duration::from_secs(1);

/// What [`Key::Scanning`] says.
const IDLE: i64 = 0;
const UPDATING: i64 = 1;
const REBUILDING: i64 = 2;

/// What a finished check says under its button.
fn outcome(unavailable: bool, books: usize) -> String {
    if unavailable {
        "The books folder cannot be read.".into()
    } else {
        books_count(books)
    }
}

/// A check asked for on this page.
struct Running {
    rebuild: bool,
    control: Arc<Control>,
    /// The ticks stop when this goes.
    _alive: Arc<()>,
}

#[derive(Default)]
pub(crate) struct LibraryUpdate {
    running: Option<Running>,
    /// What the last one came to.
    note: String,
}

impl LibraryUpdate {
    pub(crate) fn running(&self) -> bool {
        self.running.is_some()
    }

    pub(crate) fn get(&self, key: Key) -> Value<'_> {
        let running = self.running.as_ref();
        let count =
            |of: fn(&Control) -> usize| Value::Int(running.map_or(0, |r| of(&r.control)) as i64);
        match key {
            Key::Scanning => Value::Int(running.map_or(IDLE, |r| match r.rebuild {
                true => REBUILDING,
                false => UPDATING,
            })),
            Key::ScanDone => count(|c| c.done.load(std::sync::atomic::Ordering::Relaxed)),
            Key::ScanTotal => count(|c| c.total.load(std::sync::atomic::Ordering::Relaxed)),
            Key::LibraryNote => Value::Text(&self.note),
            _ => Value::None,
        }
    }

    /// Starts a check now, in place of any that runs. A rebuild reads every
    /// book again and makes every cover anew; nothing about reading is
    /// touched.
    pub(crate) fn start(&mut self, rebuild: bool, covers: &mut CoverCache, post: &Post) {
        covers.library.cancel();
        if rebuild {
            covers.clear_cache();
        }
        covers.library.check(rebuild);
        let done = post.clone();
        covers.library.start(move || done.send(LibraryScanned));
        let Some(control) = covers.library.control() else {
            return;
        };
        let alive = Arc::new(());
        let (watch, post) = (Arc::downgrade(&alive), post.clone());
        thread::spawn(move || {
            while watch.upgrade().is_some() {
                thread::sleep(TICK);
                if watch.upgrade().is_some() {
                    post.send(Tick);
                }
            }
        });
        self.note.clear();
        self.running = Some(Running {
            rebuild,
            control,
            _alive: alive,
        });
    }

    /// Stops it and keeps the list as it was.
    pub(crate) fn cancel(&mut self, covers: &mut CoverCache) {
        if self.running.take().is_some() {
            covers.library.cancel();
        }
    }

    /// Notes that the check has ended; true if it just did.
    pub(crate) fn ended(&mut self, covers: &mut CoverCache) -> bool {
        if self.running.is_none() {
            return false;
        }
        // The library screen, which is below, may not have taken it.
        covers.take_check();
        if covers.library.control().is_some() {
            return false;
        }
        self.running = None;
        let library = &covers.library;
        self.note = outcome(library.unavailable, library.catalogue.books.len());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_shown_while_no_check_runs() {
        let update = LibraryUpdate::default();
        assert!(!update.running());
        for key in [Key::Scanning, Key::ScanDone, Key::ScanTotal] {
            assert_eq!(update.get(key), Value::Int(IDLE), "{key:?}");
        }
        assert_eq!(update.get(Key::LibraryNote), Value::Text(""));
    }

    #[test]
    fn a_finished_check_says_how_many_books_or_why_not() {
        assert_eq!(outcome(true, 3), "The books folder cannot be read.");
        assert_eq!(outcome(false, 3), books_count(3));
    }
}
