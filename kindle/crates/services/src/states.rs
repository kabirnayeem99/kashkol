//! What each lane holds.

use crate::lane::State;
use kashkol_lookup::Dictionaries;
use kashkol_reading_data::{PageNumber, ReadingRecord, RecordFolders};
use kashkol_stats::{Session, Settings, Statistics};
use kashkol_subjects::{Override, Subjects};
use kashkol_wiki::Wikipedia;
use std::path::{Path, PathBuf};

/// Sessions and books that could not be written are kept, this many at most.
const UNSAVED: usize = 4;

fn keep<T>(unsaved: &mut Vec<T>, item: T) {
    if unsaved.len() == UNSAVED {
        unsaved.remove(0);
    }
    unsaved.push(item);
}

pub struct DictionaryState {
    folder: PathBuf,
    open: Option<Dictionaries>,
}

impl DictionaryState {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self { folder, open: None }
    }
}

impl State for DictionaryState {
    type Target = Dictionaries;
    type Token = kashkol_lookup::Cancel;

    fn target(&mut self) -> &mut Dictionaries {
        self.open
            .get_or_insert_with(|| Dictionaries::new(&self.folder))
    }

    fn release(&mut self) -> Result<(), String> {
        self.open = None;
        Ok(())
    }
}

/// The reading statistics and the book being read.
pub struct Recording {
    pub statistics: Statistics,
    session: Option<Session>,
    unsaved: Vec<Session>,
}

impl Recording {
    pub(crate) fn new(path: &Path, settings: Settings) -> Self {
        Self {
            statistics: Statistics::new(path, settings),
            session: None,
            unsaved: Vec::new(),
        }
    }

    /// A book was opened; the one before is left first. Recording starts even
    /// if that one could not be written yet.
    pub fn enter(
        &mut self,
        book: kashkol_stats::Book,
        pages: u32,
        now: i64,
    ) -> Result<(), kashkol_stats::Error> {
        let left = self.leave(now);
        self.session = Some(self.statistics.start(book, pages, now));
        left
    }

    /// The reader shows `page`. Writes when it is time to.
    pub fn turn(&mut self, page: PageNumber, now: i64) -> Result<(), kashkol_stats::Error> {
        if let Some(session) = &mut self.session
            && session.turn(page.0, now)
        {
            self.statistics.flush(session, now)?;
        }
        Ok(())
    }

    /// For the estimates, and to pause, resume or change the open session.
    pub fn session(&mut self) -> Option<(&mut Statistics, &mut Session)> {
        let session = self.session.as_mut()?;
        Some((&mut self.statistics, session))
    }

    /// Before the device sleeps. [`Session::resume`] takes it up again.
    pub fn sleep(&mut self, now: i64) -> Result<(), kashkol_stats::Error> {
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        session.pause(now);
        self.statistics.flush(session, now)
    }

    /// The book was closed.
    pub fn leave(&mut self, now: i64) -> Result<(), kashkol_stats::Error> {
        if let Some(mut session) = self.session.take() {
            session.close(now);
            keep(&mut self.unsaved, session);
        }
        self.write_left(now)
    }

    fn write_left(&mut self, now: i64) -> Result<(), kashkol_stats::Error> {
        let mut result = Ok(());
        let statistics = &mut self.statistics;
        self.unsaved
            .retain_mut(|session| match statistics.flush(session, now) {
                Ok(()) => false,
                Err(error) => {
                    result = Err(error);
                    true
                }
            });
        result
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

impl State for Recording {
    type Target = Self;
    type Token = ();

    fn target(&mut self) -> &mut Self {
        self
    }

    /// The open book stays open: what was read of it is written.
    fn release(&mut self) -> Result<(), String> {
        let now = now();
        let open = match &mut self.session {
            Some(session) => self.statistics.flush(session, now),
            None => Ok(()),
        };
        let left = self.write_left(now);
        self.statistics.release();
        open.and(left).map_err(|error| error.to_string())
    }

    fn close(&mut self) -> Result<(), String> {
        let result = self.leave(now());
        self.statistics.release();
        result.map_err(|error| error.to_string())
    }
}

/// The reading data in Kashkol's own store, and the book at hand.
pub struct RecordStore {
    data: PathBuf,
    folders: Option<RecordFolders>,
    record: Option<ReadingRecord>,
    unsaved: Vec<ReadingRecord>,
}

impl RecordStore {
    pub(crate) fn new(data: PathBuf) -> Self {
        Self {
            data,
            folders: None,
            record: None,
            unsaved: Vec::new(),
        }
    }

    pub fn folders(&mut self) -> &RecordFolders {
        self.folders
            .get_or_insert_with(|| RecordFolders::own(&self.data))
    }

    /// The reading data of the book at `path`, read once and then kept. The
    /// book before is saved; if that fails its changes are kept for later.
    pub fn record(&mut self, path: &str) -> kashkol_reading_data::Result<&mut ReadingRecord> {
        if self.record.as_ref().is_some_and(|book| book.path() != path) {
            let _ = self.leave();
        }
        let book = match self.record.take() {
            Some(book) => book,
            None => match self.unsaved.iter().position(|b| b.path() == path) {
                Some(at) => self.unsaved.remove(at),
                None => self.folders().open(path)?,
            },
        };
        Ok(self.record.insert(book))
    }

    /// Saves and forgets the book at hand, and tries again what failed before.
    pub fn leave(&mut self) -> kashkol_reading_data::Result<()> {
        if let Some(book) = self.record.take() {
            keep(&mut self.unsaved, book);
        }
        let mut result = Ok(());
        self.unsaved.retain_mut(|book| match book.save() {
            Ok(_) => false,
            Err(error) => {
                result = Err(error);
                true
            }
        });
        result
    }
}

impl State for RecordStore {
    type Target = Self;
    type Token = ();

    fn target(&mut self) -> &mut Self {
        self
    }

    fn release(&mut self) -> Result<(), String> {
        self.folders = None;
        self.leave().map_err(|error| error.to_string())
    }
}

pub struct Web {
    version: String,
    open: Option<Wikipedia>,
}

impl Web {
    pub(crate) fn new(version: String) -> Self {
        Self {
            version,
            open: None,
        }
    }
}

impl State for Web {
    type Target = Wikipedia;
    type Token = kashkol_wiki::Cancel;

    fn target(&mut self) -> &mut Wikipedia {
        self.open
            .get_or_insert_with(|| Wikipedia::new(&self.version))
    }

    fn release(&mut self) -> Result<(), String> {
        self.open = None;
        Ok(())
    }
}

/// The subjects of the books the app has told of.
pub struct SubjectIndex {
    pub subjects: Subjects,
    /// Set by the app once it has added its books. A release empties the
    /// index, and this is `false` again.
    pub filled: bool,
}

pub struct SubjectState {
    overrides: Vec<(String, Override)>,
    open: Option<SubjectIndex>,
}

impl SubjectState {
    pub(crate) fn new(overrides: Vec<(String, Override)>) -> Self {
        Self {
            overrides,
            open: None,
        }
    }
}

impl State for SubjectState {
    type Target = SubjectIndex;
    type Token = ();

    fn target(&mut self) -> &mut SubjectIndex {
        self.open.get_or_insert_with(|| SubjectIndex {
            subjects: Subjects::new(self.overrides.iter().cloned()),
            filled: false,
        })
    }

    fn release(&mut self) -> Result<(), String> {
        self.open = None;
        Ok(())
    }
}
