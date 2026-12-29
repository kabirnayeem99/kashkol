use crate::error::{Error, Result};
use crate::fold;
use crate::fsops::{Fingerprint, Stamp};
use crate::model::{
    Book, BookDetails, BookFile, CustomColumn, CustomValue, Highlight, MadeBy, Place,
    ReadingStatus, ReadingSummary, SavedPlaces,
};
use crate::names;
use book_files::format;
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use std::collections::BTreeMap;
use std::path::Path;

const LISTS: [&str; 3] = ["authors", "tags", "languages"];

#[derive(Debug, Clone)]
pub(crate) struct FileRow {
    pub id: i64,
    pub book_id: i64,
    pub name: String,
    pub key: String,
    pub format: String,
    pub print: Fingerprint,
    pub missing: bool,
    pub original: Option<String>,
}

impl FileRow {
    fn read(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            book_id: row.get("book_id")?,
            name: row.get("name")?,
            key: row.get("name_key")?,
            format: row.get("format")?,
            print: Fingerprint {
                sha256: row.get("sha256")?,
                stamp: Stamp {
                    size: row.get("size")?,
                    mtime_ns: row.get("mtime_ns")?,
                },
            },
            missing: row.get("missing")?,
            original: row.get("original_name")?,
        })
    }
}

pub(crate) struct NewBook<'a> {
    pub uuid: &'a str,
    pub calibre_uuid: Option<&'a str>,
    pub details: &'a BookDetails,
    pub cover: Option<&'a str>,
    pub added_at: i64,
}

pub(crate) fn insert_book(conn: &Connection, book: &NewBook) -> Result<i64> {
    conn.prepare_cached(
        "INSERT INTO books (uuid, calibre_uuid, title, cover, added_at, modified_at)
         VALUES (?1, ?2, '', ?3, ?4, ?4)",
    )?
    .execute(params![
        book.uuid,
        book.calibre_uuid,
        book.cover,
        book.added_at
    ])?;
    let id = conn.last_insert_rowid();
    write_details(conn, id, book.details, book.added_at)?;
    Ok(id)
}

pub(crate) fn write_details(
    conn: &Connection,
    id: i64,
    details: &BookDetails,
    modified_at: i64,
) -> Result<()> {
    let series = details.series.as_slice();
    conn.prepare_cached(
        "UPDATE books SET title = ?2, series = ?3, series_index = ?4, rating = ?5,
            publisher = ?6, pubdate = ?7, description = ?8, modified_at = ?9,
            find_title = ?10, find_authors = ?11, find_tags = ?12, find_series = ?13,
            sort_title = ?14, sort_author = ?15, sort_series = ?16
         WHERE id = ?1",
    )?
    .execute(params![
        id,
        details.title,
        details.series,
        details.series_index,
        details.rating_half_stars,
        details.publisher,
        details.pubdate,
        details.description,
        modified_at,
        findable(std::slice::from_ref(&details.title)),
        findable(&details.authors),
        findable(&details.tags),
        findable(series),
        fold::title_sort(&details.title),
        fold::author_sort(&details.authors),
        details
            .series
            .as_deref()
            .map(fold::title_sort)
            .unwrap_or_default(),
    ])?;
    for (table, values) in LISTS
        .iter()
        .zip([&details.authors, &details.tags, &details.languages])
    {
        conn.prepare_cached(&format!("DELETE FROM {table} WHERE book_id = ?1"))?
            .execute([id])?;
        let mut insert = conn.prepare_cached(&format!(
            "INSERT INTO {table} (book_id, position, value) VALUES (?1, ?2, ?3)"
        ))?;
        for (position, value) in values.iter().enumerate() {
            insert.execute(params![id, position as i64, value])?;
        }
    }
    conn.prepare_cached("DELETE FROM identifiers WHERE book_id = ?1")?
        .execute([id])?;
    let mut insert =
        conn.prepare_cached("INSERT INTO identifiers (book_id, type, value) VALUES (?1, ?2, ?3)")?;
    for (kind, value) in &details.identifiers {
        insert.execute(params![id, kind, value])?;
    }
    Ok(())
}

/// Which way of folding the kept words and orders were made by. One more when
/// [`fold::for_search`] or the orders change.
const FOLDING: &str = "2";

/// Makes the kept words and orders of every book anew if they were folded in an
/// earlier way.
pub(crate) fn fold_again(db: &mut Connection) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let kept: Option<String> = tx
        .query_row("SELECT value FROM meta WHERE key = 'folding'", [], |r| {
            r.get(0)
        })
        .optional()?;
    if kept.as_deref() == Some(FOLDING) {
        return Ok(());
    }
    let books: Vec<(i64, i64)> = tx
        .prepare("SELECT id, modified_at FROM books")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, modified_at) in books {
        write_details(&tx, id, &read_details(&tx, id)?, modified_at)?;
    }
    tx.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('folding', ?1)",
        [FOLDING],
    )?;
    tx.commit()?;
    Ok(())
}

fn findable(values: &[String]) -> String {
    let mut out = String::from("\n");
    for value in values {
        out.push_str(&fold::for_search(value));
        out.push('\n');
    }
    out
}

pub(crate) fn read_details(conn: &Connection, id: i64) -> Result<BookDetails> {
    let mut details = conn
        .prepare_cached(
            "SELECT title, series, series_index, rating, publisher, pubdate, description
             FROM books WHERE id = ?1",
        )?
        .query_row([id], |r| {
            Ok(BookDetails {
                title: r.get(0)?,
                series: r.get(1)?,
                series_index: r.get(2)?,
                rating_half_stars: r.get(3)?,
                publisher: r.get(4)?,
                pubdate: r.get(5)?,
                description: r.get(6)?,
                ..BookDetails::default()
            })
        })
        .optional()?
        .ok_or(Error::BookNotFound(id))?;
    for (table, values) in LISTS.iter().zip([
        &mut details.authors,
        &mut details.tags,
        &mut details.languages,
    ]) {
        *values = conn
            .prepare_cached(&format!(
                "SELECT value FROM {table} WHERE book_id = ?1 ORDER BY position"
            ))?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
    }
    details.identifiers = conn
        .prepare_cached("SELECT type, value FROM identifiers WHERE book_id = ?1")?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(details)
}

pub(crate) fn read_book(conn: &Connection, root: &Path, id: i64) -> Result<Book> {
    let details = read_details(conn, id)?;
    let (uuid, cover, pages, words, added_at, modified_at) = conn
        .prepare_cached(
            "SELECT uuid, cover, pages, words, added_at, modified_at FROM books WHERE id = ?1",
        )?
        .query_row([id], |r| {
            Ok((
                r.get(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?;
    let files = book_files(conn, id)?
        .into_iter()
        .map(|f| BookFile {
            id: f.id,
            path: root.join(&f.name),
            name: f.name,
            format: f.format,
            size: f.print.stamp.size,
            sha256: f.print.sha256,
            missing: f.missing,
            has_original: f.original.is_some(),
        })
        .collect();
    let highlight_count = conn
        .prepare_cached("SELECT count(*) FROM highlights WHERE book_id = ?1")?
        .query_row([id], |r| r.get(0))?;
    Ok(Book {
        id,
        uuid,
        title: details.title,
        authors: details.authors,
        tags: details.tags,
        series: details.series,
        series_index: details.series_index,
        rating_half_stars: details.rating_half_stars,
        publisher: details.publisher,
        pubdate: details.pubdate,
        languages: details.languages,
        description: details.description,
        identifiers: details.identifiers,
        cover: cover.map(|name| crate::library::covers_dir(root).join(name)),
        custom: custom_values(conn, id)?,
        pages,
        words,
        reading: read_reading(conn, id)?,
        highlight_count,
        files,
        added_at,
        modified_at,
    })
}

pub(crate) fn book_id_by(conn: &Connection, column: &str, value: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached(&format!("SELECT id FROM books WHERE {column} = ?1"))?
        .query_row([value], |r| r.get(0))
        .optional()?)
}

pub(crate) fn touch(conn: &Connection, id: i64, now: i64) -> Result<()> {
    let changed = conn
        .prepare_cached("UPDATE books SET modified_at = ?2 WHERE id = ?1")?
        .execute([id, now])?;
    if changed == 0 {
        return Err(Error::BookNotFound(id));
    }
    Ok(())
}

fn files_where(conn: &Connection, condition: &str, value: &str) -> Result<Vec<FileRow>> {
    let rows = conn
        .prepare_cached(&format!(
            "SELECT * FROM files WHERE {condition} ORDER BY missing, id"
        ))?
        .query_map([value], FileRow::read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn all_files(conn: &Connection) -> Result<Vec<FileRow>> {
    let rows = conn
        .prepare_cached("SELECT * FROM files ORDER BY id")?
        .query_map([], FileRow::read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn book_files(conn: &Connection, book_id: i64) -> Result<Vec<FileRow>> {
    let rows = conn
        .prepare_cached("SELECT * FROM files WHERE book_id = ?1 ORDER BY id")?
        .query_map([book_id], FileRow::read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn file_by_id(conn: &Connection, id: i64) -> Result<FileRow> {
    conn.prepare_cached("SELECT * FROM files WHERE id = ?1")?
        .query_row([id], FileRow::read)
        .optional()?
        .ok_or(Error::FileNotFound(id))
}

pub(crate) fn file_by_hash(conn: &Connection, sha256: &str) -> Result<Option<FileRow>> {
    let files = files_where(conn, "sha256 = ?1 OR original_sha256 = ?1", sha256)?;
    Ok(files
        .into_iter()
        .min_by_key(|f| (f.missing, f.print.sha256 != sha256)))
}

pub(crate) fn file_by_name(conn: &Connection, name: &str) -> Result<Option<FileRow>> {
    let key = names::key(name);
    Ok(files_where(conn, "name_key = ?1", &key)?.into_iter().next())
}

pub(crate) fn files_by_stem(conn: &Connection, name: &str) -> Result<Vec<FileRow>> {
    // Rows from before `kepub.epub` was one ending hold `.kepub` in their stem
    let condition = "stem_key = ?1 OR stem_key = ?1 || '.kepub'";
    files_where(conn, condition, &names::file_name_key(name))
}

pub(crate) fn insert_file(
    conn: &Connection,
    book_id: i64,
    name: &str,
    print: &Fingerprint,
) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO files (book_id, name, name_key, stem_key, format, size, mtime_ns, sha256)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        book_id,
        name,
        names::key(name),
        names::file_name_key(name),
        format::format_of(name),
        print.stamp.size,
        print.stamp.mtime_ns,
        print.sha256,
    ])?;
    Ok(())
}

pub(crate) fn update_file(
    conn: &Connection,
    file_id: i64,
    name: &str,
    print: &Fingerprint,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE files SET name = ?2, name_key = ?3, stem_key = ?4,
            -- A kepub.epub noted as EPUB stays one, as its places are kept by format
            format = CASE WHEN format = 'epub' AND ?5 = 'kepub' AND ?2 LIKE '%.kepub.epub'
                THEN format ELSE ?5 END,
            size = ?6, mtime_ns = ?7, sha256 = ?8, missing = 0
         WHERE id = ?1",
    )?
    .execute(params![
        file_id,
        name,
        names::key(name),
        names::file_name_key(name),
        format::format_of(name),
        print.stamp.size,
        print.stamp.mtime_ns,
        print.sha256,
    ])?;
    Ok(())
}

pub(crate) fn set_original(
    conn: &Connection,
    file_id: i64,
    original: Option<(&str, &str)>,
) -> Result<()> {
    let (name, sha256) = original.unzip();
    conn.prepare_cached("UPDATE files SET original_name = ?2, original_sha256 = ?3 WHERE id = ?1")?
        .execute(params![file_id, name, sha256])?;
    Ok(())
}

pub(crate) fn release_name(conn: &Connection, file_id: i64) -> Result<()> {
    conn.prepare_cached("UPDATE files SET name_key = '/moving/' || id WHERE id = ?1")?
        .execute([file_id])?;
    Ok(())
}

pub(crate) fn mark_missing(conn: &Connection, file_id: i64) -> Result<()> {
    conn.prepare_cached("UPDATE files SET missing = 1 WHERE id = ?1")?
        .execute([file_id])?;
    Ok(())
}

pub(crate) fn custom_columns(conn: &Connection) -> Result<Vec<(i64, CustomColumn)>> {
    let rows = conn
        .prepare_cached(
            "SELECT id, label, name, datatype, is_multiple, display
             FROM custom_columns ORDER BY id",
        )?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                CustomColumn {
                    label: r.get(1)?,
                    name: r.get(2)?,
                    datatype: r.get(3)?,
                    is_multiple: r.get(4)?,
                    display: r.get(5)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn insert_custom_column(conn: &Connection, column: &CustomColumn) -> Result<i64> {
    conn.execute(
        "INSERT INTO custom_columns (label, name, datatype, is_multiple, display)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            column.label,
            column.name,
            column.datatype,
            column.is_multiple,
            column.display
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub(crate) fn set_custom_value(
    conn: &Connection,
    book_id: i64,
    column_id: i64,
    value: Option<&CustomValue>,
) -> Result<()> {
    match value {
        Some(value) => {
            let json =
                serde_json::to_string(value).map_err(|e| Error::DamagedData(e.to_string()))?;
            conn.prepare_cached(
                "INSERT OR REPLACE INTO custom_values (book_id, column_id, value)
                 VALUES (?1, ?2, ?3)",
            )?
            .execute(params![book_id, column_id, json])?;
        }
        None => {
            conn.prepare_cached("DELETE FROM custom_values WHERE book_id = ?1 AND column_id = ?2")?
                .execute([book_id, column_id])?;
        }
    }
    Ok(())
}

fn custom_values(conn: &Connection, book_id: i64) -> Result<BTreeMap<String, CustomValue>> {
    let rows: Vec<(String, String)> = conn
        .prepare_cached(
            "SELECT c.label, v.value FROM custom_values v
             JOIN custom_columns c ON c.id = v.column_id WHERE v.book_id = ?1",
        )?
        .query_map([book_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|(label, json)| {
            let value = serde_json::from_str(&json)
                .map_err(|e| Error::DamagedData(format!("custom column {label}: {e}")))?;
            Ok((label, value))
        })
        .collect()
}

pub(crate) fn read_reading(conn: &Connection, book_id: i64) -> Result<ReadingSummary> {
    let found = conn
        .prepare_cached(
            "SELECT percent, status, rating, review, last_read FROM reading WHERE book_id = ?1",
        )?
        .query_row([book_id], |r| {
            Ok((
                r.get::<_, String>(1)?,
                ReadingSummary {
                    progress: r.get(0)?,
                    status: ReadingStatus::Unread,
                    koreader_stars: r.get(2)?,
                    review: r.get(3)?,
                    last_read: r.get(4)?,
                },
            ))
        })
        .optional()?;
    let Some((name, mut state)) = found else {
        return Ok(ReadingSummary::default());
    };
    state.status = ReadingStatus::from_name(&name)
        .ok_or_else(|| Error::DamagedData(format!("reading status {name}")))?;
    Ok(state)
}

pub(crate) fn status_chosen(conn: &Connection, book_id: i64) -> Result<Option<String>> {
    let day = conn
        .prepare_cached("SELECT status_set FROM reading WHERE book_id = ?1")?
        .query_row([book_id], |r| r.get(0))
        .optional()?;
    Ok(day.flatten())
}

/// After [`write_reading`], which makes the row
pub(crate) fn set_status_chosen(conn: &Connection, book_id: i64, day: &str) -> Result<()> {
    conn.prepare_cached("UPDATE reading SET status_set = ?2 WHERE book_id = ?1")?
        .execute(params![book_id, day])?;
    Ok(())
}

pub(crate) fn write_reading(
    conn: &Connection,
    book_id: i64,
    summary: &ReadingSummary,
) -> Result<()> {
    conn.execute(
        "INSERT INTO reading (book_id, percent, status, rating, review, last_read)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (book_id) DO UPDATE SET percent = excluded.percent, status = excluded.status,
             rating = excluded.rating, review = excluded.review, last_read = excluded.last_read",
        params![
            book_id,
            summary.progress,
            summary.status.name(),
            summary.koreader_stars,
            summary.review,
            summary.last_read
        ],
    )?;
    Ok(())
}

fn source_name(source: MadeBy) -> &'static str {
    match source {
        MadeBy::Mac => "mac",
        MadeBy::Koreader | MadeBy::Kashkol => "device",
    }
}

fn read_place(row: &Row) -> rusqlite::Result<Place> {
    Ok(Place {
        xpointer: row.get("place")?,
        page: row.get("page")?,
        progress: row.get("percent")?,
        dom_version: row.get("dom_version")?,
        updated_at: row.get("updated_at")?,
    })
}

pub(crate) fn place(
    conn: &Connection,
    book_id: i64,
    format: &str,
    source: MadeBy,
) -> Result<Option<Place>> {
    if source == MadeBy::Kashkol {
        return Ok(conn
            .prepare_cached("SELECT * FROM kashkol_places WHERE book_id = ?1 AND format = ?2")?
            .query_row(params![book_id, format], read_place)
            .optional()?);
    }
    Ok(conn
        .prepare_cached("SELECT * FROM places WHERE book_id = ?1 AND format = ?2 AND source = ?3")?
        .query_row(params![book_id, format, source_name(source)], read_place)
        .optional()?)
}

pub(crate) fn all_places(conn: &Connection, book_id: i64) -> Result<BTreeMap<String, SavedPlaces>> {
    let rows: Vec<(String, String, Place)> = conn
        .prepare_cached("SELECT * FROM places WHERE book_id = ?1")?
        .query_map([book_id], |r| {
            Ok((r.get("format")?, r.get("source")?, read_place(r)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut ans = BTreeMap::<String, SavedPlaces>::new();
    for (format, source, place) in rows {
        let places = ans.entry(format).or_default();
        if source == source_name(MadeBy::Mac) {
            places.mac = Some(place);
        } else {
            places.koreader = Some(place);
        }
    }
    let rows: Vec<(String, Place)> = conn
        .prepare_cached("SELECT * FROM kashkol_places WHERE book_id = ?1")?
        .query_map([book_id], |r| Ok((r.get("format")?, read_place(r)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (format, place) in rows {
        ans.entry(format).or_default().kashkol = Some(place);
    }
    Ok(ans)
}

pub(crate) fn write_place(
    conn: &Connection,
    book_id: i64,
    format: &str,
    source: MadeBy,
    place: &Place,
) -> Result<()> {
    if source == MadeBy::Kashkol {
        conn.prepare_cached(
            "INSERT OR REPLACE INTO kashkol_places
                (book_id, format, place, page, percent, dom_version, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?
        .execute(params![
            book_id,
            format,
            place.xpointer,
            place.page,
            place.progress,
            place.dom_version,
            place.updated_at
        ])?;
        return Ok(());
    }
    conn.prepare_cached(
        "INSERT OR REPLACE INTO places
            (book_id, format, source, place, page, percent, dom_version, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        book_id,
        format,
        source_name(source),
        place.xpointer,
        place.page,
        place.progress,
        place.dom_version,
        place.updated_at
    ])?;
    Ok(())
}

/// `YYYY-MM-DD HH:MM:SS`
pub(crate) fn local_time(conn: &Connection, unix_seconds: i64) -> Result<String> {
    Ok(conn
        .prepare_cached("SELECT datetime(?1, 'unixepoch', 'localtime')")?
        .query_row([unix_seconds], |r| r.get(0))?)
}

fn read_highlight(row: &Row) -> rusqlite::Result<Highlight> {
    let source: String = row.get("source")?;
    Ok(Highlight {
        id: row.get("id")?,
        source: if source == source_name(MadeBy::Mac) {
            MadeBy::Mac
        } else if row.get("kashkol")? {
            MadeBy::Kashkol
        } else {
            MadeBy::Koreader
        },
        text: row.get("text")?,
        note: row.get("note")?,
        chapter: row.get("chapter")?,
        page: row.get("page")?,
        created: row.get("created")?,
        start: row.get("start")?,
        end: row.get("end")?,
        rects: row.get("rects")?,
        color: row.get("color")?,
        style: row.get("style")?,
    })
}

pub(crate) fn read_highlights(conn: &Connection, book_id: i64) -> Result<Vec<Highlight>> {
    let rows = conn
        .prepare_cached("SELECT * FROM highlights WHERE book_id = ?1 ORDER BY source, id")?
        .query_map([book_id], read_highlight)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn highlight(conn: &Connection, id: i64) -> Result<(i64, Highlight)> {
    conn.prepare_cached("SELECT * FROM highlights WHERE id = ?1")?
        .query_row([id], |r| Ok((r.get("book_id")?, read_highlight(r)?)))
        .optional()?
        .ok_or(Error::HighlightNotFound(id))
}

pub(crate) fn insert_highlight(conn: &Connection, book_id: i64, h: &Highlight) -> Result<i64> {
    conn.prepare_cached(
        "INSERT INTO highlights (book_id, source, text, note, chapter, page, created,
            start, \"end\", rects, color, style, kashkol)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
    )?
    .execute(params![
        book_id,
        source_name(h.source),
        h.text,
        h.note,
        h.chapter,
        h.page,
        h.created,
        h.start,
        h.end,
        h.rects,
        h.color,
        h.style,
        h.source == MadeBy::Kashkol
    ])?;
    Ok(conn.last_insert_rowid())
}

pub(crate) fn update_highlight(conn: &Connection, h: &Highlight) -> Result<()> {
    conn.prepare_cached(
        "UPDATE highlights SET source = ?2, note = ?3, color = ?4, kashkol = ?5 WHERE id = ?1",
    )?
    .execute(params![
        h.id,
        source_name(h.source),
        h.note,
        h.color,
        h.source == MadeBy::Kashkol
    ])?;
    Ok(())
}

/// The highlights deleted on the e-reader, as far as needed to know them again
pub(crate) fn read_deleted(conn: &Connection, book_id: i64) -> Result<Vec<Highlight>> {
    let rows = conn
        .prepare_cached("SELECT * FROM deleted_highlights WHERE book_id = ?1")?
        .query_map([book_id], |r| {
            Ok(Highlight {
                text: r.get("text")?,
                page: r.get("page")?,
                start: r.get("start")?,
                end: r.get("end")?,
                ..Highlight::default()
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn write_deleted(conn: &Connection, book_id: i64, deleted: &[Highlight]) -> Result<()> {
    conn.prepare_cached("DELETE FROM deleted_highlights WHERE book_id = ?1")?
        .execute([book_id])?;
    let mut insert = conn.prepare_cached(
        "INSERT INTO deleted_highlights (book_id, text, page, start, \"end\")
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for h in deleted {
        insert.execute(params![book_id, h.text, h.page, h.start, h.end])?;
    }
    Ok(())
}

pub(crate) fn delete_highlight(conn: &Connection, id: i64) -> Result<()> {
    conn.prepare_cached("DELETE FROM highlights WHERE id = ?1")?
        .execute([id])?;
    Ok(())
}
