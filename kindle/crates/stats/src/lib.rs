//! Reading statistics kept in KOReader's `statistics.sqlite3`, so that
//! KOReader and this reader can be used in turn.
//!
//! The rules are those of KOReader's `statistics.koplugin`. Time is recorded
//! in memory by a [`Session`] and written in one transaction by
//! [`Statistics::flush`]; the database is never migrated or vacuumed, and one
//! of an unknown schema version is only read.
//!
//! Nothing is read or written until it is needed: recording pages needs no
//! database at all before the first flush.

mod adopt;
mod book;
mod error;
mod merge;
mod questions;
mod replay;
mod session;

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use kashkol_reading_data::zone;
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};

pub use book::{Book, partial_md5};
pub use error::Error;
pub use merge::Merged;
pub use questions::{
    BookShare, BookSummary, BookTime, Date, Finished, Streak, Totals, WeekComparison,
};
pub use replay::{Seen, Unended, Visit};
pub use session::Session;

/// The one schema version that is written, KOReader's current one.
pub const SCHEMA_VERSION: i64 = 20_221_111;

/// How long to wait for another program's lock before giving up.
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// A page read for less than this is not counted.
    pub min_seconds: u32,
    /// The most that one visit to a page counts.
    pub max_seconds: u32,
    /// When a day starts, after local midnight (KOReader's day start hour and
    /// minute, in seconds).
    pub day_start: u32,
    /// Between two writes of a session.
    pub flush_seconds: u32,
}

impl Default for Settings {
    fn default() -> Self {
        // As KOReader has them.
        const MIN_SECONDS: u32 = 5;
        const MAX_SECONDS: u32 = 120;
        const FLUSH_SECONDS: u32 = 300;
        Self {
            min_seconds: MIN_SECONDS,
            max_seconds: MAX_SECONDS,
            day_start: 0,
            flush_seconds: FLUSH_SECONDS,
        }
    }
}

/// KOReader's `createDB`.
const SCHEMA: &str = "
CREATE TABLE book (
    id integer PRIMARY KEY autoincrement, title text, authors text,
    notes integer, last_open integer, highlights integer, pages integer,
    series text, language text, md5 text,
    total_read_time integer, total_read_pages integer
);
CREATE UNIQUE INDEX book_title_authors_md5 ON book(title, authors, md5);
CREATE TABLE page_stat_data (
    id_book integer,
    page integer NOT NULL DEFAULT 0,
    start_time integer NOT NULL DEFAULT 0,
    duration integer NOT NULL DEFAULT 0,
    total_pages integer NOT NULL DEFAULT 0,
    UNIQUE (id_book, page, start_time),
    FOREIGN KEY(id_book) REFERENCES book(id)
);
CREATE INDEX page_stat_data_start_time ON page_stat_data(start_time);
CREATE TABLE numbers (number INTEGER PRIMARY KEY);
WITH RECURSIVE counter AS (
    SELECT 1 as N UNION ALL SELECT N + 1 FROM counter WHERE N < 1000
)
INSERT INTO numbers SELECT N AS number FROM counter;
CREATE VIEW page_stat AS
    SELECT id_book, first_page + idx - 1 AS page, start_time,
        duration / (last_page - first_page + 1) AS duration
    FROM (
        SELECT id_book, page, total_pages, pages, start_time, duration,
            ((page - 1) * pages) / total_pages + 1 AS first_page,
            max(((page - 1) * pages) / total_pages + 1,
                (page * pages) / total_pages) AS last_page,
            idx
        FROM page_stat_data
        JOIN book ON book.id = id_book
        JOIN (SELECT number as idx FROM numbers) AS N
            ON idx <= (last_page - first_page + 1)
    );
";

struct Open {
    db: Connection,
    writable: bool,
}

/// The database, opened when first needed.
pub struct Statistics {
    path: PathBuf,
    open: OnceCell<Open>,
    settings: Settings,
}

/// Opens the database, creating it as KOReader would if there is none.
fn connect(path: &Path) -> Result<Open, Error> {
    // No URI names: a path is a path.
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(BUSY_TIMEOUT)?;
    db.pragma_update(None, "foreign_keys", false)?;
    db.pragma_update(None, "synchronous", "FULL")?;
    // A negative size is in KiB.
    const CACHE_SIZE: i32 = -512;
    db.pragma_update(None, "cache_size", CACHE_SIZE)?;
    // The days are those of the zone in use, which the C library of a static
    // program does not know.
    db.create_scalar_function("local_time", 1, FunctionFlags::SQLITE_UTF8, |call| {
        Ok(zone::current().local(call.get(0)?))
    })?;

    let version =
        |db: &Connection| db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0));
    let tables = |db: &Connection| {
        db.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
            row.get::<_, i64>(0)
        })
    };
    let empty = version(&db)? == 0 && tables(&db)? == 0;
    let writable = empty || version(&db)? == SCHEMA_VERSION;
    if !writable {
        db.pragma_update(None, "query_only", true)?;
    }
    // The journal mode is left as found: unless KOReader chose write-ahead
    // logging, SQLite's default deletes the journal with each commit.
    if empty {
        let new = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Someone else may have made it while we waited for the lock.
        if tables(&new)? == 0 {
            new.execute_batch(SCHEMA)?;
            new.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        new.commit()?;
    }
    Ok(Open { db, writable })
}

impl Statistics {
    /// Costs nothing: no file is touched.
    pub fn new(path: &Path, settings: Settings) -> Self {
        Self {
            path: path.to_owned(),
            open: OnceCell::new(),
            settings,
        }
    }

    fn open(&self) -> Result<&Open, Error> {
        if let Some(open) = self.open.get() {
            return Ok(open);
        }
        let open = connect(&self.path)?;
        Ok(self.open.get_or_init(|| open))
    }

    fn db(&self) -> Result<&Connection, Error> {
        Ok(&self.open()?.db)
    }

    /// Closes the database and frees its memory: call it when a screen is
    /// done with its questions (dropping does the same). The next call that
    /// needs it opens it again, and checks its version again. A flush and a
    /// time estimate close it themselves.
    pub fn release(&mut self) {
        self.open.take();
    }

    /// The schema is of another version: questions may work, nothing is
    /// written. Opens the database, so this also says whether it can be.
    pub fn is_read_only(&self) -> Result<bool, Error> {
        Ok(!self.open()?.writable)
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }
}
