//! Records reading time while a book is read, in Kashkol's own copy of the
//! statistics database, in KOReader's format. Every call returns at once; the
//! database is used on the statistics service's thread, and each write is one
//! transaction, so it stays whole if the power goes.

use std::path::{Path, PathBuf};

use kashkol_services::reading_data::PageNumber;
use kashkol_services::stats::{Book, Seen, partial_md5};
use kashkol_services::{Lane, Recording, Task};

/// The database's name in Kashkol's data folder.
pub const DATABASE: &str = reading_data::store_layout::STATISTICS;

/// A clock showing an earlier time than this has never been set, and reading
/// is not recorded by it.
const CLOCK_SET: i64 = 1_700_000_000;

/// The answer of a call: what went wrong, in words for the log.
pub type Done = Task<Result<(), String>, ()>;

/// What names a book, as KOReader names it.
#[derive(Clone, Debug, Default)]
pub struct BookDetails {
    pub title: Option<String>,
    /// One on each line.
    pub authors: Option<String>,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub language: Option<String>,
    /// The checksums the file had before it was replaced.
    pub before: Vec<String>,
}

fn stats_book(path: &Path, details: BookDetails) -> std::io::Result<Book> {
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

/// Makes one entry of those that are surely of one book, if that was not done
/// for Kashkol's copy of the statistics yet. KOReader's is never touched.
pub fn merge_duplicates(lane: &Lane<Recording>, data: PathBuf) -> Done {
    run(lane, move |r| {
        let present = |md5: &str| {
            reading_data::book_of_fingerprint(&data, md5)
                .is_some_and(|book| partial_md5(&book).is_ok_and(|now| now == md5))
        };
        let merged = r.statistics.merge_duplicates(&present);
        if let Ok(Some(m)) = &merged {
            eprintln!(
                "statistics: {} entries before, {} after, {} titles left apart",
                m.records_before,
                m.records_after,
                m.doubtful.len()
            );
        }
        merged.map(drop).map_err(|e| {
            eprintln!("statistics not merged: {e}");
            e.to_string()
        })
    })
}

/// A book was opened, `pages` long as it is laid out now, at `page` (from 0).
pub fn open(
    lane: &Lane<Recording>,
    path: PathBuf,
    details: BookDetails,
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
        r.turn(PageNumber::of_index(page), now)
            .and(left)
            .and(moved.map(drop))
            .and(entered)
            .map_err(|e| e.to_string())
    })
}

/// Tells of a book what was seen of it while its pages could not be counted.
/// The page still in view at the end of `log` is taken up as the one that is
/// open, from the time it came into view. `file`, where the log is kept, goes
/// once the rest is written.
pub fn replay(
    lane: &Lane<Recording>,
    path: PathBuf,
    details: BookDetails,
    pages: u32,
    log: Vec<(i64, Seen)>,
    file: Option<PathBuf>,
    now: i64,
) -> Done {
    run(lane, move |r| {
        if now < CLOCK_SET {
            return Ok(());
        }
        let before = details.before.clone();
        let book = stats_book(&path, details).map_err(|e| e.to_string())?;
        let left = r.leave(now);
        let moved = r.statistics.adopt(&before, &book, pages);
        let (visits, unended) = r.statistics.visits(&log);
        let recorded = r.statistics.record(&book, pages, &visits, now);
        if recorded.is_ok()
            && let Some(file) = file
        {
            // Left behind, it is told again, and adds nothing.
            let _ = std::fs::remove_file(file);
        }
        let mut taken_up = Ok(());
        if let Some(open) = unended {
            taken_up = r
                .enter(book, pages, open.start)
                .and(r.turn(PageNumber(open.page), open.start));
            if let (Some(since), Some((_, session))) = (open.paused, r.session()) {
                session.pause(since);
            }
        }
        recorded
            .and(left)
            .and(moved.map(drop))
            .and(taken_up)
            .map_err(|e| e.to_string())
    })
}

/// The reader shows `page` (from 0).
pub fn turn(lane: &Lane<Recording>, page: u32, now: i64) -> Done {
    run(lane, move |r| {
        if now < CLOCK_SET {
            return Ok(());
        }
        r.turn(PageNumber::of_index(page), now)
            .map_err(|e| e.to_string())
    })
}

/// Seconds left for so many pages of the chapter and of the book, at the pace
/// this book is read; nothing while there is too little to tell it by.
pub fn time_left(lane: &Lane<Recording>, chapter: u32, book: u32) -> Task<Option<(u64, u64)>, ()> {
    lane.run(move |r, _| {
        let (statistics, session) = r.session()?;
        let pace = statistics.pace(session).ok().flatten()?;
        let seconds = |pages: u32| (f64::from(pages) * pace).round() as u64;
        Some((seconds(chapter), seconds(book)))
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
