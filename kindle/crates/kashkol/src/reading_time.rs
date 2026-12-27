//! Records reading time while a book is read, in Kashkol's own copy of the
//! statistics database, in KOReader's format. Every call returns at once; the
//! database is used on the statistics service's thread, and each write is one
//! transaction, so it stays whole if the power goes.

use std::path::{Path, PathBuf};

use kashkol_services::stats::{Book, partial_md5};
use kashkol_services::{Lane, Recording, Task};

/// The database's name in Kashkol's data folder.
pub const DATABASE: &str = "statistics.sqlite3";

/// A clock showing an earlier time than this has never been set, and reading
/// is not recorded by it.
const CLOCK_SET: i64 = 1_700_000_000;

/// The answer of a call: what went wrong, in words for the log.
pub type Done = Task<Result<(), String>, ()>;

/// What names a book, as KOReader names it.
#[derive(Clone, Debug, Default)]
pub struct Details {
    pub title: Option<String>,
    /// One on each line.
    pub authors: Option<String>,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub language: Option<String>,
    /// The checksums the file had before it was replaced.
    pub before: Vec<String>,
}

fn stats_book(path: &Path, details: Details) -> std::io::Result<Book> {
    let stem = || path.file_stem().map(|n| n.to_string_lossy().into_owned());
    Ok(Book {
        title: details
            .title
            .filter(|t| !t.is_empty())
            .or_else(stem)
            .unwrap_or_default(),
        authors: details.authors.filter(|a| !a.is_empty()),
        md5: partial_md5(path)?,
        series: details.series,
        series_index: details.series_index,
        language: details.language,
        paged: path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf")),
    })
}

fn run(
    lane: &Lane<Recording>,
    job: impl FnOnce(&mut Recording) -> Result<(), String> + Send + 'static,
) -> Done {
    lane.run(move |recording, _| job(recording))
}

/// A book was opened, `pages` long as it is laid out now, at `page` (from 0).
pub fn open(
    lane: &Lane<Recording>,
    path: PathBuf,
    details: Details,
    pages: u32,
    page: u32,
    now: i64,
) -> Done {
    run(lane, move |r| {
        if now < CLOCK_SET {
            return r.leave(now).map_err(|e| e.to_string());
        }
        let before = details.before.clone();
        let book = stats_book(&path, details).map_err(|e| e.to_string())?;
        // What the book before still holds is written first: it may be of
        // this one.
        let left = r.leave(now);
        // A failure leaves the old entry, to be moved another time.
        let moved = r.statistics.adopt(&before, &book, pages);
        let entered = r.enter(book, pages, now);
        r.turn(page.saturating_add(1), now)
            .and(left)
            .and(moved.map(drop))
            .and(entered)
            .map_err(|e| e.to_string())
    })
}

/// The reader shows `page` (from 0).
pub fn turn(lane: &Lane<Recording>, page: u32, now: i64) -> Done {
    run(lane, move |r| {
        if now < CLOCK_SET {
            return Ok(());
        }
        r.turn(page.saturating_add(1), now)
            .map_err(|e| e.to_string())
    })
}

/// Before sleep: what was read is written.
pub fn sleep(lane: &Lane<Recording>, now: i64) -> Done {
    run(lane, move |r| r.sleep(now).map_err(|e| e.to_string()))
}

/// Something lies over the page (a panel, a menu): no time is counted until
/// [`resume`].
pub fn pause(lane: &Lane<Recording>, now: i64) -> Done {
    run(lane, move |r| {
        if let Some((_, session)) = r.session() {
            session.pause(now);
        }
        Ok(())
    })
}

/// The page is in view again, after [`pause`] or [`sleep`].
pub fn resume(lane: &Lane<Recording>, now: i64) -> Done {
    run(lane, move |r| {
        if let Some((_, session)) = r.session() {
            session.resume(now);
        }
        Ok(())
    })
}

/// The book was closed.
pub fn close(lane: &Lane<Recording>, now: i64) -> Done {
    run(lane, move |r| r.leave(now).map_err(|e| e.to_string()))
}
