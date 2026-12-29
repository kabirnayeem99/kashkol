//! Where KOReader keeps the record of a book, and which of the copies it takes
//! when it opens the book, as its `docsettings.lua` does. Only ever read.

use crate::lua::{self, Lua};
use crate::sidecar::{parse_sidecar, sidecar_path, Sidecar};
use crate::Result;
use md5::{Digest, Md5};
use std::io::{self, Read, Seek, SeekFrom};

/// KOReader's folder for records kept apart from the books, by their paths
pub(crate) const BY_PATH: &str = "docsettings";
/// And its folder for those kept by the books' partial MD5
pub(crate) const BY_HASH: &str = "hashdocsettings";

/// Where `util.partialMD5` of KOReader reads, in KiB from the start of a file
pub(crate) const SAMPLES_KIB: [u64; 12] = [
    0, 1, 4, 16, 64, 256, 1024, 4096, 16_384, 65_536, 262_144, 1_048_576,
];
/// How much it reads at each of them
pub(crate) const SAMPLE_BYTES: u64 = 1024;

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

/// The partial MD5 of the samples of a file, one after the other
pub(crate) fn digest(samples: &[u8]) -> String {
    Md5::digest(samples)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const KIB: u64 = 1024;

/// What KOReader opens of the files it lists
pub(crate) const FORMATS: [&str; 9] = [
    "epub", "pdf", "mobi", "azw3", "azw", "fb2", "djvu", "cbz", "cbr",
];

pub(crate) fn is_book(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| FORMATS.contains(&ext.to_lowercase().as_str()))
}

/// The partial MD5 that KOReader knows a file by
pub(crate) fn partial_md5(file: &mut (impl Read + Seek)) -> io::Result<String> {
    let mut samples = Vec::new();
    for offset in SAMPLES_KIB {
        file.seek(SeekFrom::Start(offset * KIB))?;
        if file.by_ref().take(SAMPLE_BYTES).read_to_end(&mut samples)? == 0 {
            break;
        }
    }
    Ok(digest(&samples))
}

/// Where the record of the book at `book`, a full path as KOReader sees it, can
/// be: the most preferred first, each followed by the copy kept of it from
/// before. `md5` is the partial MD5 of the book, where it is known.
pub(crate) fn candidates(book: &str, koreader: &str, md5: Option<&str>) -> Vec<String> {
    let beside = sidecar_path(book);
    let by_path = format!("{koreader}/{BY_PATH}{beside}");
    let by_hash = md5.and_then(|md5| {
        let name = beside.rsplit('/').next()?;
        let part = md5.get(..2)?;
        Some(format!("{koreader}/{BY_HASH}/{part}/{md5}.sdr/{name}"))
    });
    [Some(beside), Some(by_path), by_hash]
        .into_iter()
        .flatten()
        .flat_map(|path| {
            let old = format!("{path}.old");
            [path, old]
        })
        .collect()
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
    let mut times: Vec<Option<i64>> = found.iter().map(|f| Some(f.as_ref()?.modified)).collect();
    // A kept copy never counts as newer than its own record
    for pair in times.chunks_mut(2) {
        if let [Some(record), Some(kept)] = pair {
            *record = (*record).max(*kept);
        }
    }
    let mut in_turn: Vec<(i64, Stored)> = times
        .into_iter()
        .zip(found)
        .filter_map(|(time, stored)| Some((time?, stored?)))
        .collect();
    // Stable, so the preferred stays first among equals
    in_turn.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    let mut damaged = None;
    for (modified, stored) in in_turn {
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
