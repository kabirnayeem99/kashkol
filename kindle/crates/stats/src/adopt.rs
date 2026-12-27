//! A book whose file was replaced, with a new cover or new details, stays the
//! same book: what the statistics have under the checksum of the old file goes
//! to that of the new one.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::{Book, Error, Statistics};

/// One row of `book` under an old checksum.
struct Old {
    id: i64,
    pages: Option<i64>,
    language: Option<String>,
}

/// The first part of a language tag, if one is named.
fn primary(language: Option<&str>) -> Option<String> {
    let first = language?.split(['-', '_']).next()?.to_ascii_lowercase();
    (!first.is_empty() && first != "n/a").then_some(first)
}

impl Old {
    /// Another book that came to the same name: it is in another language, or
    /// one has more than twice the pages of the other. Layouts alone differ by
    /// less.
    fn is_another_book(&self, book: &Book, pages: u32) -> bool {
        let languages = (
            primary(self.language.as_deref()),
            primary(book.language.as_deref()),
        );
        if let (Some(a), Some(b)) = languages
            && a != b
        {
            return true;
        }
        let pages = i64::from(pages);
        self.pages
            .is_some_and(|old| old > 0 && pages > 0 && (old > 2 * pages || pages > 2 * old))
    }
}

fn rows(db: &Connection, md5: &str) -> rusqlite::Result<Vec<Old>> {
    let mut query =
        db.prepare_cached("SELECT id, pages, language FROM book WHERE md5 = ?1 ORDER BY id")?;
    let rows = query.query_map([md5], |row| {
        Ok(Old {
            id: row.get(0)?,
            pages: row.get(1)?,
            language: row.get(2)?,
        })
    })?;
    rows.collect()
}

/// Moves the page rows of `from` to `to` and drops `from`. A visit that both
/// have is kept once.
fn merge(db: &Connection, from: i64, to: i64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO page_stat_data
         SELECT ?2, page, start_time, duration, total_pages
         FROM page_stat_data WHERE id_book = ?1",
        params![from, to],
    )?;
    db.execute(
        "UPDATE book SET
             (highlights, notes, last_open) =
                 (SELECT max(ifnull(book.highlights, 0), ifnull(o.highlights, 0)),
                         max(ifnull(book.notes, 0), ifnull(o.notes, 0)),
                         max(ifnull(book.last_open, 0), ifnull(o.last_open, 0))
                  FROM book AS o WHERE o.id = ?1)
         WHERE id = ?2",
        params![from, to],
    )?;
    db.execute("DELETE FROM page_stat_data WHERE id_book = ?1", [from])?;
    db.execute("DELETE FROM book WHERE id = ?1", [from])?;
    Ok(())
}

impl Statistics {
    /// Takes what is recorded under any of the checksums in `before` for
    /// `book`, now `pages` long, in one transaction. Its row gets the new
    /// checksum, title and authors; a second row is merged into it. True if
    /// anything was moved.
    pub fn adopt(&mut self, before: &[String], book: &Book, pages: u32) -> Result<bool, Error> {
        let moved = self.move_rows(before, book, pages);
        self.release();
        moved
    }

    fn move_rows(&mut self, before: &[String], book: &Book, pages: u32) -> Result<bool, Error> {
        if before.iter().all(|md5| *md5 == book.md5) || self.is_read_only()? {
            return Ok(false);
        }
        let Some(open) = self.open.get_mut() else {
            return Ok(false);
        };
        let tx = open
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut old = Vec::new();
        for md5 in before.iter().filter(|md5| **md5 != book.md5) {
            old.extend(rows(&tx, md5)?);
        }
        old.retain(|row| !row.is_another_book(book, pages));
        if old.is_empty() {
            return Ok(false);
        }
        let new: Option<i64> = match book.find(&tx)? {
            Some(id) => Some(id),
            None => tx
                .query_row(
                    "SELECT id FROM book WHERE md5 = ?1 ORDER BY id",
                    [&book.md5],
                    |row| row.get(0),
                )
                .optional()?,
        };
        let target = new.unwrap_or_else(|| old.remove(0).id);
        for row in &old {
            merge(&tx, row.id, target)?;
        }
        tx.execute(
            "UPDATE OR IGNORE book SET md5 = ?1, title = ?2, authors = ?3 WHERE id = ?4",
            params![
                book.md5,
                book.title,
                book.authors.as_deref().unwrap_or("N/A"),
                target
            ],
        )?;
        // First, as the view rescales by it.
        tx.execute(
            "UPDATE book SET pages = ?1 WHERE id = ?2",
            params![pages, target],
        )?;
        tx.execute(
            "UPDATE book SET (total_read_pages, total_read_time) =
                 (SELECT count(DISTINCT page), sum(duration) FROM page_stat WHERE id_book = ?1)
             WHERE id = ?1",
            [target],
        )?;
        tx.commit()?;
        Ok(true)
    }
}
