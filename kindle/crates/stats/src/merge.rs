//! One book, one entry. KOReader begins a new entry when a file changes, as it
//! knows a book by title, authors and checksum. The entries that are surely of
//! one book are made one, and the checksums of the others are kept in a table of
//! Kashkol's own, which KOReader does not look at, so that an old file still
//! leads to it. Only ever for Kashkol's copy of the database.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::{Error, Statistics};

/// The checksums of entries that are gone, and the entry each is now. The row
/// with an empty checksum says that the entries of one book were made one.
const TABLE: &str =
    "CREATE TABLE IF NOT EXISTS kashkol_old_files (md5 TEXT PRIMARY KEY, id INTEGER NOT NULL)";

/// What [`Statistics::merge_duplicates`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub records_before: u64,
    pub records_after: u64,
    /// Entries that stayed and took in others.
    pub books: u64,
    /// Entries with a title that stands more than once still, grouped by it.
    pub doubtful: Vec<Vec<i64>>,
    /// Visits that two entries had alike, now kept once, and the seconds that
    /// were therefore counted twice before.
    pub doubles: u64,
    pub doubled_seconds: u64,
}

pub(crate) struct Record {
    pub id: i64,
    pub title: String,
    pub authors: String,
    pub language: String,
    pub series: String,
    pub md5: String,
    pub last_open: i64,
}

/// Without case, spacing and the zero that old KOReader versions stored, and
/// for Bangla in one spelling. Only for comparing.
pub(crate) fn plain(text: &str) -> String {
    let words: Vec<&str> = text.trim_end_matches('\0').split_whitespace().collect();
    bangla(&words.join(" ").to_lowercase())
}

/// NFC, as far as it changes Bangla, then without joiners, and the long vowel
/// signs ী and ূ as the short ones.
fn bangla(text: &str) -> String {
    let text = text
        .replace(['\u{200c}', '\u{200d}'], "")
        .replace("\u{9c7}\u{9be}", "\u{9cb}")
        .replace("\u{9c7}\u{9d7}", "\u{9cc}")
        // NFC takes these three apart.
        .replace('\u{9dc}', "\u{9a1}\u{9bc}")
        .replace('\u{9dd}', "\u{9a2}\u{9bc}")
        .replace('\u{9df}', "\u{9af}\u{9bc}");
    text.replace('\u{9c0}', "\u{9bf}")
        .replace('\u{9c2}', "\u{9c1}")
}

/// The years of a life, as catalogues write them: "1951-", "1890-1976".
fn is_years(word: &str) -> bool {
    /// A year of the last thousand has at least this many digits.
    const YEAR_DIGITS: usize = 3;
    word.chars().filter(char::is_ascii_digit).count() >= YEAR_DIGITS
        && word
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '–'))
}

/// The authors to compare by: each as its words in one order, without commas,
/// dots and years, and the authors in one order too.
pub(crate) fn authors_key(authors: &str) -> Vec<String> {
    let mut all: Vec<String> = authors
        .lines()
        .map(|author| {
            let author = plain(&author.replace([',', '.', '(', ')'], " "));
            let mut words: Vec<&str> = author.split(' ').filter(|w| !is_years(w)).collect();
            words.sort_unstable();
            words.dedup();
            words.join(" ")
        })
        .filter(|author| !author.is_empty())
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// The first part of a language tag, if one is named.
fn language(tag: &str) -> Option<String> {
    let first = plain(tag);
    let first = first.split(['-', '_']).next()?;
    (!first.is_empty() && first != "n/a").then(|| first.to_owned())
}

fn series(text: &str) -> Option<String> {
    let text = plain(text);
    (!text.is_empty() && text != "n/a").then_some(text)
}

/// Titles and authors that say nothing.
const ANY: [&str; 7] = [
    "", "n/a", "unknown", "untitled", "book", "ebook", "document",
];

fn says_nothing(text: &str) -> bool {
    ANY.contains(&plain(text).as_str())
}

fn known_author(authors: &str) -> bool {
    !authors_key(authors).is_empty() && !authors.lines().all(says_nothing)
}

/// Whether title and authors say which book it is.
pub(crate) fn names_a_book(title: &str, authors: &str) -> bool {
    !says_nothing(title) && known_author(authors)
}

/// Whether two languages or series allow one book: alike, or one not named.
fn agree(a: Option<String>, b: Option<String>) -> bool {
    a.zip(b).is_none_or(|(a, b)| a == b)
}

impl Record {
    /// Whether this may be the same book as one of its title and authors in
    /// that language and series.
    pub(crate) fn may_be(&self, other_language: &str, other_series: &str) -> bool {
        agree(language(&self.language), language(other_language))
            && agree(series(&self.series), series(other_series))
    }
}

pub(crate) fn records(db: &Connection) -> rusqlite::Result<Vec<Record>> {
    // Columns of the query.
    const LANGUAGE: usize = 3;
    const SERIES: usize = 4;
    const MD5: usize = 5;
    const LAST_OPEN: usize = 6;
    let mut query = db.prepare(
        "SELECT id, ifnull(title, ''), ifnull(authors, ''), ifnull(language, ''),
             ifnull(series, ''), ifnull(md5, ''), ifnull(last_open, 0)
         FROM book ORDER BY id",
    )?;
    let rows = query.query_map([], |row| {
        Ok(Record {
            id: row.get(0)?,
            title: row.get(1)?,
            authors: row.get(2)?,
            language: row.get(LANGUAGE)?,
            series: row.get(SERIES)?,
            md5: row.get(MD5)?,
            last_open: row.get(LAST_OPEN)?,
        })
    })?;
    rows.collect()
}

/// Whether two entries were read at once, which one copy of a book is not.
/// Visits that began in the same second are one visit noted twice.
fn read_at_once(db: &Connection, a: i64, b: i64) -> rusqlite::Result<bool> {
    db.prepare_cached(
        "SELECT EXISTS (
             SELECT 1 FROM page_stat_data AS a JOIN page_stat_data AS b
             ON b.id_book = ?2 AND b.start_time > a.start_time - 86400
                 AND b.start_time < a.start_time + a.duration
                 AND b.start_time + b.duration > a.start_time
                 AND b.start_time <> a.start_time
             WHERE a.id_book = ?1)",
    )?
    .query_row([a, b], |row| row.get(0))
}

/// The entries that are surely one book, and those that share a title beside.
struct Plan {
    sure: Vec<Vec<Record>>,
    doubtful: Vec<Vec<i64>>,
}

/// Whether these entries of one title can be one book.
fn can_be_one(db: &Connection, group: &[Record]) -> rusqlite::Result<bool> {
    for (i, a) in group.iter().enumerate() {
        for b in &group[i + 1..] {
            if !a.may_be(&b.language, &b.series)
                || read_at_once(db, a.id, b.id)?
                || read_at_once(db, b.id, a.id)?
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Two entries of a title that says enough, only one of them with an author.
fn one_lacks_its_author(titled: &[Record]) -> bool {
    /// A title of fewer words does not say enough.
    const TELLING_WORDS: usize = 3;
    matches!(titled, [a, b] if known_author(&a.authors) != known_author(&b.authors)
        && !says_nothing(&a.title)
        && plain(&a.title).split(' ').count() >= TELLING_WORDS)
}

fn plan(db: &Connection) -> rusqlite::Result<Plan> {
    let mut all = records(db)?;
    all.sort_by_cached_key(|r| (plain(&r.title), authors_key(&r.authors), r.id));
    let mut plan = Plan {
        sure: Vec::new(),
        doubtful: Vec::new(),
    };
    let mut all = all.into_iter().peekable();
    while let Some(first) = all.next() {
        let title = plain(&first.title);
        let mut titled = vec![first];
        while let Some(next) = all.next_if(|r| plain(&r.title) == title) {
            titled.push(next);
        }
        if titled.len() < 2 {
            continue;
        }
        if one_lacks_its_author(&titled) && can_be_one(db, &titled)? {
            plan.sure.push(titled);
            continue;
        }
        let mut ids: Vec<i64> = titled.iter().map(|r| r.id).collect();
        ids.sort_unstable();
        // Entries left standing for this title once the sure ones are one.
        let mut left = 0;
        let mut titled = titled.into_iter().peekable();
        while let Some(first) = titled.next() {
            let authors = authors_key(&first.authors);
            let mut group = vec![first];
            while let Some(next) = titled.next_if(|r| authors_key(&r.authors) == authors) {
                group.push(next);
            }
            if group.len() > 1
                && names_a_book(&group[0].title, &group[0].authors)
                && can_be_one(db, &group)?
            {
                left += 1;
                plan.sure.push(group);
            } else {
                left += group.len();
            }
        }
        if left > 1 {
            plan.doubtful.push(ids);
        }
    }
    Ok(plan)
}

fn has_table(db: &Connection) -> rusqlite::Result<bool> {
    db.prepare_cached("SELECT 1 FROM sqlite_master WHERE name = 'kashkol_old_files'")?
        .exists([])
}

/// The entry that an old checksum now stands for.
pub(crate) fn entry_of(db: &Connection, md5: &str) -> rusqlite::Result<Option<i64>> {
    if md5.is_empty() || !has_table(db)? {
        return Ok(None);
    }
    db.prepare_cached(
        "SELECT book.id FROM kashkol_old_files AS old JOIN book ON book.id = old.id
         WHERE old.md5 = ?1",
    )?
    .query_row([md5], |row| row.get(0))
    .optional()
}

/// Notes that the checksum entry `from` has now is to lead to `to`.
pub(crate) fn remember(db: &Connection, from: i64, to: i64) -> rusqlite::Result<()> {
    db.execute_batch(TABLE)?;
    db.execute(
        "INSERT OR REPLACE INTO kashkol_old_files
         SELECT md5, ?2 FROM book WHERE id = ?1 AND md5 <> ''",
        params![from, to],
    )?;
    Ok(())
}

/// Moves the page rows of `from` to `to` and drops `from`. Of a visit that both
/// have, the longer is kept. Returns how many there were and the seconds of the
/// shorter ones.
pub(crate) fn merge(db: &Connection, from: i64, to: i64) -> rusqlite::Result<(u64, u64)> {
    let doubles = db.query_row(
        "SELECT count(*), ifnull(sum(min(a.duration, b.duration)), 0)
         FROM page_stat_data AS a JOIN page_stat_data AS b
         ON b.id_book = ?2 AND b.page = a.page AND b.start_time = a.start_time
         WHERE a.id_book = ?1",
        [from, to],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
    )?;
    remember(db, from, to)?;
    db.execute(
        "UPDATE kashkol_old_files SET id = ?2 WHERE id = ?1 AND md5 <> ''",
        [from, to],
    )?;
    db.execute(
        "INSERT INTO page_stat_data
         SELECT ?2, page, start_time, duration, total_pages
         FROM page_stat_data WHERE id_book = ?1
         ON CONFLICT (id_book, page, start_time) DO UPDATE
         SET duration = excluded.duration, total_pages = excluded.total_pages
         WHERE excluded.duration > duration",
        [from, to],
    )?;
    db.execute(
        "UPDATE book SET
             (highlights, notes, last_open) =
                 (SELECT max(ifnull(book.highlights, 0), ifnull(o.highlights, 0)),
                         max(ifnull(book.notes, 0), ifnull(o.notes, 0)),
                         max(ifnull(book.last_open, 0), ifnull(o.last_open, 0))
                  FROM book AS o WHERE o.id = ?1)
         WHERE id = ?2",
        [from, to],
    )?;
    db.execute("DELETE FROM page_stat_data WHERE id_book = ?1", [from])?;
    db.execute("DELETE FROM book WHERE id = ?1", [from])?;
    Ok((
        u64::try_from(doubles.0).unwrap_or(0),
        u64::try_from(doubles.1).unwrap_or(0),
    ))
}

/// The totals KOReader keeps in `book`.
pub(crate) fn count_totals(db: &Connection, id: i64) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE book SET (total_read_pages, total_read_time) =
             (SELECT count(DISTINCT page), sum(duration) FROM page_stat WHERE id_book = ?1)
         WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

/// The copy of the database as it was before entries were made one.
fn copy_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".before-merge");
    name.into()
}

/// Writes a whole and sound copy, in place of an older one.
fn keep_copy(db: &Connection, path: &Path) -> Result<(), Error> {
    let copy = copy_of(path);
    let mut partial = copy.as_os_str().to_owned();
    partial.push(".part");
    let partial = PathBuf::from(partial);
    // Left by a copy that was cut off.
    let _ = fs::remove_file(&partial);
    let written = db
        .execute("VACUUM INTO ?1", [partial.to_string_lossy()])
        .map_err(Error::from)
        .and_then(|_| {
            fs::File::open(&partial)?.sync_all()?;
            fs::rename(&partial, &copy)?;
            // Unlike elsewhere, a folder that cannot be synced is an error:
            // the database is changed only after a copy that is surely there.
            replace_file::sync_folder(&copy)?;
            Ok(())
        });
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

impl Statistics {
    /// Makes one entry of those that are surely of one book, in one
    /// transaction, after keeping a copy of the file as it was. The entry that
    /// stays is one whose file is `present`, else the last opened. Done once
    /// for a database: `None` if it was, or if there is none to write to.
    pub fn merge_duplicates(
        &mut self,
        present: &dyn Fn(&str) -> bool,
    ) -> Result<Option<Merged>, Error> {
        if !self.path.is_file() {
            return Ok(None);
        }
        let merged = self.merge_now(present);
        self.release();
        merged
    }

    fn merge_now(&mut self, present: &dyn Fn(&str) -> bool) -> Result<Option<Merged>, Error> {
        if self.is_read_only()? {
            return Ok(None);
        }
        let done = |db: &Connection| -> rusqlite::Result<bool> {
            Ok(has_table(db)?
                && db
                    .prepare("SELECT 1 FROM kashkol_old_files WHERE md5 = ''")?
                    .exists([])?)
        };
        let db = self.db()?;
        if done(db)? {
            return Ok(None);
        }
        if !plan(db)?.sure.is_empty() {
            keep_copy(db, &self.path)?;
        }
        let Some(open) = self.open.get_mut() else {
            return Ok(None);
        };
        let tx = open
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if done(&tx)? {
            return Ok(None);
        }
        let count = |db: &Connection| {
            db.query_row("SELECT count(*) FROM book", [], |row| row.get::<_, i64>(0))
                .map(|n| u64::try_from(n).unwrap_or(0))
        };
        let Plan { sure, doubtful } = plan(&tx)?;
        let mut merged = Merged {
            records_before: count(&tx)?,
            books: sure.len() as u64,
            doubtful,
            ..Merged::default()
        };
        tx.execute_batch(TABLE)?;
        for mut group in sure {
            group.sort_by_cached_key(|r| (present(&r.md5), r.last_open, r.id));
            let Some(stays) = group.pop() else {
                continue;
            };
            for gone in &group {
                let (doubles, seconds) = merge(&tx, gone.id, stays.id)?;
                merged.doubles += doubles;
                merged.doubled_seconds += seconds;
            }
            // An author who is known is not given up.
            if !known_author(&stays.authors)
                && let Some(named) = group.iter().find(|r| known_author(&r.authors))
            {
                tx.execute(
                    "UPDATE OR IGNORE book SET authors = ?1 WHERE id = ?2",
                    params![named.authors, stays.id],
                )?;
            }
            // Its own too: another file's title may be spelled otherwise.
            remember(&tx, stays.id, stays.id)?;
            count_totals(&tx, stays.id)?;
        }
        tx.execute("INSERT INTO kashkol_old_files VALUES ('', 0)", [])?;
        merged.records_after = count(&tx)?;
        tx.commit()?;
        Ok(Some(merged))
    }
}
