//! Crashes, locks, journals and schemas that must not cost the reader data.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::Duration;

use common::{Folder, NOW, Random, made_up};
use kashkol_stats::{Book, Session, Settings, Statistics};
use rusqlite::Connection;

fn book(title: &str) -> Book {
    Book {
        title: title.to_owned(),
        md5: "0".repeat(32),
        ..Book::default()
    }
}

/// Reads `pages` pages, ten seconds each, from `start`.
fn read(session: &mut Session, pages: u32, start: i64) -> i64 {
    for page in 1..=pages {
        let _ = session.turn(page, start + i64::from(page) * 10);
    }
    let end = start + i64::from(pages + 1) * 10;
    session.close(end);
    end
}

fn rows(db: &Connection) -> i64 {
    db.query_row("SELECT count(*) FROM page_stat_data", [], |r| r.get(0))
        .unwrap()
}

fn assert_whole(db: &Connection) {
    let check: String = db
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(check, "ok");
    // Each write adds its rows and the book's totals together, or neither.
    let torn: i64 = db
        .query_row(
            "SELECT count(*) FROM book WHERE total_read_time IS NOT
                 (SELECT ifnull(sum(duration), 0) FROM page_stat WHERE id_book = book.id)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(torn, 0);
}

/// Run as a child process: writes 40 pages at a time until killed.
#[test]
fn writer() {
    let Some(path) = std::env::var_os("STATS_WRITER") else {
        return;
    };
    let mut stats = Statistics::new(path.as_ref(), Settings::default());
    let mut time = NOW;
    for number in 0..=i64::MAX {
        let title = format!("Book {}", number % 3);
        let mut session = stats.start(book(&title), 100, time);
        time = read(&mut session, 40, time + number * 1000);
        stats.flush(&mut session, time).unwrap();
    }
}

#[test]
fn killed_at_any_moment() {
    let folder = Folder::new("killed");
    let mut random = Random(std::process::id().into());
    let mut before = 0;
    for _ in 0..25 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "writer"])
            .env("STATS_WRITER", folder.database())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(20 + random.below(80)));
        child.kill().unwrap();
        child.wait().unwrap();
        if !folder.database().exists() {
            continue;
        }
        // Opening rolls back what the dead writer had not committed.
        Statistics::new(&folder.database(), Settings::default())
            .is_read_only()
            .unwrap();
        let db = Connection::open(folder.database()).unwrap();
        assert_whole(&db);
        let now = rows(&db);
        assert_eq!(now % 40, 0);
        assert!(now >= before);
        before = now;
    }
    assert!(before > 0, "nothing was ever written");
}

/// The files as they are if the power goes while a commit is under way: the
/// database partly overwritten and the journal beside it.
#[test]
fn half_written_database_with_its_journal() {
    let folder = Folder::new("torn");
    let db = made_up(&folder, 5, 3000);
    let before = rows(&db);
    db.execute_batch(
        "PRAGMA cache_size = 1; BEGIN IMMEDIATE; UPDATE page_stat_data SET duration = duration + 1;",
    )
    .unwrap();
    let after = Folder::new("torn-copy");
    fs::copy(folder.database(), after.database()).unwrap();
    let journal = |folder: &Folder| folder.0.join("statistics.sqlite3-journal");
    fs::copy(journal(&folder), journal(&after)).unwrap();
    let sum = |db: &Connection| -> i64 {
        db.query_row("SELECT sum(duration) FROM page_stat_data", [], |r| r.get(0))
            .unwrap()
    };
    db.execute_batch("ROLLBACK").unwrap();
    let whole = sum(&db);
    assert_ne!(
        fs::read(folder.database()).unwrap(),
        fs::read(after.database()).unwrap(),
        "nothing had reached the file"
    );

    let stats = Statistics::new(&after.database(), Settings::default());
    assert!(!stats.is_read_only().unwrap());
    drop(stats);
    let copy = Connection::open(after.database()).unwrap();
    assert_whole(&copy);
    assert_eq!((rows(&copy), sum(&copy)), (before, whole));
}

#[test]
fn a_lock_or_an_unwritable_journal_is_an_error_and_loses_nothing() {
    let folder = Folder::new("locked");
    let mut stats = Statistics::new(&folder.database(), Settings::default());
    assert!(!stats.is_read_only().unwrap());
    stats.release();
    let mut session = stats.start(book("One"), 100, NOW);
    let end = read(&mut session, 5, NOW);

    let other = Connection::open(folder.database()).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(stats.flush(&mut session, end).is_err());
    assert!(
        Statistics::new(&folder.database(), Settings::default())
            .is_read_only()
            .is_err()
    );
    other.execute_batch("ROLLBACK").unwrap();

    let mode = |mode| fs::set_permissions(&folder.0, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    let refused = stats.flush(&mut session, end);
    mode(0o700);
    assert!(refused.is_err());
    assert_whole(&other);
    assert_eq!(rows(&other), 0);

    stats.flush(&mut session, end).unwrap();
    assert_whole(&other);
    assert_eq!(rows(&other), 5);
}

#[test]
fn other_schema_versions_are_only_read() {
    for version in [20_201_010, 20_300_101] {
        let folder = Folder::new(&format!("version-{version}"));
        let db = made_up(&folder, 2, 100);
        db.pragma_update(None, "user_version", version).unwrap();
        drop(db);
        let before = fs::read(folder.database()).unwrap();
        let mut stats = Statistics::new(&folder.database(), Settings::default());
        assert!(stats.is_read_only().unwrap());
        assert!(stats.today(NOW).is_ok());
        let mut session = stats.start(book("Book 1"), 100, NOW);
        let end = read(&mut session, 5, NOW);
        stats.flush(&mut session, end).unwrap();
        drop(stats);
        assert_eq!(fs::read(folder.database()).unwrap(), before);
    }
}

#[test]
fn a_damaged_file_is_an_error_and_left_alone() {
    let folder = Folder::new("garbage");
    let garbage = vec![7; 4096];
    fs::write(folder.database(), &garbage).unwrap();
    assert!(
        Statistics::new(&folder.database(), Settings::default())
            .is_read_only()
            .is_err()
    );
    assert_eq!(fs::read(folder.database()).unwrap(), garbage);
}

#[test]
fn write_ahead_logging_is_left_on() {
    let folder = Folder::new("wal");
    let db = made_up(&folder, 2, 100);
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))
        .unwrap();
    drop(db);
    let mut stats = Statistics::new(&folder.database(), Settings::default());
    let mut session = stats.start(book("Book 1"), 100, NOW);
    let end = read(&mut session, 3, NOW);
    stats.flush(&mut session, end).unwrap();
    drop(stats);
    let db = Connection::open(folder.database()).unwrap();
    let mode: String = db
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}
