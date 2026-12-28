//! What is kept about books for hardcover.app. Nothing here is read or written
//! unless the user switched that on.

use rusqlite::{params, OptionalExtension};

use crate::error::Result;
use crate::library::{now, Library};
use crate::model::ReadingStatus;
use crate::store;

const SINCE: &str = "hardcover_since";
const BACKFILL: &str = "hardcover_backfill";
const CONNECTED: &str = "hardcover_connected";

/// The link of a book and what was seen of its reading
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HardcoverRow {
    pub book: Option<i64>,
    pub edition: Option<i64>,
    pub left_out: bool,
    pub seen_status: Option<String>,
    pub seen_percent: Option<i64>,
    pub sent: bool,
    /// JSON, the books it may be
    pub candidates: Option<String>,
}

/// A book that is being read or was finished
#[derive(Debug, Clone, PartialEq)]
pub struct HardcoverEntry {
    pub book_id: i64,
    pub status: ReadingStatus,
    pub percent: Option<f64>,
    /// `YYYY-MM-DD`
    pub last_read: Option<String>,
    pub row: Option<HardcoverRow>,
}

fn status(name: &str) -> ReadingStatus {
    match name {
        "finished" => ReadingStatus::Finished,
        "reading" => ReadingStatus::Reading,
        "on_hold" => ReadingStatus::OnHold,
        _ => ReadingStatus::Unread,
    }
}

impl Library {
    fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .prepare_cached("SELECT value FROM meta WHERE key = ?1")?
            .query_row([key], |r| r.get(0))
            .optional()?)
    }

    fn set_meta(&self, key: &str, value: Option<&str>) -> Result<()> {
        let _lock = self.lock()?;
        self.write(|tx| {
            match value {
                Some(value) => tx.execute(
                    "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
                    [key, value],
                )?,
                None => tx.execute("DELETE FROM meta WHERE key = ?1", [key])?,
            };
            Ok(())
        })
    }

    /// The day sending was switched on, `YYYY-MM-DD`; `None` while it is off
    pub fn hardcover_since(&self) -> Result<Option<String>> {
        self.meta(SINCE)
    }

    /// Switching on notes how all reading is now, which is not sent. The links
    /// are kept when switching off.
    pub fn set_hardcover(&self, on: bool) -> Result<()> {
        if !on {
            self.set_meta(SINCE, None)?;
            return self.set_meta(BACKFILL, None);
        }
        if self.hardcover_since()?.is_some() {
            return Ok(());
        }
        let _lock = self.lock()?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO hardcover_books (book_id, seen_status, seen_percent)
                 SELECT book_id, status, CAST(round(percent) AS INTEGER) FROM reading
                 WHERE status <> 'unread'
                 ON CONFLICT (book_id) DO UPDATE SET
                     seen_status = excluded.seen_status, seen_percent = excluded.seen_percent",
                [],
            )?;
            let today = store::local_time(tx, now())?;
            tx.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
                [SINCE, today.get(..10).unwrap_or(&today)],
            )?;
            Ok(())
        })
    }

    /// Whether books finished before are to be sent too
    pub fn hardcover_backfill(&self) -> Result<bool> {
        Ok(self.meta(BACKFILL)?.is_some())
    }

    pub fn set_hardcover_backfill(&self, on: bool) -> Result<()> {
        self.set_meta(BACKFILL, on.then_some("1"))
    }

    /// Whether the app last knew itself signed in, for those that cannot
    /// look into the keychain
    pub fn hardcover_connected(&self) -> Result<bool> {
        Ok(self.meta(CONNECTED)?.is_some())
    }

    pub fn set_hardcover_connected(&self, on: bool) -> Result<()> {
        self.set_meta(CONNECTED, on.then_some("1"))
    }

    /// The books being read or finished
    pub fn hardcover_entries(&self) -> Result<Vec<HardcoverEntry>> {
        let db = self.db();
        let mut query = db.prepare_cached(
            "SELECT r.book_id, r.status, r.percent, r.last_read, h.book_id IS NOT NULL,
                    h.hardcover_book, h.edition, h.left_out, h.seen_status, h.seen_percent,
                    h.sent, h.candidates
             FROM reading AS r LEFT JOIN hardcover_books AS h ON h.book_id = r.book_id
             WHERE r.status IN ('reading', 'finished') ORDER BY r.book_id",
        )?;
        let rows = query.query_map([], |r| {
            let row = if r.get(4)? {
                Some(HardcoverRow {
                    book: r.get(5)?,
                    edition: r.get(6)?,
                    left_out: r.get(7)?,
                    seen_status: r.get(8)?,
                    seen_percent: r.get(9)?,
                    sent: r.get(10)?,
                    candidates: r.get(11)?,
                })
            } else {
                None
            };
            Ok(HardcoverEntry {
                book_id: r.get(0)?,
                status: status(&r.get::<_, String>(1)?),
                percent: r.get(2)?,
                last_read: r.get(3)?,
                row,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn hardcover_row(&self, book_id: i64) -> Result<Option<HardcoverRow>> {
        Ok(self
            .db()
            .prepare_cached(
                "SELECT hardcover_book, edition, left_out, seen_status, seen_percent, sent,
                        candidates
                 FROM hardcover_books WHERE book_id = ?1",
            )?
            .query_row([book_id], |r| {
                Ok(HardcoverRow {
                    book: r.get(0)?,
                    edition: r.get(1)?,
                    left_out: r.get(2)?,
                    seen_status: r.get(3)?,
                    seen_percent: r.get(4)?,
                    sent: r.get(5)?,
                    candidates: r.get(6)?,
                })
            })
            .optional()?)
    }

    pub fn set_hardcover_row(&self, book_id: i64, row: &HardcoverRow) -> Result<()> {
        let _lock = self.lock()?;
        self.write(|tx| {
            store::read_metadata(tx, book_id)?;
            tx.execute(
                "INSERT OR REPLACE INTO hardcover_books
                    (book_id, hardcover_book, edition, left_out, seen_status, seen_percent,
                     sent, candidates)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    book_id,
                    row.book,
                    row.edition,
                    row.left_out,
                    row.seen_status,
                    row.seen_percent,
                    row.sent,
                    row.candidates
                ],
            )?;
            Ok(())
        })
    }
}
