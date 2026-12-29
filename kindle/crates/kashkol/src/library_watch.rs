//! What the library keeps an eye on: how long the book being read still takes,
//! and a book found gone from the folder.

use std::path::{Path, PathBuf};

use kashkol_services::stats::partial_md5;
use kashkol_services::{Task, Workers};
use reading_data::Progress;

use crate::catalogue::BookPath;
use crate::cover_cache::CoverCache;

/// The book as it was asked about: its path, when it was read and how far.
pub(crate) type BookState = (BookPath, i64, Progress);

/// The seconds left in a book, worked out off the event loop.
#[derive(Default)]
pub(crate) struct TimeLeft {
    /// The time being asked for, and of which book.
    waiting: Option<(BookPath, Task<Option<u64>, ()>)>,
    asked: Option<BookState>,
}

impl TimeLeft {
    /// Has it worked out, once for each state of the book at `index`.
    pub(crate) fn ask(
        &mut self,
        workers: Option<&Workers>,
        books: &[PathBuf],
        index: usize,
        state: BookState,
    ) {
        let Some(workers) = workers else {
            return;
        };
        if self.asked.as_ref() == Some(&state) {
            return;
        }
        let Some(file) = books.get(index).cloned() else {
            return;
        };
        let progress = state.2;
        let task = workers.statistics.run(move |recording, _| {
            let md5 = partial_md5(&file).ok()?;
            recording.statistics.left_of(&md5, progress).ok().flatten()
        });
        self.waiting = Some((state.0.clone(), task));
        self.asked = Some(state);
    }

    /// Takes an answer into the list. True if it changed what is shown.
    pub(crate) fn take(&mut self, covers: &mut CoverCache) -> bool {
        let Some((book, task)) = &self.waiting else {
            return false;
        };
        let Some(seconds) = task.try_take() else {
            return false;
        };
        let changed = covers.library.set_time_left(book, seconds);
        self.waiting = None;
        changed
    }
}

/// A book found gone, for which the folder was asked to be read again.
#[derive(Default)]
pub(crate) struct Gone(Option<PathBuf>);

impl Gone {
    /// Asks for the folder to be read again, once, if `book` is not there.
    pub(crate) fn look(&mut self, covers: &mut CoverCache, book: &Path) {
        if self.0.as_deref() != Some(book) && !book.is_file() {
            self.0 = Some(book.to_owned());
            covers.library.check(false);
        }
    }
}
