//! What was deleted on the Mac. The e-reader still has its copies, which a
//! reading of progress must not bring back. One is known again as that reading knows it, by
//! [`Highlight::is_same_spot`].

use crate::error::Result;
use crate::model::Highlight;
use rusqlite::{params, Connection};

/// One deleted highlight: where it was, and when it went
struct Gone {
    row: i64,
    highlight: Highlight,
    since: String,
}

pub(crate) struct Deleted(Vec<Gone>);

impl Deleted {
    /// Whether this is a copy of a deleted one, and not one made anew since
    pub(crate) fn holds_back(&self, highlight: &Highlight) -> bool {
        self.0.iter().any(|gone| {
            gone.highlight.is_same_place(highlight)
                && highlight
                    .created
                    .as_ref()
                    .is_none_or(|made| *made <= gone.since)
        })
    }
}

pub(crate) fn read(conn: &Connection, book_id: i64) -> Result<Deleted> {
    let rows = conn
        .prepare_cached("SELECT rowid, * FROM mac_deleted_highlights WHERE book_id = ?1")?
        .query_map([book_id], |r| {
            Ok(Gone {
                row: r.get("rowid")?,
                highlight: Highlight {
                    text: r.get("text")?,
                    page: r.get("page")?,
                    start: r.get("start")?,
                    end: r.get("end")?,
                    rects: r.get("rects")?,
                    ..Highlight::default()
                },
                since: r.get("gone")?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Deleted(rows))
}

/// `now` is local time. A date of the e-reader that is later still counts, as
/// its clock may be ahead.
pub(crate) fn remember(conn: &Connection, book_id: i64, old: &Highlight, now: &str) -> Result<()> {
    forget(conn, book_id, old)?;
    let since = old.created.as_deref().map_or(now, |made| made.max(now));
    conn.prepare_cached(
        "INSERT INTO mac_deleted_highlights (book_id, text, page, start, \"end\", rects, gone)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?
    .execute(params![
        book_id, old.text, old.page, old.start, old.end, old.rects, since
    ])?;
    Ok(())
}

pub(crate) fn forget(conn: &Connection, book_id: i64, highlight: &Highlight) -> Result<()> {
    let mut delete = conn.prepare_cached("DELETE FROM mac_deleted_highlights WHERE rowid = ?1")?;
    for gone in read(conn, book_id)?.0 {
        if gone.highlight.is_same_place(highlight) {
            delete.execute([gone.row])?;
        }
    }
    Ok(())
}
