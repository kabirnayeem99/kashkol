//! A reading session from opening to closing: it is recorded in Kashkol's own
//! database, the statistics pages show it, and KOReader's folder is left as it
//! was, byte for byte.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use kashkol::reading_time::{self, DATABASE, Details};
use kashkol::settings::Writer;
use kashkol::statistics;
use kashkol_services::stats::{Date, Settings};
use kashkol_services::{Config, Services};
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

fn services(data: &Path) -> Services {
    Services::new(Config {
        dictionaries: data.join("dictionaries"),
        statistics: data.join(DATABASE),
        statistics_settings: Settings::default(),
        data: data.to_owned(),
        app_version: "test".into(),
        category_overrides: Vec::new(),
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
    let details = Details {
        title: Some("Walden".into()),
        authors: Some("Henry David Thoreau".into()),
        language: Some("en".into()),
        ..Details::default()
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
    assert_eq!(page.seconds_left, 97 * 60);
    assert!(page.finish.unwrap() > overview.week[6].0);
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
        Details::default(),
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
        let mut record = reading_data::Locations::own(&data)
            .open(book.to_str().unwrap())
            .unwrap();
        let details = Details {
            title: Some(title.into()),
            before: record.renew_fingerprint().unwrap(),
            ..Details::default()
        };
        record.set_position(&reading_data::Place::Page(1), 0.01);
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
