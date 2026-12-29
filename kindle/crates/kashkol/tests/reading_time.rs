//! A reading session from opening to closing: it is recorded in Kashkol's own
//! database, the statistics pages show it, and KOReader's folder is left as it
//! was, byte for byte.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use kashkol::reader::reading_time::{self, BookDetails, DATABASE};
use kashkol::settings::Writer;
use kashkol::statistics;
use kashkol_services::stats::{Date, Seen, Settings};
use kashkol_services::{Config, Workers};
use reading_data::AppSettings;

/// 2025-06-13, a Friday, at noon UTC.
const NOW: i64 = 1_749_816_000;

fn tree(folder: &Path, into: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            tree(&path, into);
        } else {
            into.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
}

fn services(data: &Path) -> Workers {
    Workers::new(Config {
        dictionaries: data.join("dictionaries"),
        statistics: data.join(DATABASE),
        statistics_settings: Settings::default(),
        data: data.to_owned(),
        app_version: "test".into(),
        subject_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(|| {}),
    })
}

#[test]
fn a_session_is_recorded_and_koreader_is_left_as_it_was() {
    let root = std::env::temp_dir().join(format!("kashkol-time-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (data, koreader) = (root.join("kashkol"), root.join("koreader"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(koreader.join("settings")).unwrap();
    fs::write(koreader.join("settings.reader.lua"), "return {}\n").unwrap();
    fs::write(koreader.join("settings/statistics.sqlite3"), "theirs").unwrap();
    let book = koreader.join("Walden.epub");
    fs::write(&book, vec![7u8; 5000]).unwrap();
    let mut before = BTreeMap::new();
    tree(&koreader, &mut before);

    let services = services(&data);
    let lane = &services.statistics;
    let details = BookDetails {
        title: Some("Walden".into()),
        authors: Some("Henry David Thoreau".into()),
        language: Some("en".into()),
        ..BookDetails::default()
    };
    let done = |task: reading_time::Done| task.wait().unwrap().unwrap();
    done(reading_time::open(lane, book, details, 100, 0, NOW));
    done(reading_time::turn(lane, 1, NOW + 60));
    done(reading_time::sleep(lane, NOW + 90));
    done(reading_time::resume(lane, NOW + 5000));
    done(reading_time::turn(lane, 2, NOW + 5030));
    // A clock that has gone back to before it was ever set records nothing.
    done(reading_time::turn(lane, 3, 100));
    done(reading_time::close(lane, NOW + 5090));

    let (overview, calendar, books, times, page) = lane
        .run(|r, _| {
            let s = &r.statistics;
            let now = NOW + 6000;
            let overview = statistics::overview(s, now).unwrap();
            let calendar = statistics::calendar(s, now, 0).unwrap();
            let books = statistics::books(s, now).unwrap();
            let times = statistics::times(s, now).unwrap();
            let page = statistics::book(s, books.books[0].id, now)
                .unwrap()
                .unwrap();
            r.statistics.release();
            (overview, calendar, books, times, page)
        })
        .wait()
        .unwrap();
    // 60 s on the first page, 60 on the second (30 before sleep and 30 after),
    // 60 on the third.
    assert_eq!((overview.today.pages, overview.today.seconds), (3, 180));
    assert_eq!((overview.streak, overview.empty), (1, false));
    assert_eq!(overview.week.len(), 7);
    let day = usize::from(calendar.today.unwrap()) - 1;
    assert_eq!((calendar.days.len(), calendar.days[day].shade), (30, 1));
    assert_eq!(books.languages, [100, 0, 0]);
    assert_eq!(books.books[0].speed, 60);
    assert_eq!(times.months.len(), 12);
    assert_eq!(times.best_month.unwrap().1.pages, 3);
    assert_eq!((page.percent, page.seconds_a_page), (3, 60));
    // Three pages are too few to tell the time left by.
    assert_eq!((page.seconds_left, page.finish), (0, None));
    assert!(services.close().is_empty());

    let writer = Writer::default();
    let mut settings = AppSettings::default();
    settings.light = 3;
    writer.save(&data.join("settings.txt"), &settings);
    assert!(writer.flush(Duration::from_secs(5)));

    let mut after = BTreeMap::new();
    tree(&koreader, &mut after);
    assert!(before == after, "KOReader's folder changed");
    assert!(data.join(DATABASE).is_file());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn panels_and_too_short_or_long_pages_are_counted_as_koreader_counts() {
    let root = std::env::temp_dir().join(format!("kashkol-limits-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let book = root.join("Walden.epub");
    fs::write(&book, vec![7u8; 5000]).unwrap();
    let services = services(&root);
    let lane = &services.statistics;
    let done = |task: reading_time::Done| task.wait().unwrap().unwrap();
    done(reading_time::open(
        lane,
        book,
        BookDetails::default(),
        50,
        0,
        NOW,
    ));
    // 30 s of reading around a panel that was open for a minute.
    done(reading_time::pause(lane, NOW + 10));
    done(reading_time::resume(lane, NOW + 70));
    done(reading_time::turn(lane, 1, NOW + 90));
    // Passed over in 2 s: not counted. Left open for 10 minutes: 120 s.
    done(reading_time::turn(lane, 2, NOW + 92));
    done(reading_time::close(lane, NOW + 692));
    let today = lane
        .run(move |r, _| {
            let today = statistics::overview(&r.statistics, NOW + 700)
                .unwrap()
                .today;
            r.statistics.release();
            today
        })
        .wait()
        .unwrap();
    assert_eq!((today.pages, today.seconds), (2, 150));
    assert!(services.close().is_empty());
    let _ = fs::remove_dir_all(root);
}

/// Pages and seconds of today, after the book is closed.
fn today_after(services: &Workers, now: i64) -> (u64, u64) {
    let lane = &services.statistics;
    reading_time::close(lane, now).wait().unwrap().unwrap();
    let today = lane
        .run(move |r, _| {
            let today = statistics::overview(&r.statistics, now).unwrap().today;
            r.statistics.release();
            today
        })
        .wait()
        .unwrap();
    (today.pages, today.seconds)
}

/// A book read while only a chapter of it was laid out is counted as if its
/// pages had been known all along.
#[test]
fn what_was_seen_before_is_counted_when_told() {
    let root = std::env::temp_dir().join(format!("kashkol-replay-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let fresh = |name: &str| {
        let data = root.join(name);
        fs::create_dir_all(&data).unwrap();
        let book = data.join("Walden.epub");
        fs::write(&book, vec![7u8; 5000]).unwrap();
        (services(&data), book)
    };
    let tell = |services: &Workers, book: &Path, log: &[(i64, Seen)], file: Option<PathBuf>| {
        let lane = &services.statistics;
        let (book, details) = (book.to_owned(), BookDetails::default());
        reading_time::replay(lane, book, details, 100, log.to_vec(), file, NOW + 5095)
            .wait()
            .unwrap()
            .unwrap();
    };
    // A sleep is not reading, and the last page is still in view.
    let log = [
        (NOW, Seen::Page(1)),
        (NOW + 30, Seen::Page(1)),
        (NOW + 60, Seen::Page(2)),
        (NOW + 90, Seen::Hidden),
        (NOW + 5000, Seen::Page(2)),
        (NOW + 5030, Seen::Page(3)),
    ];
    let (known, book) = fresh("known");
    let lane = &known.statistics;
    let done = |task: reading_time::Done| task.wait().unwrap().unwrap();
    let details = BookDetails::default();
    done(reading_time::open(lane, book, details, 100, 0, NOW));
    done(reading_time::turn(lane, 1, NOW + 60));
    done(reading_time::sleep(lane, NOW + 90));
    done(reading_time::resume(lane, NOW + 5000));
    done(reading_time::turn(lane, 2, NOW + 5030));
    let wanted = today_after(&known, NOW + 5090);
    assert_eq!(wanted, (3, 180));

    let (told, book) = fresh("told");
    let file = root.join("told/log");
    fs::write(&file, "kept until written").unwrap();
    tell(&told, &book, &log, Some(file.clone()));
    assert!(!file.exists());
    assert_eq!(today_after(&told, NOW + 5090), wanted);

    // Closed early, so that all of it is told later; then told twice, as
    // after a crash, the second time of a book laid out another way.
    let (twice, book) = fresh("twice");
    let mut ended = log.to_vec();
    ended.extend([(NOW + 5090, Seen::Hidden), (NOW + 5090, Seen::Opened)]);
    tell(&twice, &book, &ended, None);
    let other: Vec<(i64, Seen)> = ended
        .iter()
        .map(|&(at, seen)| match seen {
            Seen::Page(page) => (at, Seen::Page(page + 7)),
            other => (at, other),
        })
        .collect();
    tell(&twice, &book, &other, None);
    assert_eq!(today_after(&twice, NOW + 5095), wanted);

    // A place that is no page records nothing and ends the page before; a
    // page never seen to go is not counted.
    let (unknown, book) = fresh("unknown");
    let log = [
        (NOW, Seen::Page(1)),
        (NOW + 10, Seen::Unknown),
        (NOW + 100, Seen::Page(2)),
        (NOW + 108, Seen::Page(3)),
        (NOW + 200, Seen::Opened),
    ];
    tell(&unknown, &book, &log, None);
    assert_eq!(today_after(&unknown, NOW + 300), (2, 18));
    for services in [known, told, twice, unknown] {
        assert!(services.close().is_empty());
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn days_and_months_are_counted_as_on_a_calendar() {
    let date = |year, month, day| Date { year, month, day };
    assert_eq!(statistics::after(date(2024, 2, 28), 1), date(2024, 2, 29));
    assert_eq!(statistics::after(date(2025, 1, 1), -1), date(2024, 12, 31));
    assert_eq!(
        statistics::month_after(date(2025, 1, 31), -1),
        date(2024, 12, 1)
    );
    // 1 June 2027 is a Tuesday: Saturday, Sunday and Monday stay empty.
    assert_eq!(statistics::weekday(date(2027, 6, 1)), 3);
    for i in -1000..30_000 {
        let next = statistics::after(date(1970, 1, 1), i);
        assert_eq!(statistics::after(next, -i), date(1970, 1, 1));
    }
}

#[test]
fn a_replaced_file_stays_one_book_in_the_statistics() {
    let root = std::env::temp_dir().join(format!("kashkol-replaced-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let data = root.join("kashkol");
    fs::create_dir_all(&data).unwrap();
    let book = root.join("book.epub");
    let services = services(&data);
    let lane = &services.statistics;
    // As the reading page does at each opening.
    let read = |title: &str, now| {
        let mut record = reading_data::RecordFolders::own(&data)
            .open(book.to_str().unwrap())
            .unwrap();
        let details = BookDetails {
            title: Some(title.into()),
            before: record.renew_fingerprint().unwrap(),
            ..BookDetails::default()
        };
        record.set_place(
            &reading_data::Place::Page(reading_data::PageNumber(1)),
            0.01,
        );
        record.save().unwrap();
        for task in [
            reading_time::open(lane, book.clone(), details, 100, 0, now),
            reading_time::turn(lane, 1, now + 60),
            reading_time::close(lane, now + 90),
        ] {
            task.wait().unwrap().unwrap();
        }
    };
    fs::write(&book, vec![7u8; 5000]).unwrap();
    read("Walden", NOW);
    fs::write(&book, vec![8u8; 5000]).unwrap();
    read("Walden, or Life in the Woods", NOW + 1000);
    drop(services);
    let statistics = kashkol_stats::Statistics::new(&data.join(DATABASE), Settings::default());
    let books = statistics.books().unwrap();
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].title, "Walden, or Life in the Woods");
    assert_eq!(books[0].seconds, 180);
    fs::remove_dir_all(&root).unwrap();
}

/// Files replaced before Kashkol's first start: KOReader's record and
/// statistics name the old file.
#[test]
fn a_file_replaced_before_the_first_start_is_one_book() {
    let root = std::env::temp_dir().join(format!("kashkol-first-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (data, koreader, books) = (root.join("data"), root.join("koreader"), root.join("books"));
    fs::create_dir_all(books.join("book.sdr")).unwrap();
    fs::create_dir_all(koreader.join("settings")).unwrap();
    let book = books.join("book.epub");

    // As KOReader left it: a minute and a half read of the old file.
    fs::write(&book, vec![7u8; 5000]).unwrap();
    let old = kashkol_stats::partial_md5(&book).unwrap();
    fs::write(
        books.join("book.sdr/metadata.epub.lua"),
        format!("return {{ [\"last_page\"] = 2, [\"partial_md5_checksum\"] = \"{old}\" }}"),
    )
    .unwrap();
    let theirs = koreader.join("settings/statistics.sqlite3");
    let mut statistics = kashkol_stats::Statistics::new(&theirs, Settings::default());
    let entry = kashkol_stats::Book {
        title: "Walden".into(),
        authors: Some("Henry David Thoreau".into()),
        md5: old.clone(),
        ..kashkol_stats::Book::default()
    };
    let mut session = statistics.start(entry, 100, NOW);
    let _ = session.turn(1, NOW);
    session.close(NOW + 90);
    statistics.flush(&mut session, NOW + 90).unwrap();

    fs::write(&book, vec![8u8; 5000]).unwrap();
    reading_data::import::Import {
        koreader,
        books,
        data: data.clone(),
        settings: None,
    }
    .run(&mut |_, _| {})
    .unwrap();

    // Before the book is opened: one entry, and it leads to the file, which is
    // what its cover is found by.
    let ours = reading_data::statistics_file(&data);
    let shown = || kashkol_stats::Statistics::new(&ours, Settings::default()).books();
    let before = shown().unwrap();
    assert_eq!(before.len(), 1, "{before:?}");
    assert_eq!(
        (before[0].title.as_str(), before[0].seconds),
        ("Walden", 90)
    );
    assert_eq!(
        reading_data::book_of_fingerprint(&data, &old),
        Some(book.clone())
    );

    // Opened, as the reading page does it.
    let services = services(&data.join("store"));
    let lane = &services.statistics;
    let mut record = reading_data::RecordFolders::own(&data)
        .open(book.to_str().unwrap())
        .unwrap();
    let details = BookDetails {
        title: Some("Walden, or Life in the Woods".into()),
        authors: Some("Henry David Thoreau".into()),
        before: record.renew_fingerprint().unwrap(),
        ..BookDetails::default()
    };
    record.save().unwrap();
    for task in [
        reading_time::open(lane, book.clone(), details, 100, 1, NOW + 1000),
        reading_time::turn(lane, 2, NOW + 1060),
        reading_time::close(lane, NOW + 1090),
    ] {
        task.wait().unwrap().unwrap();
    }
    drop(services);
    let after = shown().unwrap();
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!(after[0].id, before[0].id);
    assert_eq!(after[0].title, "Walden, or Life in the Woods");
    assert_eq!(after[0].seconds, 180);
    let new = kashkol_stats::partial_md5(&book).unwrap();
    for md5 in [old, new] {
        assert_eq!(
            reading_data::book_of_fingerprint(&data, &md5),
            Some(book.clone())
        );
    }
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn time_left_is_told_once_enough_pages_are_timed() {
    let root = std::env::temp_dir().join(format!("kashkol-left-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let book = root.join("book.epub");
    fs::write(&book, vec![7u8; 5000]).unwrap();
    let services = services(&root);
    let lane = &services.statistics;
    let left = || reading_time::time_left(lane, 3, 90).wait().unwrap();
    reading_time::open(lane, book, BookDetails::default(), 100, 0, NOW);
    // A page a minute.
    for page in 1..=19 {
        reading_time::turn(lane, page, NOW + 60 * i64::from(page));
    }
    assert_eq!(left(), None);
    reading_time::turn(lane, 20, NOW + 1200);
    assert_eq!(left(), Some((180, 5400)));
    drop(services);
    fs::remove_dir_all(&root).unwrap();
}
