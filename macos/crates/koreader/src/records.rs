//! Where KOReader keeps the record of a book, and which of the copies it takes
//! when it opens the book, as its `docsettings.lua` does. Only ever read.

use crate::lua::{self, Lua};
use crate::sidecar::{parse_sidecar, Sidecar};
use crate::Result;
use koreader_files::record;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) use koreader_files::checksum::{digest, partial_md5, SAMPLES_KIB, SAMPLE_BYTES};
pub(crate) use record::{BY_HASH, BY_PATH};

/// One copy of a record as found, and when it was last changed
pub(crate) struct Stored {
    pub(crate) contents: Vec<u8>,
    pub(crate) modified: i64,
}

/// The record of a book, as KOReader would read it
pub(crate) struct Record {
    pub(crate) sidecar: Sidecar,
    pub(crate) modified: i64,
}

/// What KOReader opens of the files it lists
pub(crate) const FORMATS: [&str; 9] = [
    "epub", "pdf", "mobi", "azw3", "azw", "fb2", "djvu", "cbz", "cbr",
];

pub(crate) fn is_book(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| FORMATS.contains(&ext.to_lowercase().as_str()))
}

/// Where the record of the book at `book`, a full path as KOReader sees it, can
/// be: the most preferred first, each followed by the copy kept of it from
/// before. `md5` is the partial MD5 of the book, where it is known.
pub(crate) fn candidates(book: &str, koreader: &str, md5: Option<&str>) -> Vec<String> {
    let name_start = book.rfind('/').map_or(0, |i| i + 1);
    let (parent, name) = book.split_at(name_start);
    let file = record::file_name(name);
    let beside = format!("{parent}{}/{file}", record::folder(name));
    let by_path = format!("{koreader}/{BY_PATH}{beside}");
    let by_hash = md5.and_then(|md5| {
        let folder = record::hash_folder(md5)?;
        Some(format!("{koreader}/{BY_HASH}/{folder}/{file}"))
    });
    [Some(beside), Some(by_path), by_hash]
        .into_iter()
        .flatten()
        .flat_map(|path| {
            let old = format!("{path}{}", record::BACKUP_SUFFIX);
            [path, old]
        })
        .collect()
}

/// Seconds since 1970 as KOReader and the e-reader's `stat` count them
fn time(seconds: i64) -> SystemTime {
    let since = Duration::from_secs(seconds.unsigned_abs());
    if seconds < 0 {
        UNIX_EPOCH - since
    } else {
        UNIX_EPOCH + since
    }
}

fn seconds(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs() as i64,
        Err(before) => -(before.duration().as_secs() as i64),
    }
}

/// KOReader passes over empty files and empty tables
fn is_written(contents: &[u8]) -> bool {
    match lua::parse(&String::from_utf8_lossy(contents)) {
        Ok(Lua::Table(items)) => !items.is_empty(),
        Ok(_) => false,
        // Said by parsing it as a record
        Err(_) => !contents.is_empty(),
    }
}

/// The record KOReader takes of `found`, which is in the order of
/// [`candidates`]: the one changed last, the more preferred of two changed at
/// once. An error only if none can be read and one is damaged.
pub(crate) fn opened(found: Vec<Option<Stored>>) -> Result<Option<Record>> {
    // Each record is followed by the copy kept of it
    let places = found.into_iter().enumerate().map(|(at, stored)| {
        stored.map(|stored| record::Copy {
            modified: time(stored.modified),
            backup: at % 2 == 1,
            item: stored,
        })
    });
    let in_turn = record::newest_first(places);
    let mut damaged = None;
    for (stored, modified) in in_turn {
        let modified = seconds(modified);
        if !is_written(&stored.contents) {
            continue;
        }
        match parse_sidecar(&stored.contents) {
            Ok(sidecar) => return Ok(Some(Record { sidecar, modified })),
            Err(e) => damaged = damaged.or(Some(e)),
        }
    }
    damaged.map_or(Ok(None), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(progress: u32, modified: i64) -> Option<Stored> {
        let contents = format!(r#"return {{ ["percent_finished"] = 0.{progress} }}"#);
        Some(Stored {
            contents: contents.into_bytes(),
            modified,
        })
    }

    fn taken(found: Vec<Option<Stored>>) -> Option<f64> {
        opened(found).unwrap()?.sidecar.progress
    }

    #[test]
    fn the_newest_counts_then_the_preferred() {
        assert_eq!(taken(vec![stored(1, 5), None, stored(2, 9)]), Some(20.0));
        assert_eq!(taken(vec![stored(1, 9), None, stored(2, 9)]), Some(10.0));
        // A kept copy that seems newer than its record does not replace it
        assert_eq!(taken(vec![stored(1, 5), stored(2, 9)]), Some(10.0));
        assert_eq!(taken(vec![None, stored(2, 9)]), Some(20.0));
        assert_eq!(taken(Vec::new()), None);
    }

    #[test]
    fn a_damaged_one_is_passed_over() {
        let damaged = || {
            Some(Stored {
                contents: b"return {".to_vec(),
                modified: 9,
            })
        };
        assert_eq!(taken(vec![damaged(), None, stored(2, 1)]), Some(20.0));
        assert!(opened(vec![damaged()]).is_err());
    }
}
