use crate::error::{Error, Result};
use rusqlite::{Connection, TransactionBehavior};

/// One entry per database version. Never change an entry that was released,
/// add a new one.
const MIGRATIONS: &[&str] = &[V1, V2, V3, V4, V5, V6, V7, V8, V9];

const V1: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;

CREATE TABLE books (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    uuid TEXT NOT NULL UNIQUE,
    calibre_uuid TEXT UNIQUE,
    title TEXT NOT NULL,
    series TEXT,
    series_index REAL,
    rating INTEGER CHECK (rating BETWEEN 1 AND 10),
    publisher TEXT,
    pubdate TEXT,
    description TEXT,
    cover TEXT,
    pages INTEGER,
    words INTEGER,
    added_at INTEGER NOT NULL,
    modified_at INTEGER NOT NULL,
    -- Folded for searching, one value per line with a newline at both ends
    find_title TEXT NOT NULL DEFAULT '',
    find_authors TEXT NOT NULL DEFAULT '',
    find_tags TEXT NOT NULL DEFAULT '',
    find_series TEXT NOT NULL DEFAULT '',
    sort_title TEXT NOT NULL DEFAULT '',
    sort_author TEXT NOT NULL DEFAULT '',
    sort_series TEXT NOT NULL DEFAULT ''
) STRICT;

CREATE TABLE authors (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (book_id, position)
) STRICT, WITHOUT ROWID;
CREATE TABLE tags (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (book_id, position)
) STRICT, WITHOUT ROWID;
CREATE TABLE languages (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (book_id, position)
) STRICT, WITHOUT ROWID;
CREATE TABLE identifiers (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    type TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (book_id, type)
) STRICT, WITHOUT ROWID;

CREATE TABLE files (
    id INTEGER PRIMARY KEY,
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    name_key TEXT NOT NULL UNIQUE,
    stem_key TEXT NOT NULL,
    format TEXT NOT NULL,
    size INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    -- What the file held before it was first replaced, kept in .library/originals/
    original_name TEXT,
    original_sha256 TEXT,
    missing INTEGER NOT NULL DEFAULT 0 CHECK (missing IN (0, 1))
) STRICT;
CREATE INDEX files_book ON files(book_id);
CREATE INDEX files_stem ON files(stem_key);
CREATE INDEX files_sha256 ON files(sha256);
CREATE INDEX files_original_sha256 ON files(original_sha256);

CREATE TABLE custom_columns (
    id INTEGER PRIMARY KEY,
    label TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    datatype TEXT NOT NULL,
    is_multiple INTEGER NOT NULL,
    display TEXT NOT NULL
) STRICT;
CREATE TABLE custom_values (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    column_id INTEGER NOT NULL REFERENCES custom_columns(id) ON DELETE CASCADE,
    value TEXT NOT NULL,
    PRIMARY KEY (book_id, column_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE reading (
    book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    percent REAL,
    status TEXT NOT NULL,
    rating INTEGER CHECK (rating BETWEEN 1 AND 5),
    review TEXT,
    last_read TEXT
) STRICT;
CREATE TABLE highlights (
    id INTEGER PRIMARY KEY,
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    note TEXT,
    chapter TEXT,
    page INTEGER,
    created TEXT
) STRICT;
CREATE INDEX highlights_book ON highlights(book_id);

-- Deleted books that came from calibre, so that importing again doesn't bring them back
CREATE TABLE deleted_calibre_books (
    calibre_uuid TEXT PRIMARY KEY,
    deleted_at INTEGER NOT NULL
) STRICT;
";

/// Notes and office documents counted as books at first. Only forgets them, the
/// files stay in the folder.
const V2: &str = "
CREATE TEMP TABLE dropped AS SELECT id, book_id FROM files WHERE format NOT IN
    ('epub', 'kepub', 'pdf', 'mobi', 'azw', 'azw3', 'kfx', 'fb2', 'djvu', 'cbz', 'cbr')
    AND format NOT LIKE 'original\\_%' ESCAPE '\\';
DELETE FROM files WHERE id IN (SELECT id FROM dropped);
DELETE FROM books WHERE id IN (SELECT book_id FROM dropped)
    AND NOT EXISTS (SELECT 1 FROM files WHERE book_id = books.id);
DROP TABLE dropped;
";

/// For the built-in reader. Highlights made so far came from an e-reader. The table
/// is made anew for AUTOINCREMENT: the reader holds on to ids, so that of a
/// deleted highlight must not come back as another one.
const V3: &str = "
CREATE TABLE places (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    format TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('mac', 'device')),
    -- xpointer, for reflowable books
    place TEXT,
    -- From 1, for PDFs
    page INTEGER,
    percent REAL NOT NULL,
    dom_version INTEGER,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (book_id, format, source)
) STRICT, WITHOUT ROWID;

ALTER TABLE highlights RENAME TO old_highlights;
DROP INDEX highlights_book;
CREATE TABLE highlights (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    source TEXT NOT NULL CHECK (source IN ('mac', 'device')),
    text TEXT NOT NULL,
    note TEXT,
    chapter TEXT,
    page INTEGER,
    created TEXT,
    -- xpointers, for reflowable books
    start TEXT,
    \"end\" TEXT,
    -- JSON, for PDFs
    rects TEXT,
    color TEXT,
    style TEXT
) STRICT;
INSERT INTO highlights (id, book_id, source, text, note, chapter, page, created)
    SELECT id, book_id, 'device', text, note, chapter, page, created
    FROM old_highlights ORDER BY id;
DROP TABLE old_highlights;
CREATE INDEX highlights_book ON highlights(book_id);
";

/// For what Kashkol on the e-reader notes, which is kept apart from what
/// KOReader does, and for the highlights deleted there, which KOReader's copy
/// must not bring back.
const V4: &str = "
ALTER TABLE highlights ADD COLUMN kashkol INTEGER NOT NULL DEFAULT 0;
CREATE TABLE kashkol_places (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    format TEXT NOT NULL,
    place TEXT,
    page INTEGER,
    percent REAL NOT NULL,
    dom_version INTEGER,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (book_id, format)
) STRICT, WITHOUT ROWID;
CREATE TABLE deleted_highlights (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    page INTEGER,
    start TEXT,
    \"end\" TEXT
) STRICT;
CREATE INDEX deleted_highlights_book ON deleted_highlights(book_id);
";

/// Which book of hardcover.app each book is, and what was last seen of its
/// reading, so that only changes are sent there.
const V5: &str = "
CREATE TABLE hardcover_books (
    book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    hardcover_book INTEGER,
    edition INTEGER,
    left_out INTEGER NOT NULL DEFAULT 0,
    -- As last sent, or as it was when sending was switched on
    seen_status TEXT,
    seen_percent INTEGER,
    sent INTEGER NOT NULL DEFAULT 0,
    -- JSON list of books it may be, for the user to choose from
    candidates TEXT
) STRICT;
";

/// The highlights deleted on the Mac, which the e-reader's copies must not
/// bring back.
const V6: &str = "
CREATE TABLE mac_deleted_highlights (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    page INTEGER,
    start TEXT,
    \"end\" TEXT,
    rects TEXT,
    -- Local time; only one of the same spot made after this comes back
    gone TEXT NOT NULL
) STRICT;
CREATE INDEX mac_deleted_highlights_book ON mac_deleted_highlights(book_id);
";

/// The day a reading status was chosen on the Mac, so that the e-reader's
/// status replaces it only if it was set later.
const V7: &str = "
ALTER TABLE reading ADD COLUMN status_set TEXT;
";

/// What was sent to e-readers, to know the copies there again after the book
/// changed here.
const V8: &str = "
CREATE TABLE sent_files (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    md5 TEXT NOT NULL,
    PRIMARY KEY (book_id, path, md5)
) STRICT, WITHOUT ROWID;
";

/// The percentage of a place may be unknown, which was kept as 0 before. SQLite
/// drops a NOT NULL only by making the table anew.
const V9: &str = "
CREATE TABLE new_places (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    format TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('mac', 'device')),
    place TEXT,
    page INTEGER,
    percent REAL,
    dom_version INTEGER,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (book_id, format, source)
) STRICT, WITHOUT ROWID;
INSERT INTO new_places SELECT * FROM places;
DROP TABLE places;
ALTER TABLE new_places RENAME TO places;

CREATE TABLE new_kashkol_places (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    format TEXT NOT NULL,
    place TEXT,
    page INTEGER,
    percent REAL,
    dom_version INTEGER,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (book_id, format)
) STRICT, WITHOUT ROWID;
INSERT INTO new_kashkol_places SELECT * FROM kashkol_places;
DROP TABLE kashkol_places;
ALTER TABLE new_kashkol_places RENAME TO kashkol_places;
";

pub(crate) fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.set_prepared_statement_cache_capacity(64);
    Ok(())
}

pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    let supported = MIGRATIONS.len() as i64;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if found > supported {
        return Err(Error::NewerLibrary { found, supported });
    }
    if found == supported {
        return Ok(());
    }
    for migration in MIGRATIONS.iter().skip(usize::try_from(found).unwrap_or(0)) {
        tx.execute_batch(migration)?;
    }
    tx.execute(
        "INSERT OR IGNORE INTO meta (key, value) VALUES ('library_uuid', ?1)",
        [uuid::Uuid::new_v4().to_string()],
    )?;
    tx.pragma_update(None, "user_version", supported)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_no_longer_books() {
        let mut db = Connection::open_in_memory().unwrap();
        configure(&db).unwrap();
        db.execute_batch(V1).unwrap();
        db.pragma_update(None, "user_version", 1).unwrap();
        for (id, formats) in [
            (1, &["md"][..]),
            (2, &["epub", "txt"]),
            (3, &["pdf"]),
            (4, &["original_epub"]),
        ] {
            let book = "INSERT INTO books (id, uuid, title, added_at, modified_at) VALUES (?1, ?1, 'x', 0, 0)";
            db.execute(book, [id]).unwrap();
            for format in formats {
                let file = "INSERT INTO files (book_id, name, name_key, stem_key, format, size, mtime_ns, sha256)
                    VALUES (?1, ?2, ?2, ?2, ?3, 0, 0, '')";
                let name = format!("{id}.{format}");
                db.execute(file, rusqlite::params![id, name, format])
                    .unwrap();
            }
        }
        migrate(&mut db).unwrap();
        let list = |sql: &str| -> String { db.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(list("SELECT group_concat(id) FROM books"), "2,3,4");
        assert_eq!(
            list("SELECT group_concat(name) FROM (SELECT name FROM files ORDER BY name)"),
            "2.epub,3.pdf,4.original_epub"
        );
    }

    #[test]
    fn a_library_of_version_5_keeps_everything() {
        let mut db = Connection::open_in_memory().unwrap();
        configure(&db).unwrap();
        for migration in &MIGRATIONS[..5] {
            db.execute_batch(migration).unwrap();
        }
        db.pragma_update(None, "user_version", 5).unwrap();
        db.execute_batch(
            "INSERT INTO books (id, uuid, title, added_at, modified_at) VALUES (1, 'u', 'x', 0, 0);
             INSERT INTO reading VALUES (1, 42.5, 'finished', 4, 'good', '2026-01-02');
             INSERT INTO highlights (id, book_id, source, text, kashkol) VALUES (3, 1, 'device', 't', 1);
             INSERT INTO deleted_highlights (book_id, text) VALUES (1, 'gone');",
        )
        .unwrap();
        migrate(&mut db).unwrap();
        let one = |sql: &str| -> String { db.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(
            one("SELECT concat_ws(',', percent, status, rating, review, last_read) FROM reading"),
            "42.5,finished,4,good,2026-01-02"
        );
        assert_eq!(
            one("SELECT concat_ws(',', id, text, kashkol) FROM highlights"),
            "3,t,1"
        );
        assert_eq!(one("SELECT text FROM deleted_highlights"), "gone");
        assert_eq!(one("SELECT concat(status_set IS NULL) FROM reading"), "1");
    }

    #[test]
    fn places_stay_and_may_now_lack_a_percentage() {
        let mut db = Connection::open_in_memory().unwrap();
        configure(&db).unwrap();
        for migration in &MIGRATIONS[..8] {
            db.execute_batch(migration).unwrap();
        }
        db.pragma_update(None, "user_version", 8).unwrap();
        db.execute_batch(
            "INSERT INTO books (id, uuid, title, added_at, modified_at) VALUES (1, 'u', 'x', 0, 0);
             INSERT INTO places VALUES (1, 'epub', 'mac', '/a', NULL, 42.5, 7, 9);
             INSERT INTO kashkol_places VALUES (1, 'pdf', NULL, 3, 10.0, NULL, 9);",
        )
        .unwrap();
        migrate(&mut db).unwrap();
        let one = |sql: &str| -> String { db.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(
            one("SELECT concat_ws(',', format, source, place, percent, dom_version) FROM places"),
            "epub,mac,/a,42.5,7"
        );
        assert_eq!(
            one("SELECT concat_ws(',', format, page, percent) FROM kashkol_places"),
            "pdf,3,10.0"
        );
        db.execute("UPDATE places SET percent = NULL", []).unwrap();
        db.execute("UPDATE kashkol_places SET percent = NULL", [])
            .unwrap();
    }

    #[test]
    fn highlights_and_progress_survive() {
        for version in [1, 2] {
            let mut db = Connection::open_in_memory().unwrap();
            configure(&db).unwrap();
            for migration in &MIGRATIONS[..version] {
                db.execute_batch(migration).unwrap();
            }
            db.pragma_update(None, "user_version", version as i64)
                .unwrap();
            db.execute_batch(
                "INSERT INTO books (id, uuid, title, added_at, modified_at) VALUES (1, 'u', 'x', 0, 0);
                 INSERT INTO reading (book_id, percent, status) VALUES (1, 42.5, 'reading');
                 INSERT INTO highlights (id, book_id, text, note, chapter, page, created)
                 VALUES (3, 1, 'first', 'n', 'c', 7, '2026-12-01 10:00:00'), (9, 1, 'second', NULL, NULL, NULL, NULL);",
            )
            .unwrap();
            migrate(&mut db).unwrap();
            let found: i64 = db
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(found, MIGRATIONS.len() as i64);
            let one = |sql: &str| -> String { db.query_row(sql, [], |r| r.get(0)).unwrap() };
            assert_eq!(one("SELECT percent || status FROM reading"), "42.5reading");
            assert_eq!(
                one("SELECT group_concat(concat_ws(',', id, source, text, note, chapter, page, created), ';')
                     FROM (SELECT * FROM highlights ORDER BY id)"),
                "3,device,first,n,c,7,2026-12-01 10:00:00;9,device,second"
            );
            // An id is never used twice
            db.execute_batch(
                "DELETE FROM highlights WHERE id = 9;
                 INSERT INTO highlights (book_id, source, text) VALUES (1, 'mac', 'third');",
            )
            .unwrap();
            assert_eq!(one("SELECT CAST(max(id) AS TEXT) FROM highlights"), "10");
            // Deleting a book still takes its highlights along
            db.execute("DELETE FROM books", []).unwrap();
            assert_eq!(one("SELECT CAST(count(*) AS TEXT) FROM highlights"), "0");
        }
    }
}
