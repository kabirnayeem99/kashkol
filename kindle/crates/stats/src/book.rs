//! Which row of `book` a document is: by title, authors and partial MD5.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use md5::{Digest, Md5};
use rusqlite::{Connection, OptionalExtension, params};

use crate::merge;

/// A document, described as KOReader describes it.
#[derive(Clone, Debug, Default)]
pub struct Book {
    /// The metadata title, else the file name without its extension.
    pub title: String,
    pub authors: Option<String>,
    /// [`partial_md5`] of the file.
    pub md5: String,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub language: Option<String>,
    /// A PDF or other fixed-page document, whose title and authors older
    /// KOReader versions stored with a trailing zero.
    pub paged: bool,
}

/// KOReader's `util.partialMD5`: of 1 KiB samples at growing offsets.
pub fn partial_md5(path: &Path) -> io::Result<String> {
    const SAMPLE_BYTES: u64 = 1024;
    // After the start of the file: at this offset, then four times as far each
    // time.
    const FIRST_OFFSET: u64 = 1024;
    const LAST_STEP: i32 = 10;
    let mut file = File::open(path)?;
    let mut hash = Md5::new();
    let mut sample = Vec::with_capacity(SAMPLE_BYTES as usize);
    // LuaJIT's `lshift(1024, -2)` wraps to 0.
    for offset in std::iter::once(0).chain((0..=LAST_STEP).map(|i| FIRST_OFFSET << (2 * i))) {
        file.seek(SeekFrom::Start(offset))?;
        sample.clear();
        (&mut file).take(SAMPLE_BYTES).read_to_end(&mut sample)?;
        if sample.is_empty() {
            break;
        }
        hash.update(&sample);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

impl Book {
    pub(crate) fn authors_stored(&self) -> &str {
        self.authors.as_deref().unwrap_or("N/A")
    }

    /// The row of this book, if it has one.
    pub(crate) fn find(&self, db: &Connection) -> rusqlite::Result<Option<i64>> {
        let mut query = db
            .prepare_cached("SELECT id FROM book WHERE title = ?1 AND authors = ?2 AND md5 = ?3")?;
        let (title, authors) = (self.title.as_str(), self.authors_stored());
        let (zero_title, zero_authors) = (format!("{title}\0"), format!("{authors}\0"));
        let spellings = [
            (title, authors),
            (&zero_title, authors),
            (&zero_title, &zero_authors),
            (title, &zero_authors),
        ];
        let tried = if self.paged { spellings.len() } else { 1 };
        for (title, authors) in &spellings[..tried] {
            let found = query
                .query_row(params![title, authors, self.md5], |row| row.get(0))
                .optional()?;
            if found.is_some() {
                return Ok(found);
            }
        }
        // An old or replaced file of a book whose entries were made one.
        merge::entry_of(db, &self.md5)
    }

    pub(crate) fn series_stored(&self) -> String {
        match (&self.series, &self.series_index) {
            (Some(series), Some(index)) => format!("{series} #{index}"),
            (Some(series), None) => series.clone(),
            _ => "N/A".to_owned(),
        }
    }

    pub(crate) fn insert(
        &self,
        db: &Connection,
        pages: u32,
        now: i64,
        (highlights, notes): (u32, u32),
    ) -> rusqlite::Result<i64> {
        let series = self.series_stored();
        db.prepare_cached("INSERT INTO book VALUES(NULL, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 0)")?
            .insert(params![
                self.title,
                self.authors_stored(),
                notes,
                now,
                highlights,
                pages,
                series,
                self.language.as_deref().unwrap_or("N/A"),
                self.md5,
            ])
    }
}
