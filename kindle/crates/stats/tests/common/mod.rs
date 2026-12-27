//! Scratch folders and made-up reading.

// Each test binary uses some of it.
#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;

use kashkol_stats::{Settings, Statistics};
use rusqlite::{Connection, params};

pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("stats-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn database(&self) -> PathBuf {
        self.0.join("statistics.sqlite3")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, limit: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % limit
    }
}

/// The end of the made-up reading, in March 2026.
pub const NOW: i64 = 1_773_000_000;

/// Fills a new database with `rows` page visits over some three years. The
/// books' page counts differ from those the visits were recorded with, so the
/// view has to rescale.
pub fn made_up(folder: &Folder, books: i64, rows: i64) -> Connection {
    Statistics::new(&folder.database(), Settings::default())
        .is_read_only()
        .unwrap();
    let mut db = Connection::open(folder.database()).unwrap();
    let tx = db.transaction().unwrap();
    let mut random = Random(7);
    for book in 1..=books {
        tx.execute(
            "INSERT INTO book VALUES(?1, ?2, 'Nobody', 0, ?3, 0, ?4, 'N/A', 'en', ?2, 0, 0)",
            params![
                book,
                format!("Book {book}"),
                NOW - book,
                150 + book % 7 * 40
            ],
        )
        .unwrap();
    }
    let mut time = NOW - rows * 1313;
    let mut book = 1;
    let mut page = 1;
    for row in 0..rows {
        if row % 40 == 0 {
            book = 1 + random.below(books as u64) as i64;
            page = 1 + random.below(180) as i64;
            // Between sessions: hours, sometimes days.
            time += 10_000 + random.below(80_000) as i64;
        }
        let duration = 5 + random.below(116) as i64;
        tx.execute(
            "INSERT OR IGNORE INTO page_stat_data VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                book,
                page,
                time,
                duration,
                200 + random.below(3) as i64 * 60
            ],
        )
        .unwrap();
        time += duration;
        page = 1 + page % 190;
    }
    tx.execute_batch(
        "UPDATE book SET (total_read_pages, total_read_time) =
             (SELECT count(DISTINCT page), sum(duration) FROM page_stat
              WHERE id_book = book.id)",
    )
    .unwrap();
    tx.commit().unwrap();
    db
}
