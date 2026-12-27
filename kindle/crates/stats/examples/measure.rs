//! Times everything on a made-up database of 60,000 rows.
//! `cargo run --release --example measure`

#[path = "../tests/common/mod.rs"]
mod common;

use std::process::Command;
use std::time::Instant;

use common::{Folder, NOW, made_up};
use kashkol_stats::{Book, Date, Settings, Statistics};

fn timed<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let value = work();
    println!("{what}: {:?}", started.elapsed());
    value
}

fn resident() -> String {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output();
    output.map_or_else(
        |_| "?".into(),
        |o| String::from_utf8_lossy(&o.stdout).trim().to_owned(),
    )
}

fn main() -> Result<(), kashkol_stats::Error> {
    let folder = Folder::new("measure");
    let db = made_up(&folder, 150, 60_000);
    drop(db);
    let size = std::fs::metadata(folder.database()).map_or(0, |m| m.len());
    println!(
        "60000 rows, 150 books, {} KiB; process {} KiB",
        size / 1024,
        resident()
    );

    let mut stats = Statistics::new(&folder.database(), Settings::default());
    let book = Book {
        title: "Book 1".into(),
        authors: Some("Nobody".into()),
        md5: "Book 1".into(),
        ..Book::default()
    };
    let mut session = timed("start a session", || stats.start(book, 200, NOW));
    let _ = session.turn(1, NOW);
    timed("first time left (opens, reads totals, closes)", || {
        stats.time_left(&mut session, 100)
    })?;
    let started = Instant::now();
    for page in 2..=49 {
        let _ = session.turn(page, NOW + i64::from(page) * 30);
        stats.time_left(&mut session, 100)?;
    }
    println!("page turn with time left: {:?}", started.elapsed() / 48);
    timed("flush of 48 pages (opens, writes, closes)", || {
        stats.flush(&mut session, NOW + 1500)
    })?;

    let today = stats.date_of(NOW)?;
    let date = |year, month| Date {
        year,
        month,
        day: 1,
    };
    let (january, next) = (date(today.year, 1), date(today.year + 1, 1));
    timed("today", || stats.today(NOW))?;
    timed("week compared", || stats.week(NOW))?;
    timed("streak", || stats.streak(NOW))?;
    timed("days of this year", || stats.days(january, next))?;
    timed("months of three years", || {
        stats.months(date(today.year - 3, 1), next)
    })?;
    timed("hours of this year", || stats.hours(january, next))?;
    timed("calendar month", || stats.calendar(today.year, today.month))?;
    timed("one book", || stats.book(1))?;
    timed("list of books", || stats.books())?;
    timed("finished this year", || stats.finished(today.year))?;
    timed("finished last year", || stats.finished(today.year - 1))?;
    println!("database open: process {} KiB", resident());
    stats.release();
    println!("released: process {} KiB", resident());
    Ok(())
}
