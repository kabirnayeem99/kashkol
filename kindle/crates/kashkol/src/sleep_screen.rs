//! What the sleep screen shows of reading: the book it is about and the
//! figures of the day and week.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use kashkol_services::stats::Totals;

use crate::clock::CLOCK_SET;
use crate::decorations;
use crate::statistics::{Overview, overview};
use kashkol_services::Workers;

/// How long sleep waits for the figures.
const PATIENCE: Duration = Duration::from_millis(1500);
/// How often the figures are looked for while waiting.
const LOOK: Duration = Duration::from_millis(20);
/// The patterns a setting can name, numbered from 1; 0 takes them in turn.
const PATTERN_COUNT: u32 = 4;
/// The book of the last sleep with one open.
const BOOK: &str = "sleep-book.txt";

/// The open book, remembered for later sleeps, or the one remembered.
pub(crate) fn open_book(current: Option<&Path>, cache: Option<&Path>) -> Option<PathBuf> {
    let file = cache.map(|c| c.join(BOOK));
    if let Some(path) = current {
        let path = path.to_owned();
        if let (Some(file), Some(text)) = (file, path.to_str()) {
            decorations::store(&file, text.as_bytes());
        }
        return Some(path);
    }
    let text = fs::read_to_string(file?).ok()?;
    Some(PathBuf::from(text)).filter(|p| p.is_file())
}

/// Which pattern to draw, from 0: the one the setting names, else the next in
/// turn.
pub(crate) fn pattern(setting: u32, turn: u32) -> usize {
    (match setting {
        n @ 1..=PATTERN_COUNT => n - 1,
        _ => turn % PATTERN_COUNT,
    }) as usize
}

/// The overview's figures, if they come in time and there is something in them.
pub(crate) fn figures(workers: Option<&Workers>, now: i64) -> Option<Overview> {
    let workers = workers?;
    // By a clock that was never set the figures would be another day's.
    if now < CLOCK_SET {
        return None;
    }
    let task = workers.statistics.run(move |recording, _| {
        let found = overview(&recording.statistics, now);
        recording.statistics.release();
        found
    });
    let until = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = task.try_take() {
            return found.ok().filter(|o| !o.empty);
        }
        if Instant::now() >= until {
            task.cancel();
            return None;
        }
        thread::sleep(LOOK);
    }
}

pub(crate) fn counted(count: u64, what: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {what}{s}")
}

pub(crate) fn week(overview: &Overview) -> Totals {
    Totals {
        pages: overview.week.iter().map(|d| d.1.pages).sum(),
        seconds: overview.week.iter().map(|d| d.1.seconds).sum(),
    }
}

#[cfg(test)]
mod tests {
    use kashkol_services::stats::Date;

    use super::*;

    #[test]
    fn the_open_book_is_remembered_for_a_sleep_without_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let book = folder.path().join("made-up.epub");
        std::fs::write(&book, "made up").expect("a book");
        let cache = Some(folder.path());
        assert_eq!(open_book(None, cache), None);
        assert_eq!(open_book(Some(&book), cache), Some(book.clone()));
        assert_eq!(open_book(None, cache), Some(book.clone()));
        std::fs::remove_file(&book).expect("gone");
        assert_eq!(open_book(None, cache), None);
    }

    #[test]
    fn a_pattern_is_the_one_set_or_the_next_in_turn() {
        assert_eq!(pattern(2, 7), 1);
        assert_eq!(pattern(0, 7), 3);
        assert_eq!(pattern(9, 4), 0);
    }

    #[test]
    fn a_week_is_the_sum_of_its_days() {
        let date = Date {
            year: 2026,
            month: 1,
            day: 2,
        };
        let day = |pages, seconds| (date, Totals { pages, seconds });
        let overview = Overview {
            empty: false,
            today: Totals::default(),
            streak: 0,
            books_this_year: 0,
            week: vec![day(3, 60), day(4, 30)],
            week_before: Totals::default(),
        };
        assert_eq!(week(&overview).pages, 7);
        assert_eq!(week(&overview).seconds, 90);
        assert_eq!(counted(1, "page"), "1 page");
        assert_eq!(counted(7, "page"), "7 pages");
        assert!(figures(None, CLOCK_SET).is_none());
    }
}
