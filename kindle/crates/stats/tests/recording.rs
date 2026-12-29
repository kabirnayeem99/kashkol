//! What a session writes, and the questions about it.

mod common;

use common::{Folder, NOW};
use kashkol_reading_data::Progress;
use kashkol_stats::{Book, Settings, Statistics, partial_md5};
use rusqlite::Connection;

fn open(folder: &Folder) -> Statistics {
    Statistics::new(&folder.database(), Settings::default())
}

fn book() -> Book {
    Book {
        title: "Made Up".into(),
        authors: Some("Nobody".into()),
        md5: "1".repeat(32),
        series: Some("Few".into()),
        series_index: Some("2".into()),
        ..Book::default()
    }
}

fn rows(folder: &Folder) -> Vec<(u32, i64, u32, u32)> {
    let db = Connection::open(folder.database()).unwrap();
    let mut query = db
        .prepare("SELECT page, start_time, duration, total_pages FROM page_stat_data ORDER BY start_time")
        .unwrap();
    let rows = query
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn a_session_in_batches() {
    let folder = Folder::new("session");
    let mut stats = open(&folder);
    let mut session = stats.start(book(), 10, NOW);
    assert_eq!(stats.time_left(&mut session, 2).unwrap(), 120);
    assert!(!session.turn(1, NOW));
    assert!(!session.turn(2, NOW + 30));
    // Too short to count; then longer than the most counted.
    assert!(!session.turn(3, NOW + 32));
    // Five minutes have gone by.
    assert!(session.turn(4, NOW + 1032));
    assert_eq!(stats.time_left(&mut session, 2).unwrap(), 150);
    // Half a minute of page 4, then asleep.
    session.pause(NOW + 1062);
    assert!(rows(&folder).is_empty());
    stats.flush(&mut session, NOW + 1062).unwrap();
    assert_eq!(rows(&folder), [(1, NOW, 30, 10), (3, NOW + 32, 120, 10)]);
    session.resume(NOW + 9000);
    assert!(session.turn(5, NOW + 9010));
    session.close(NOW + 9030);
    session.set_annotations(3, 1);
    stats.flush(&mut session, NOW + 9030).unwrap();
    assert_eq!(
        rows(&folder)[2..],
        [(4, NOW + 1032 + 7938, 40, 10), (5, NOW + 9010, 20, 10)]
    );

    let found = stats.book(session.book_id().unwrap()).unwrap().unwrap();
    assert_eq!((found.seconds, found.pages_read, found.pages), (210, 4, 10));
    assert_eq!((found.highlights, found.notes), (Some(3), Some(1)));
    assert_eq!(found.first_read, Some(NOW));

    // The same book again: the same row, with its average.
    let mut again = stats.start(book(), 10, NOW + 10_000);
    assert_eq!(stats.seconds_per_page(&mut again).unwrap(), 52.5);
    assert_eq!(again.book_id(), session.book_id());
    let other = Book {
        md5: "2".repeat(32),
        ..book()
    };
    let mut other = stats.start(other, 10, NOW);
    assert_eq!(stats.time_left(&mut other, 1).unwrap(), 60);
    assert_eq!(other.book_id(), None);
}

#[test]
fn fifty_pages_or_five_minutes_make_a_flush_due() {
    let folder = Folder::new("due");
    let stats = open(&folder);
    let mut session = stats.start(book(), 100, NOW);
    let due: Vec<u32> = (1..=51)
        .filter(|&p| session.turn(p, NOW + i64::from(p)))
        .collect();
    assert_eq!(due, [51]);
    let mut session = stats.start(book(), 100, NOW);
    assert!(!session.turn(1, NOW + 299));
    assert!(session.turn(2, NOW + 300));
}

#[test]
fn a_page_read_again_is_not_a_new_page() {
    let folder = Folder::new("again");
    let mut stats = open(&folder);
    let mut session = stats.start(book(), 10, NOW);
    // Pages 1 and 2, and two days later 1 and 2 again, and 3.
    let later = NOW + 2 * 86_400;
    let _ = session.turn(1, NOW);
    let _ = session.turn(2, NOW + 60);
    session.pause(NOW + 90);
    session.resume(later);
    let _ = session.turn(1, later + 10);
    let _ = session.turn(2, later + 20);
    let _ = session.turn(3, later + 60);
    let _ = session.turn(4, later + 120);
    session.close(later + 150);
    stats.flush(&mut session, later + 150).unwrap();
    let id = session.book_id().unwrap();
    let new = stats.book_new_pages(id).unwrap();
    let found = stats.book(id).unwrap().unwrap();
    assert_eq!(new.len(), 2, "{new:?}");
    assert_eq!(new.iter().map(|d| d.1).sum::<u64>(), found.pages_read);
    let days = stats.book_days(id).unwrap();
    assert!(days.iter().map(|d| d.1.pages).sum::<u64>() > found.pages_read);
}

#[test]
fn a_new_layout_is_rescaled() {
    let folder = Folder::new("layout");
    let mut stats = open(&folder);
    let mut session = stats.start(book(), 10, NOW);
    let _ = session.turn(5, NOW);
    let _ = session.turn(6, NOW + 60);
    stats.flush(&mut session, NOW + 60).unwrap();
    session.set_pages(20);
    session.close(NOW + 100);
    stats.flush(&mut session, NOW + 100).unwrap();
    let found = stats.book(session.book_id().unwrap()).unwrap().unwrap();
    // Page 5 of 10 is pages 9 and 10 of 20.
    assert_eq!((found.pages, found.pages_read, found.seconds), (20, 3, 100));
}

#[test]
fn days_streaks_weeks_and_finished_books() {
    let folder = Folder::new("days");
    let mut stats = open(&folder);
    let date = stats.date_of(NOW).unwrap();
    let noon = stats.start_of(date).unwrap() + 12 * 3600;
    let day = |ago: i64| noon - ago * 86_400;
    // Three days in a row long ago, then yesterday and today.
    for ago in [20, 19, 18, 7, 1, 0] {
        let mut session = stats.start(book(), 4, day(ago));
        for page in 1..=3 {
            let _ = session.turn(page, day(ago) + i64::from(page) * 10);
        }
        if ago == 0 {
            let _ = session.turn(4, day(ago) + 40);
        }
        session.close(day(ago) + 50);
        stats.flush(&mut session, day(ago) + 50).unwrap();
    }
    let streak = stats.streak(noon).unwrap();
    assert_eq!((streak.current, streak.longest), (2, 3));
    assert_eq!(stats.streak(day(-1)).unwrap().current, 2);
    assert_eq!(stats.streak(day(-2)).unwrap().current, 0);

    let today = stats.today(noon).unwrap();
    assert_eq!((today.pages, today.seconds), (4, 40));
    // The same weekday last week was read at noon.
    let by_now = |time| stats.week(time).unwrap().last_week_by_now.seconds;
    assert_eq!((by_now(noon - 3600), by_now(noon + 3600)), (0, 40));
    assert!(stats.week(noon).unwrap().last_week.seconds >= 40);
    let finished = stats.finished(date.year).unwrap();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].day, date);
    assert!(stats.finished(date.year + 1).unwrap().is_empty());
    assert_eq!(stats.books().unwrap()[0].seconds, 240);
}

#[test]
fn day_starts_at_the_set_hour() {
    let folder = Folder::new("hour");
    let settings = Settings {
        day_start: 4 * 3600,
        ..Settings::default()
    };
    let mut stats = Statistics::new(&folder.database(), settings);
    let date = stats.date_of(NOW).unwrap();
    let start = stats.start_of(date).unwrap();
    // One visit just before the day starts, one just after.
    let mut session = stats.start(book(), 10, start - 100);
    let _ = session.turn(1, start - 100);
    let _ = session.turn(2, start - 50);
    let _ = session.turn(3, start + 10);
    let _ = session.turn(4, start + 30);
    stats.flush(&mut session, start + 30).unwrap();
    assert!(stats.date_of(start - 1).unwrap() < date);
    assert_eq!(stats.today(start + 100).unwrap().seconds, 20);
    assert_eq!(stats.streak(start + 100).unwrap().current, 2);
}

#[test]
fn partial_md5_samples_as_koreader_does() {
    let folder = Folder::new("md5");
    let path = folder.0.join("file");
    std::fs::write(&path, b"abc").unwrap();
    assert_eq!(
        partial_md5(&path).unwrap(),
        "900150983cd24fb0d6963f7d28e17f72"
    );
}

#[test]
fn nothing_is_touched_until_needed_and_all_can_be_released() {
    let folder = Folder::new("lazy");
    let mut stats = open(&folder);
    let mut session = stats.start(book(), 10, NOW);
    let _ = session.turn(1, NOW);
    let _ = session.turn(2, NOW + 20);
    stats.release();
    assert!(!folder.database().exists(), "page turns need no database");
    stats.flush(&mut session, NOW + 20).unwrap();
    stats.release();
    let _ = session.turn(3, NOW + 50);
    assert_eq!(stats.time_left(&mut session, 1).unwrap(), 25);
    stats.flush(&mut session, NOW + 50).unwrap();
    stats.release();
    assert_eq!(rows(&folder).len(), 2);
    assert_eq!(stats.books().unwrap()[0].seconds, 50);
}

/// Turns through `pages` pages, a minute on each.
fn read(session: &mut kashkol_stats::Session, pages: u32) {
    for page in 1..=pages + 1 {
        let _ = session.turn(page, NOW + 60 * i64::from(page));
    }
}

#[test]
fn few_quick_pages_tell_no_pace() {
    let folder = Folder::new("few");
    let mut stats = open(&folder);
    let mut session = stats.start(book(), 100, NOW);
    for page in 1..=6 {
        let _ = session.turn(page, NOW + 6 * i64::from(page));
    }
    assert_eq!(stats.pace(&mut session).unwrap(), None);
    stats.flush(&mut session, NOW + 36).unwrap();
    assert_eq!(stats.pace_of(session.book_id().unwrap()).unwrap(), None);
    // The same pages again are not other ones.
    let mut again = stats.start(book(), 100, NOW + 100);
    for turn in 0..40 {
        let _ = again.turn(1 + turn % 6, NOW + 100 + 6 * i64::from(turn));
    }
    assert_eq!(stats.pace(&mut again).unwrap(), None);
}

#[test]
fn twenty_pages_tell_a_pace() {
    let folder = Folder::new("twenty");
    let mut stats = open(&folder);
    let mut session = stats.start(book(), 100, NOW);
    read(&mut session, 19);
    assert_eq!(stats.pace(&mut session).unwrap(), None);
    let _ = session.turn(21, NOW + 60 * 21);
    assert_eq!(stats.pace(&mut session).unwrap(), Some(60.0));
    stats.flush(&mut session, NOW + 2000).unwrap();
    let id = session.book_id().unwrap();
    assert_eq!(stats.pace_of(id).unwrap(), Some(60.0));
    // A quarter read: 75 pages of 100 are left.
    assert_eq!(
        stats.left_of(&book().md5, Progress(250)).unwrap(),
        Some(4500)
    );
    assert_eq!(stats.left_of("unknown", Progress(250)).unwrap(), None);
    let mut again = stats.start(book(), 100, NOW + 3000);
    assert_eq!(stats.pace(&mut again).unwrap(), Some(60.0));
}

#[test]
fn an_older_record_of_the_book_lends_its_pace() {
    let folder = Folder::new("older");
    let mut stats = open(&folder);
    let mut old = stats.start(book(), 100, NOW);
    read(&mut old, 25);
    stats.flush(&mut old, NOW + 3000).unwrap();
    let recorded = rows(&folder);

    // The file changed: another fingerprint, and twice the pages.
    let changed = Book {
        md5: "2".repeat(32),
        ..book()
    };
    let mut new = stats.start(changed.clone(), 200, NOW + 4000);
    assert_eq!(stats.pace(&mut new).unwrap(), Some(30.0));
    assert_eq!(rows(&folder), recorded, "only read");
    // Its own few quick pages do not count against that.
    let _ = new.turn(1, NOW + 4000);
    let _ = new.turn(2, NOW + 4006);
    let _ = new.turn(3, NOW + 4012);
    stats.flush(&mut new, NOW + 4012).unwrap();
    assert_eq!(stats.pace(&mut new).unwrap(), Some(30.0));
    let id = new.book_id().unwrap();
    assert_eq!(stats.pace_of(id).unwrap(), Some(30.0));

    let other = Book {
        authors: Some("Someone Else".into()),
        ..changed
    };
    let mut other = stats.start(other, 200, NOW + 5000);
    assert_eq!(stats.pace(&mut other).unwrap(), None);
}
