//! Kashkol's own store: KOReader's "docsettings" layout in Kashkol's data
//! folder, so that the same code reads and writes it. A book is known by its
//! path; one that was moved or renamed is known again by its fingerprint.

use crate::location::{self, Locations, MetadataFolder};
use crate::lua::{self, Table, Value};
use crate::safe::{self, Existing};
use crate::spelling::canonical;
use std::fs;
use std::path::{Path, PathBuf};

/// Under the data folder. The import makes it whole, by a rename.
pub(crate) const STORE: &str = "store";
const MAX_HISTORY: usize = 10_000;

/// KOReader's statistics database, as imported
pub fn statistics_file(data: &Path) -> PathBuf {
    data.join(STORE).join("statistics.sqlite3")
}

pub(crate) fn pointer(store: &Path, md5: &str) -> Option<PathBuf> {
    // It names a file, so it must be a checksum and nothing else
    (md5.len() == 32 && md5.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| store.join("fingerprints").join(md5))
}

/// What a pointer holds: the size of the book, then where it is
pub(crate) fn pointer_text(book: &str) -> Option<String> {
    let size = fs::metadata(book).ok()?.len();
    Some(format!("{size}\n{book}"))
}

fn read_pointer(file: &Path) -> Option<(u64, String)> {
    let text = String::from_utf8(safe::read(file, 4096).ok()??).ok()?;
    let (size, book) = text.split_once('\n')?;
    Some((size.parse().ok()?, canonical(book).into_owned()))
}

fn sdr(store: &Path, book: &str) -> PathBuf {
    let mut path = store.join("docsettings").into_os_string();
    path.push(format!("{}.sdr", location::stem(book)));
    path.into()
}

impl Locations {
    /// Kashkol's store in the data folder `data`
    pub fn own(data: &Path) -> Self {
        let store = data.join(STORE);
        Self {
            preferred: MetadataFolder::Dir,
            dir: Some(store.join("docsettings")),
            hash: None,
            store: Some(store),
        }
    }

    /// The folder of the store that holds what is the user's own about `book`
    /// (a full path): place, highlights, custom details and cover. `None` for
    /// other locations. [`Locations::follow_moves`] first, for moved books.
    pub fn own_folder(&self, book: &str) -> Option<PathBuf> {
        Some(sdr(self.store.as_deref()?, &canonical(book)))
    }

    /// Given all the books there are, takes along what was kept for those that
    /// were moved or renamed. Only a book of the same size as one that is
    /// gone is read for its fingerprint.
    pub fn follow_moves<'a>(&self, books: impl IntoIterator<Item = &'a str>) {
        let Some(store) = &self.store else { return };
        let Ok(entries) = fs::read_dir(store.join("fingerprints")) else {
            return;
        };
        let gone: std::collections::HashSet<u64> = entries
            .flatten()
            .filter_map(|e| read_pointer(&e.path()))
            .filter(|(_, book)| !Path::new(book).exists())
            .map(|(size, _)| size)
            .collect();
        if gone.is_empty() {
            return;
        }
        for book in books {
            let book = &*canonical(book);
            if fs::metadata(book).is_ok_and(|m| gone.contains(&m.len())) {
                self.follow(book);
            }
        }
    }

    /// Takes along what was kept for a book that was moved to `book`
    pub(crate) fn follow(&self, book: &str) {
        let Some(store) = &self.store else { return };
        let book = &*canonical(book);
        let new = sdr(store, book);
        if new.exists() {
            return;
        }
        let Ok(md5) = location::partial_md5(Path::new(book)) else {
            return;
        };
        let Some(pointer) = pointer(store, &md5) else {
            return;
        };
        let Some((_, old)) = read_pointer(&pointer) else {
            return;
        };
        // A copy of a book that is still there gets nothing
        if Path::new(&old).exists() {
            return;
        }
        let from = sdr(store, &old);
        let moved = new
            .parent()
            .is_some_and(|folder| fs::create_dir_all(folder).is_ok())
            && fs::rename(&from, &new).is_ok();
        if moved {
            // The file is named after the book's kind, which may have changed
            let (a, b) = (location::file_name(&old), location::file_name(book));
            if a != b {
                let _ = fs::rename(new.join(a), new.join(b));
            }
            self.remember(&md5, book);
        }
    }

    /// Notes where the book with this fingerprint is
    pub(crate) fn remember(&self, md5: &str, book: &str) {
        let Some(pointer) = self.store.as_deref().and_then(|s| pointer(s, md5)) else {
            return;
        };
        let Some(text) = pointer_text(book) else {
            return;
        };
        let same = safe::read(&pointer, 4096).is_ok_and(|b| b.as_deref() == Some(text.as_bytes()));
        if !same {
            // Without it only a later move is not followed
            let _ = pointer
                .parent()
                .map(fs::create_dir_all)
                .and_then(Result::ok)
                .map(|()| safe::write(&pointer, text.as_bytes(), Existing::Replace));
        }
    }
}

/// Where the book with this fingerprint (KOReader's partial MD5, as the
/// statistics have it) is now, if it was read or had anything to keep.
pub fn book_of_fingerprint(data: &Path, md5: &str) -> Option<PathBuf> {
    let (_, book) = read_pointer(&pointer(&data.join(STORE), md5)?)?;
    let book = PathBuf::from(book);
    book.is_file().then_some(book)
}

/// The books last read, the latest first, with the time in seconds since 1970:
/// KOReader's `history.lua`
pub fn history(data: &Path) -> Vec<(String, i64)> {
    let file = data.join(STORE).join("history.lua");
    let table = safe::read(&file, lua::MAX_BYTES)
        .ok()
        .flatten()
        .and_then(|bytes| lua::parse(&bytes));
    let list: Vec<(String, i64)> = table
        .iter()
        .flat_map(Table::list)
        .filter_map(|entry| {
            let Value::Table(entry) = entry else {
                return None;
            };
            Some((
                canonical(&entry.str("file")?).into_owned(),
                entry.number("time")? as i64,
            ))
        })
        .collect();
    latest_first(list)
}

/// One entry for each book, with its newest time
pub(crate) fn latest_first(mut list: Vec<(String, i64)>) -> Vec<(String, i64)> {
    list.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    let mut seen = std::collections::HashSet::new();
    list.retain(|entry| seen.insert(entry.0.clone()));
    list
}

/// Puts `book` first in the history
pub fn note_read(data: &Path, book: &str, now: i64) -> crate::Result<()> {
    let book = canonical(book).into_owned();
    if let Ok(md5) = location::partial_md5(Path::new(&book)) {
        Locations::own(data).remember(&md5, &book);
    }
    let mut list = history(data);
    list.retain(|entry| entry.0 != book);
    list.insert(0, (book, now));
    list.truncate(MAX_HISTORY);
    let store = data.join(STORE);
    let file = store.join("history.lua");
    crate::error::IoContext::context(fs::create_dir_all(&store), "create", &store)?;
    safe::write(&file, &history_file(&file, list), Existing::Replace)
}

pub(crate) fn history_file(file: &Path, list: Vec<(String, i64)>) -> Vec<u8> {
    let table = Table::from_list(list.into_iter().map(|(file, time)| {
        let mut entry = Table::default();
        entry.set("file", Some(file.into()));
        entry.set("time", Some((time as f64).into()));
        entry.into()
    }));
    lua::file(&file.to_string_lossy(), &table)
}
