//! What the Kashkol app on a Kindle notes about books, which is only ever read.
//! It keeps it in its own folder, in KOReader's formats: one metadata file for
//! each book under `docsettings`, by the book's full path.

use crate::disk::{read, DISK, MAX_BOOKS, MAX_DEPTH};
use crate::lua;
use crate::sidecar::{parse_sidecar, sidecar_path, Sidecar};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// From where the disk of the Kindle begins
pub(crate) const STORE: &str = "kashkol/data/store";
/// Where the Kindle itself sees its disk

#[derive(Debug, Clone, PartialEq)]
pub struct KashkolRecord {
    pub sidecar: Sidecar,
    /// Read in Kashkol after KOReader, as far as the Kindle tells
    pub newer: bool,
    /// When Kashkol took over KOReader's data, Unix seconds
    pub imported: i64,
}

/// The data of Kashkol is of a version this knows
pub(crate) fn is_store_ready(mark: &[u8]) -> bool {
    mark == b"version 1\n"
}

/// The Kindle has two names for its disk
pub(crate) fn one_path_for_kindle_disk(path: &str) -> Cow<'_, str> {
    match path.strip_prefix("/mnt/base-us/") {
        Some(rest) => Cow::Owned(format!("{DISK}/{rest}")),
        None => Cow::Borrowed(path),
    }
}

/// When each book was last opened, from a `history.lua`
pub(crate) fn last_opened_times(contents: &[u8]) -> HashMap<String, i64> {
    let mut ans = HashMap::new();
    let Ok(list) = lua::parse(&String::from_utf8_lossy(contents)) else {
        return ans;
    };
    for entry in list.list() {
        let (Some(file), Some(time)) = (entry.str("file"), entry.number("time")) else {
            continue;
        };
        let newest = ans
            .entry(one_path_for_kindle_disk(file).into_owned())
            .or_insert(0);
        *newest = (time as i64).max(*newest);
    }
    ans
}

/// Whether Kashkol's was read after KOReader's: by the times the reading apps noted
/// where both did, else by when the files changed.
pub(crate) fn is_newer(kashkol: (Option<i64>, i64), koreader: (Option<i64>, Option<i64>)) -> bool {
    match (kashkol.0, koreader.0) {
        (Some(a), Some(b)) if a != b => a > b,
        _ => koreader.1.is_none_or(|other| kashkol.1 >= other),
    }
}

/// What Kashkol keeps on a Kindle that is a disk
pub(crate) struct Store {
    folder: PathBuf,
    imported: i64,
    history: HashMap<String, i64>,
}

/// Kashkol's data on the disk at a root
pub(crate) enum Found {
    /// None, or not yet taken over from KOReader
    Nothing,
    /// Of a version this does not know, so nothing on the disk can be weighed
    /// against it
    Unknown,
    Store(Store),
}

impl Store {
    pub(crate) fn find(root: &Path) -> Found {
        let folder = root.join(STORE);
        let Some((mark, imported)) = read(&folder.join("done")) else {
            return Found::Nothing;
        };
        if !is_store_ready(&mark) {
            return Found::Unknown;
        }
        let history = read(&folder.join("history.lua")).map(|(c, _)| last_opened_times(&c));
        Found::Store(Self {
            folder,
            imported,
            history: history.unwrap_or_default(),
        })
    }

    /// The books it noted something about, as paths from where the disk begins
    pub(crate) fn books(&self) -> Vec<String> {
        let mut paths = Vec::new();
        let docsettings = self.folder.join("docsettings");
        find_sidecars(
            &docsettings.join(DISK.trim_start_matches('/')),
            "",
            &mut paths,
            0,
        );
        paths
    }

    /// What it noted about the book at `path`. `theirs` is when KOReader last
    /// opened it and when its record changed.
    pub(crate) fn book(
        &self,
        path: &str,
        theirs: (Option<i64>, Option<i64>),
    ) -> Option<KashkolRecord> {
        let full = format!("{DISK}/{path}");
        let central = format!("docsettings{}", sidecar_path(&full));
        let (contents, modified) = read(&self.folder.join(central))?;
        let newer = is_newer((self.history.get(&full).copied(), modified), theirs);
        Some(KashkolRecord {
            sidecar: parse_sidecar(&contents).ok()?,
            newer,
            imported: self.imported,
        })
    }
}

/// The metadata files of the store, as the paths of their books from where the
/// disk begins
fn find_sidecars(folder: &Path, under: &str, found: &mut Vec<String>, depth: u32) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let (Some(name), Ok(kind)) = (
            entry.file_name().to_str().map(str::to_owned),
            entry.file_type(),
        ) else {
            continue;
        };
        if found.len() >= MAX_BOOKS || !kind.is_dir() || depth > MAX_DEPTH {
            continue;
        }
        let Some(stem) = name.strip_suffix(".sdr") else {
            find_sidecars(&entry.path(), &format!("{under}{name}/"), found, depth + 1);
            continue;
        };
        let Ok(files) = fs::read_dir(entry.path()) else {
            continue;
        };
        found.extend(files.flatten().filter_map(|file| {
            let name = file.file_name();
            let ext = name
                .to_str()?
                .strip_prefix("metadata.")?
                .strip_suffix(".lua")?;
            Some(format!("{under}{stem}.{ext}"))
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_kindle_disk;

    #[test]
    fn the_times_noted_count_before_those_of_the_files() {
        assert!(is_newer((Some(2), 0), (Some(1), Some(9))));
        assert!(!is_newer((Some(1), 9), (Some(2), Some(0))));
        assert!(is_newer((None, 5), (Some(2), Some(5))));
        assert!(!is_newer((Some(2), 4), (Some(2), Some(5))));
        assert!(is_newer((None, 0), (None, None)));
    }

    #[test]
    fn five_thousand_books() {
        let disk = std::env::temp_dir().join(format!("kashkol-many-{}", std::process::id()));
        let store = disk.join(STORE);
        for i in 0..5000 {
            let sdr = store.join(format!("docsettings/mnt/us/books/{i}.sdr"));
            fs::create_dir_all(&sdr).unwrap();
            fs::create_dir_all(disk.join("books")).unwrap();
            fs::write(disk.join(format!("books/{i}.epub")), "x").unwrap();
            fs::write(sdr.join("metadata.epub.lua"), "return {}").unwrap();
        }
        fs::write(store.join("done"), "version 1\n").unwrap();
        let books = read_kindle_disk(&disk);
        assert_eq!(books.len(), 5000);
        assert!(books
            .iter()
            .all(|b| b.kashkol.as_ref().is_some_and(|k| k.newer) && b.koreader.is_none()));
        fs::remove_dir_all(&disk).unwrap();
    }
}
