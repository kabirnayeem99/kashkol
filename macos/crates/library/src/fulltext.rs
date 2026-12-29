//! Search inside all books. The index is `.library/search.db`, a cache of its
//! own that can be thrown away at any time: the app fills it again.

use crate::error::Result;
use crate::fold::{for_search, splits_words};
use crate::library::Library;
use crate::values::Progress;
use rusqlite::{params, Connection, ErrorCode, Transaction, TransactionBehavior};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use unicode_normalization::char::is_combining_mark;

const VERSION: i64 = 1;
const PASSAGE_MIN: usize = 500;
const PASSAGE_MAX: usize = 1000;
const CONTEXT: usize = 90;
const MAX_TERMS: usize = 32;

/// `words` holds the folded words and nothing else, the text to show is in
/// `passages`. Without M* the vowel signs of Bengali would split words.
const SCHEMA: &str = "
CREATE TABLE files (id INTEGER PRIMARY KEY, sha256 TEXT NOT NULL UNIQUE, first INTEGER NOT NULL, last INTEGER NOT NULL);
CREATE TABLE passages (id INTEGER PRIMARY KEY, chapter TEXT NOT NULL, page INTEGER, percent REAL NOT NULL, text TEXT NOT NULL);
CREATE VIRTUAL TABLE words USING fts5(folded, content='', contentless_delete=1,
    tokenize=\"unicode61 remove_diacritics 0 categories 'L* N* Co M*'\");
PRAGMA user_version = 1;
";

/// A book whose text is not in the index yet
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookToIndex {
    pub book_id: i64,
    pub sha256: String,
    pub format: String,
    pub path: PathBuf,
}

/// Part of a book: a chapter, or a page of a PDF. Paragraphs are lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextSection {
    pub chapter: String,
    pub page: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InsideMatch {
    pub chapter: String,
    pub page: Option<u32>,
    pub progress: Progress,
    pub before: String,
    pub matched: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BookMatches {
    pub book_id: i64,
    /// Passages with all the words, which may be more than `hits`
    pub count: u32,
    pub hits: Vec<InsideMatch>,
}

/// Opened when first needed, so that a bad cache never stops a library from opening
#[derive(Default)]
pub(crate) struct Index(Mutex<Option<Connection>>);

impl Index {
    /// Reading never creates the file or replaces one of another version, and
    /// gives None then. A damaged one is of no use to anybody and is removed.
    fn with<T>(
        &self,
        path: &Path,
        writing: bool,
        mut work: impl FnMut(&mut Connection) -> rusqlite::Result<T>,
    ) -> Result<Option<T>> {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut again = true;
        loop {
            let done = match slot.as_mut() {
                Some(db) => work(db),
                None if !writing && !path.exists() => return Ok(None),
                None => match connect(path) {
                    Ok(Some(db)) => {
                        *slot = Some(db);
                        continue;
                    }
                    Ok(None) if !writing => return Ok(None),
                    Ok(None) => {
                        remove(path);
                        if std::mem::take(&mut again) {
                            continue;
                        }
                        return Ok(None);
                    }
                    Err(e) => Err(e),
                },
            };
            match done {
                Err(e) if is_damage(&e) && std::mem::take(&mut again) => {
                    *slot = None;
                    remove(path);
                }
                done => return Ok(Some(done?)),
            }
        }
    }
}

/// None if the file is of another version
fn connect(path: &Path) -> rusqlite::Result<Option<Connection>> {
    let mut db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    let version = |db: &Connection| db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0));
    let mut found = version(&db)?;
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    db.execute_batch("PRAGMA synchronous = NORMAL")?;
    if found == 0 {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        found = version(&tx)?;
        let tables: i64 = tx.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
        if found == 0 && tables == 0 {
            tx.execute_batch(SCHEMA)?;
            found = VERSION;
        }
        tx.commit()?;
    }
    let tables: i64 = db.query_row(
        "SELECT count(*) FROM sqlite_master WHERE name IN ('files', 'passages', 'words')",
        [],
        |r| r.get(0),
    )?;
    Ok((found == VERSION && tables == 3).then_some(db))
}

fn is_damage(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}

fn remove(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        let _ = fs::remove_file(name);
    }
}

struct Word {
    range: Range<usize>,
    folded: String,
}

/// The one way text is cut into words, for the index, the query and the snippets
fn words(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut start = None;
    let end = std::iter::once((text.len(), ' '));
    for (at, c) in text.char_indices().chain(end) {
        if !splits_words(c) {
            start.get_or_insert(at);
        } else if let Some(from) = start.take() {
            let run = &text[from..at];
            let folded = if run.is_ascii() {
                run.chars()
                    .filter(|c| !matches!(c, '\'' | '`'))
                    .map(|c| c.to_ascii_lowercase())
                    .collect()
            } else {
                for_search(run)
            };
            // A ligature can fold into several words
            for word in folded.split(' ') {
                if word
                    .chars()
                    .any(|c| c.is_alphanumeric() && !is_combining_mark(c))
                {
                    words.push(Word {
                        range: from..at,
                        folded: word.to_owned(),
                    });
                }
            }
        }
    }
    words
}

/// Words that have to follow each other
#[derive(Debug, PartialEq)]
struct Term {
    words: Vec<String>,
    prefix: bool,
}

impl Term {
    fn is_at(&self, words: &[Word]) -> bool {
        words.len() >= self.words.len()
            && self.words.iter().zip(words).enumerate().all(|(i, (a, b))| {
                if self.prefix && i + 1 == self.words.len() {
                    b.folded.starts_with(a.as_str())
                } else {
                    b.folded == *a
                }
            })
    }
}

fn terms(query: &str) -> Vec<Term> {
    let mut terms: Vec<Term> = Vec::new();
    let mut last_unquoted = None;
    let parts: Vec<&str> = query.split(['"', '“', '”']).collect();
    for (i, part) in parts.iter().enumerate() {
        let quoted = i % 2 == 1;
        let typed: Vec<&str> = if quoted {
            vec![part]
        } else {
            part.split_whitespace().collect()
        };
        for text in typed {
            let words: Vec<String> = words(text).into_iter().map(|w| w.folded).collect();
            if words.is_empty() || terms.len() == MAX_TERMS {
                continue;
            }
            // A quote that was not closed yet is still being typed
            if !quoted || i + 1 == parts.len() {
                last_unquoted = Some(terms.len());
            }
            terms.push(Term {
                words,
                prefix: false,
            });
        }
    }
    if let Some(term) = last_unquoted.map(|i| &mut terms[i]) {
        term.prefix = term.words.last().is_some_and(|w| w.chars().count() >= 3);
    }
    terms
}

/// Words have no quotes in them, so this is always a valid FTS5 query
fn expression(terms: &[Term]) -> String {
    let phrases: Vec<String> = terms
        .iter()
        .map(|t| {
            let star = if t.prefix { "*" } else { "" };
            format!("\"{}\"{star}", t.words.join(" "))
        })
        .collect();
    phrases.join(" AND ")
}

fn one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        // Other spaces stay, as the reader looks for the text as it is
        if matches!(c, ' ' | '\n' | '\r' | '\t') {
            space = true;
            continue;
        }
        if std::mem::take(&mut space) {
            line.push(' ');
        }
        line.push(c);
    }
    if space {
        line.push(' ');
    }
    line
}

/// Before the match, the match and after it
fn snippet(text: &str, terms: &[Term]) -> (String, String, String) {
    let words = words(text);
    let mut found: Vec<(usize, Range<usize>)> = Vec::new();
    for at in 0..words.len() {
        for (number, term) in terms.iter().enumerate() {
            if term.is_at(&words[at..]) {
                let last = &words[at + term.words.len() - 1];
                found.push((number, words[at].range.start..last.range.end));
            }
        }
    }
    // Where most of the words are near each other, else the first
    let near = |range: &Range<usize>| {
        let from = found.partition_point(|(_, r)| r.start + 2 * CONTEXT < range.start);
        let mut seen = 0_u64;
        for (number, other) in &found[from..] {
            if other.start > range.start + 2 * CONTEXT {
                break;
            }
            seen |= 1 << number;
        }
        seen.count_ones()
    };
    let mut best: Option<(u32, Range<usize>)> = None;
    for (_, range) in &found {
        let score = near(range);
        if best.as_ref().is_none_or(|(most, _)| score > *most) {
            best = Some((score, range.clone()));
            if score as usize == terms.len() {
                break;
            }
        }
    }
    let mut range = best.map_or(0..0, |(_, range)| range);
    // Words of the query that stand together are marked together
    for (_, next) in &found {
        let between = text.get(range.end..next.start);
        if between.is_some_and(|gap| !gap.is_empty() && gap.trim().is_empty()) {
            range.end = next.end;
        }
    }
    let before = &text[..range.start];
    let before = match before.char_indices().rev().nth(CONTEXT) {
        Some((cut, _)) => {
            let tail = &before[cut..];
            let tail = tail.split_once(char::is_whitespace).map_or("", |(_, t)| t);
            format!("…{}", one_line(tail))
        }
        None => one_line(before).trim_start().to_owned(),
    };
    let after = &text[range.end..];
    let after = match after
        .char_indices()
        .nth(CONTEXT * if range.is_empty() { 2 } else { 1 })
    {
        Some((cut, _)) => {
            let head = &after[..cut];
            let head = head.rsplit_once(char::is_whitespace).map_or("", |(h, _)| h);
            format!("{}…", one_line(head))
        }
        None => one_line(after).trim_end().to_owned(),
    };
    (before, one_line(&text[range]), after)
}

/// Cuts a long paragraph at the end of a sentence, or else at a space
fn pieces(mut paragraph: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    while let Some((limit, _)) = paragraph.char_indices().nth(PASSAGE_MAX) {
        let half = paragraph
            .char_indices()
            .nth(PASSAGE_MIN)
            .map_or(0, |(at, _)| at);
        let head = &paragraph[..limit];
        let sentence = head
            .char_indices()
            .rev()
            .take_while(|(at, _)| *at >= half)
            .find(|(at, c)| {
                let next = paragraph[at + c.len_utf8()..].chars().next();
                *c == '。'
                    || matches!(c, '.' | '!' | '?' | '۔' | '؟' | '।' | '॥')
                        && next.is_some_and(char::is_whitespace)
            })
            .map(|(at, c)| at + c.len_utf8());
        let cut = sentence
            .or_else(|| head.rfind(char::is_whitespace).filter(|at| *at > 0))
            .unwrap_or_else(|| {
                // Not between a letter and its marks
                let boundary = std::iter::once(limit)
                    .chain(head.char_indices().rev().map(|(at, _)| at))
                    .find(|at| !paragraph[*at..].starts_with(is_combining_mark));
                boundary.filter(|at| *at > 0).unwrap_or(limit)
            });
        pieces.push(paragraph[..cut].trim_end());
        paragraph = paragraph[cut..].trim_start();
    }
    pieces.push(paragraph);
    pieces
}

struct Passage<'a> {
    chapter: &'a str,
    page: Option<u32>,
    progress: Progress,
    text: String,
    words: String,
}

/// Neighbouring paragraphs together, about 500 to 1000 characters
fn passages(sections: &[TextSection]) -> Vec<Passage<'_>> {
    let paragraphs = |s: &TextSection| -> usize {
        let lines = s.text.split('\n').map(str::trim);
        lines.map(|l| l.chars().count()).sum()
    };
    let total = sections.iter().map(paragraphs).sum::<usize>().max(1);
    let mut passages = Vec::new();
    let mut done = 0;
    for section in sections {
        let mut text = String::new();
        let (mut length, mut start) = (0, done);
        let mut flush = |text: &mut String, start: usize| {
            let text = std::mem::take(text);
            let folded: Vec<String> = words(&text).into_iter().map(|w| w.folded).collect();
            if !folded.is_empty() {
                passages.push(Passage {
                    chapter: &section.chapter,
                    page: section.page,
                    progress: Progress::of_part(start, total),
                    text,
                    words: folded.join(" "),
                });
            }
        };
        let lines = section.text.split('\n').map(str::trim);
        for piece in lines.filter(|l| !l.is_empty()).flat_map(pieces) {
            let more = piece.chars().count();
            if length > 0 && length + more > PASSAGE_MAX {
                flush(&mut text, start);
                length = 0;
            }
            if length == 0 {
                start = done;
            } else {
                text.push('\n');
            }
            text.push_str(piece);
            length += more;
            done += more;
            if length >= PASSAGE_MIN {
                flush(&mut text, start);
                length = 0;
            }
        }
        flush(&mut text, start);
    }
    passages
}

fn drop_file(tx: &Transaction, sha256: &str) -> rusqlite::Result<()> {
    let range = "BETWEEN (SELECT first FROM files WHERE sha256 = ?1)
                     AND (SELECT last FROM files WHERE sha256 = ?1)";
    tx.execute(&format!("DELETE FROM words WHERE rowid {range}"), [sha256])?;
    tx.execute(&format!("DELETE FROM passages WHERE id {range}"), [sha256])?;
    tx.execute("DELETE FROM files WHERE sha256 = ?1", [sha256])?;
    Ok(())
}

fn indexed(db: &Connection) -> rusqlite::Result<HashSet<String>> {
    db.prepare("SELECT sha256 FROM files")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// The file of a book that the reader opens, see `fileToRead` in the app
struct Readable {
    to_index: BookToIndex,
    sort_title: String,
}

impl Library {
    fn readable(&self, book_id: Option<i64>) -> Result<Vec<Readable>> {
        let db = self.db();
        let mut statement = db.prepare(
            "SELECT f.book_id, f.sha256, f.format, f.name, b.sort_title
             FROM files f JOIN books b ON b.id = f.book_id
             WHERE NOT f.missing AND (?1 IS NULL OR f.book_id = ?1)
             ORDER BY f.book_id, f.format <> 'epub', f.id",
        )?;
        let mut files: Vec<Readable> = statement
            .query_map([book_id], |r| {
                Ok(Readable {
                    to_index: BookToIndex {
                        book_id: r.get(0)?,
                        sha256: r.get(1)?,
                        format: r.get(2)?,
                        path: self.root().join(r.get::<_, String>(3)?),
                    },
                    sort_title: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        files.dedup_by_key(|f| f.to_index.book_id);
        Ok(files)
    }

    fn search_path(&self) -> PathBuf {
        self.data_dir().join("search.db")
    }

    /// The books whose text is still to be given to `index_text`. Also forgets
    /// files that are no longer in the library.
    pub fn books_to_index(&self) -> Result<Vec<BookToIndex>> {
        let files = self.readable(None)?;
        let kept: HashSet<String> = self
            .db()
            .prepare("SELECT sha256 FROM files")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let done = self
            .search_index()
            .with(&self.search_path(), true, |db| {
                let done = indexed(db)?;
                if done.iter().any(|sha| !kept.contains(sha)) {
                    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                    for sha in done.iter().filter(|sha| !kept.contains(*sha)) {
                        drop_file(&tx, sha)?;
                    }
                    tx.commit()?;
                }
                Ok(done)
            })?
            .unwrap_or_default();
        let mut seen = HashSet::new();
        Ok(files
            .into_iter()
            .map(|f| f.to_index)
            .filter(|book| !done.contains(&book.sha256) && seen.insert(book.sha256.clone()))
            .collect())
    }

    /// How many books `search_inside` cannot see yet. Changes nothing.
    pub fn books_not_indexed(&self) -> Result<u32> {
        let files = self.readable(None)?;
        let done = self
            .search_index()
            .with(&self.search_path(), false, |db| indexed(db))?
            .unwrap_or_default();
        let left = files.iter().filter(|f| !done.contains(&f.to_index.sha256));
        Ok(left.count() as u32)
    }

    /// For a file rewritten without a change to its text, so that it stays
    /// searchable and is not read again.
    pub fn keep_index(&self, old_sha256: &str, new_sha256: &str) -> Result<()> {
        let path = self.search_path();
        if !path.is_file() {
            return Ok(());
        }
        self.search_index().with(&path, true, |db| {
            db.execute(
                "UPDATE OR IGNORE files SET sha256 = ?2 WHERE sha256 = ?1",
                [old_sha256, new_sha256],
            )
        })?;
        Ok(())
    }

    /// An empty list says that there is no text to be had, so that it is not tried again
    pub fn index_text(&self, sha256: &str, sections: Vec<TextSection>) -> Result<()> {
        let passages = passages(&sections);
        self.search_index()
            .with(&self.search_path(), true, |db| {
                let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                drop_file(&tx, sha256)?;
                let first: i64 =
                    tx.query_row("SELECT ifnull(max(last), 0) + 1 FROM files", [], |r| {
                        r.get(0)
                    })?;
                let mut id = first;
                {
                    let mut text = tx.prepare_cached(
                        "INSERT INTO passages (id, chapter, page, percent, text) VALUES (?1, ?2, ?3, ?4, ?5)",
                    )?;
                    let mut index =
                        tx.prepare_cached("INSERT INTO words (rowid, folded) VALUES (?1, ?2)")?;
                    for p in &passages {
                        text.execute(params![id, p.chapter, p.page, p.progress, p.text])?;
                        index.execute(params![id, p.words])?;
                        id += 1;
                    }
                }
                // A file without text takes no numbers
                let (first, last) = if passages.is_empty() {
                    (0, -1)
                } else {
                    (first, id - 1)
                };
                tx.execute(
                    "INSERT INTO files (sha256, first, last) VALUES (?1, ?2, ?3)",
                    params![sha256, first, last],
                )?;
                tx.commit()
            })?;
        Ok(())
    }

    /// All words have to be in one passage. Books with the most such passages
    /// come first.
    pub fn search_inside(
        &self,
        text: &str,
        book_id: Option<i64>,
        max_books: u32,
        per_book: u32,
    ) -> Result<Vec<BookMatches>> {
        let terms = terms(text);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let files = self.readable(book_id)?;
        let found = self.search_index().with(&self.search_path(), false, |db| {
            let tx = db.transaction()?;
            search(&tx, &files, &terms, max_books as usize, per_book as usize)
        })?;
        Ok(found.unwrap_or_default())
    }
}

fn search(
    db: &Connection,
    files: &[Readable],
    terms: &[Term],
    max_books: usize,
    per_book: usize,
) -> rusqlite::Result<Vec<BookMatches>> {
    let mut wanted: HashMap<&str, Vec<&Readable>> = HashMap::new();
    for file in files {
        wanted.entry(&file.to_index.sha256).or_default().push(file);
    }
    struct File<'a> {
        first: i64,
        last: i64,
        books: &'a [&'a Readable],
        count: u32,
        shown: Vec<i64>,
    }
    let mut ranges = Vec::new();
    let mut statement =
        db.prepare("SELECT sha256, first, last FROM files WHERE last >= first ORDER BY first")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        if let Some(books) = wanted.get(row.get_ref(0)?.as_str()?) {
            ranges.push(File {
                first: row.get(1)?,
                last: row.get(2)?,
                books,
                count: 0,
                shown: Vec::new(),
            });
        }
    }
    let (Some(low), Some(high)) = (ranges.first(), ranges.last()) else {
        return Ok(Vec::new());
    };
    // Not bm25, which takes seconds for a common word
    let mut statement = db.prepare(
        "SELECT rowid FROM words WHERE words MATCH ?1 AND rowid BETWEEN ?2 AND ?3 ORDER BY rowid",
    )?;
    let mut rows = statement.query(params![expression(terms), low.first, high.last])?;
    let mut at = 0;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        while at < ranges.len() && ranges[at].last < id {
            at += 1;
        }
        let Some(file) = ranges.get_mut(at) else {
            break;
        };
        if id >= file.first {
            file.count += 1;
            if file.shown.len() < per_book {
                file.shown.push(id);
            }
        }
    }
    let mut books: Vec<(&Readable, &File)> = ranges
        .iter()
        .filter(|f| f.count > 0)
        .flat_map(|f| f.books.iter().map(move |book| (*book, f)))
        .collect();
    books.sort_by(|(a, x), (b, y)| {
        (y.count, &a.sort_title, a.to_index.book_id).cmp(&(
            x.count,
            &b.sort_title,
            b.to_index.book_id,
        ))
    });
    books.truncate(max_books);
    let mut passage =
        db.prepare("SELECT chapter, page, percent, text FROM passages WHERE id = ?1")?;
    books
        .into_iter()
        .map(|(book, file)| {
            let hits = file
                .shown
                .iter()
                .map(|id| {
                    passage.query_row([id], |r| {
                        let (before, matched, after) = snippet(r.get_ref(3)?.as_str()?, terms);
                        Ok(InsideMatch {
                            chapter: r.get(0)?,
                            page: r.get(1)?,
                            progress: r.get(2)?,
                            before,
                            matched,
                            after,
                        })
                    })
                })
                .collect::<rusqlite::Result<_>>()?;
            Ok(BookMatches {
                book_id: book.to_index.book_id,
                count: file.count,
                hits,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folded(text: &str) -> Vec<String> {
        words(text).into_iter().map(|w| w.folded).collect()
    }

    #[test]
    fn words_are_cut_as_fold_does() {
        for text in [
            "Hello, world! It's C++ & a@b #1 — ¿qué? ½ Ⓐ ﬁle",
            "می\u{200C}خواہم کتـــاب۔ مُحَمَّد، ۱۹۴۷ ﷺ",
            "আমি বই পড়ি। कि का",
        ] {
            let same = for_search(text).replace(['+', '#', '&', '@'], " ");
            let same: Vec<&str> = same.split_whitespace().collect();
            assert_eq!(folded(text), same, "{text}");
        }
        let text = "“The Café's” door";
        assert_eq!(&text[words(text)[1].range.clone()], "Café's");
    }

    #[test]
    fn queries() {
        let show = |q: &str| expression(&terms(q));
        assert_eq!(show("The Old sea"), "\"the\" AND \"old\" AND \"sea\"*");
        assert_eq!(show("sea of"), "\"sea\" AND \"of\"");
        assert_eq!(show("\"old man\" sea"), "\"old man\" AND \"sea\"*");
        assert_eq!(show("sea \"old man\""), "\"sea\"* AND \"old man\"");
        assert_eq!(show("\"old ma"), "\"old ma\"");
        assert_eq!(show("\"old man"), "\"old man\"*");
        assert_eq!(show("self-made ??? \u{64e} +"), "\"self made\"*");
        for odd in ["", "\"", "\"\"\"", "* AND OR NOT ( ) : ^", "- + #"] {
            let _ = expression(&terms(odd));
        }
        assert!(terms("\" ?! \"").is_empty());
    }

    #[test]
    fn passages_and_their_places() {
        let line = "A sentence of the book. ".repeat(10);
        let long = "Another sentence here. ".repeat(200);
        let sections = [
            TextSection {
                chapter: "One".into(),
                page: None,
                text: [line.as_str(); 8].join("\n\n"),
            },
            TextSection {
                chapter: "Two".into(),
                page: None,
                text: long,
            },
        ];
        let found = passages(&sections);
        assert!(found.iter().all(|p| p.text.chars().count() <= PASSAGE_MAX));
        assert!(found[0].text.chars().count() >= PASSAGE_MIN);
        assert_eq!(
            (found[0].progress, found[0].chapter),
            (Progress::NONE, "One")
        );
        assert!(found.windows(2).all(|w| w[0].progress < w[1].progress));
        let two: Vec<_> = found.iter().filter(|p| p.chapter == "Two").collect();
        assert!(two.len() > 4 && two.iter().all(|p| p.text.ends_with('.')));
        let marks = "a\u{64e}".repeat(1500);
        assert!(pieces(&marks).iter().all(|p| p.starts_with('a')));
    }

    #[test]
    fn snippets() {
        let text = format!(
            "{}the white\nwhale came.{}",
            "Call me Ishmael. ".repeat(20),
            " Some years ago.".repeat(20)
        );
        let (before, matched, after) = snippet(&text, &terms("\"white whale\""));
        assert_eq!(matched, "white whale");
        assert!(before.starts_with('…') && before.ends_with("Ishmael. the "));
        assert!(after.starts_with(" came.") && after.ends_with('…'));
        assert!(before.chars().count() <= CONTEXT + 2);
        let (_, matched, _) = snippet("کتاب میں لکھا ہے کہ مُحَمَّد آیا", &terms("محمد"));
        assert_eq!(matched, "مُحَمَّد");
        let (_, matched, _) = snippet("Then a white whale rose.", &terms("whale white"));
        assert_eq!(matched, "white whale");
    }
}
