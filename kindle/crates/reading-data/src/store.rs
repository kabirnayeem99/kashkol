//! Kashkol's own store: KOReader's "docsettings" layout in Kashkol's data
//! folder, so that the same code reads and writes it. A book is known by its
//! path; one that was moved or renamed is known again by its fingerprint.

use crate::folders::{self, MetadataFolder, RecordFolders};
use crate::lua::{self, Key, Table, Value};
use crate::plain_copy;
use crate::safe::{self, Existing};
use crate::spelling::canonical;
use koreader_files::record;
use koreader_files::store_layout::{
    COLLECTIONS, FINGERPRINTS, HISTORY, MOVED_NOTE, READ_AGAIN, RECORDS, STATISTICS, STORE,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_HISTORY: usize = 10_000;
/// A pointer or a note of a moved book holds a path and a number
const MOST_NOTE_BYTES: usize = 4096;
/// An MD5 as it is written
const MD5_HEX_CHARS: usize = 32;

/// KOReader's statistics database, as imported
pub fn statistics_file(data: &Path) -> PathBuf {
    data.join(STORE).join(STATISTICS)
}

pub(crate) fn pointer(store: &Path, md5: &str) -> Option<PathBuf> {
    // It names a file, so it must be a checksum and nothing else
    (md5.len() == MD5_HEX_CHARS && md5.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| store.join(FINGERPRINTS).join(md5))
}

/// The last change of the metadata kept in `folder`
fn stamp(folder: &Path) -> Option<u128> {
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            name.to_string_lossy().starts_with(record::FILE_PREFIX)
        })
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|t| t.as_nanos())
        .max()
}

/// Where the book of `folder` went, if nothing was saved there since
fn left_behind(folder: &Path) -> Option<String> {
    let note =
        String::from_utf8(safe::read(&folder.join(MOVED_NOTE), MOST_NOTE_BYTES).ok()??).ok()?;
    let (then, went) = note.split_once('\n')?;
    (then.parse().ok() == stamp(folder)).then(|| went.to_owned())
}

/// The files of `from` into the new folder `to`, the metadata file under the
/// name for its new kind
fn copy_files(from: &Path, to: &Path, (was, is): (&str, &str)) -> std::io::Result<()> {
    let entries = fs::read_dir(from)?;
    fs::create_dir_all(to)?;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if name == MOVED_NOTE || !entry.file_type()?.is_file() {
            continue;
        }
        let name = match name.to_str() {
            Some(n) if n.starts_with(was) => format!("{is}{}", &n[was.len()..]).into(),
            _ => name,
        };
        let file = to.join(name);
        fs::copy(entry.path(), &file)?;
        fs::File::open(file)?.sync_all()?;
    }
    Ok(())
}

/// What a pointer holds: the size of the book, then where it is
pub(crate) fn pointer_text(book: &str) -> Option<String> {
    let size = fs::metadata(book).ok()?.len();
    Some(format!("{size}\n{book}"))
}

fn read_pointer(file: &Path) -> Option<(u64, String)> {
    let text = String::from_utf8(safe::read(file, MOST_NOTE_BYTES).ok()??).ok()?;
    let (size, book) = text.split_once('\n')?;
    Some((size.parse().ok()?, canonical(book).into_owned()))
}

pub(crate) fn sdr(store: &Path, book: &str) -> PathBuf {
    let mut path = store.join(RECORDS).into_os_string();
    path.push(record::folder(book));
    path.into()
}

impl RecordFolders {
    /// Kashkol's store in the data folder `data`
    pub fn own(data: &Path) -> Self {
        let store = data.join(STORE);
        Self {
            preferred: MetadataFolder::Dir,
            dir: Some(store.join(RECORDS)),
            hash: None,
            store: Some(store),
        }
    }

    /// The folder of the store that holds what is the user's own about `book`
    /// (a full path): place, highlights, custom details and cover. `None` for
    /// other locations. [`RecordFolders::follow_moves`] first, for moved books.
    pub fn own_folder(&self, book: &str) -> Option<PathBuf> {
        Some(sdr(self.store.as_deref()?, &canonical(book)))
    }

    /// Given all the books there are, takes along what was kept for those that
    /// were moved or renamed. A book is read for its fingerprint only if it
    /// is of the same size as one that is gone, was replaced, or has the name
    /// one was moved away from.
    pub fn follow_moves<'a>(&self, books: impl IntoIterator<Item = &'a str>) {
        let Some(store) = &self.store else { return };
        let Ok(entries) = fs::read_dir(store.join(FINGERPRINTS)) else {
            return;
        };
        let mut gone = HashSet::new();
        for (size, book) in entries.flatten().filter_map(|e| read_pointer(&e.path())) {
            match fs::metadata(&book) {
                Err(_) => {
                    gone.insert(size);
                }
                // Replaced under its name: known by the new content too, so
                // that it is followed if it is moved before it is opened.
                Ok(file) if file.len() != size => {
                    if let Ok(md5) = folders::partial_md5(Path::new(&book)) {
                        self.remember(&md5, &book);
                    }
                }
                Ok(_) => {}
            }
        }
        for book in books {
            let book = &*canonical(book);
            self.drop_left_behind(book);
            if fs::metadata(book).is_ok_and(|m| gone.contains(&m.len())) {
                self.follow(book);
            }
        }
    }

    /// Takes along what was kept for a book that was moved to `book`. It is
    /// copied: what was under the old name stays, in case that comes back.
    pub(crate) fn follow(&self, book: &str) {
        let Some(store) = &self.store else { return };
        let book = &*canonical(book);
        let new = sdr(store, book);
        // What is there is another's, unless a book moved away left it.
        let replaced = new.exists();
        if replaced && left_behind(&new).is_none() {
            return;
        }
        let Ok(md5) = folders::partial_md5(Path::new(book)) else {
            return;
        };
        let Some(pointer) = pointer(store, &md5) else {
            return;
        };
        let Some((_, old)) = read_pointer(&pointer) else {
            return;
        };
        // A copy of a book that is still there gets nothing
        if old == book || Path::new(&old).exists() {
            return;
        }
        let from = sdr(store, &old);
        // Whole or not at all
        let part = new.with_extension("part");
        let _ = fs::remove_dir_all(&part);
        let (was, is) = (folders::file_name(&old), folders::file_name(book));
        if copy_files(&from, &part, (&was, &is)).is_err() {
            let _ = fs::remove_dir_all(&part);
            return;
        }
        if replaced && fs::remove_dir_all(&new).is_err() {
            return;
        }
        if fs::rename(&part, &new).is_err() {
            return;
        }
        // A marker that cannot be written only keeps the old copy for good
        if let Some(stamp) = stamp(&from) {
            let note = format!("{stamp}\n{book}");
            let _ = safe::write(&from.join(MOVED_NOTE), note.as_bytes(), Existing::Replace);
        }
        self.remember(&md5, book);
        self.follow_history(&old, book);
    }

    /// A book in place of one that was moved away, and not that one, starts
    /// afresh: what was kept under the name went where that book went.
    fn drop_left_behind(&self, book: &str) {
        let Some(store) = &self.store else { return };
        let folder = sdr(store, book);
        let Some(went) = left_behind(&folder) else {
            return;
        };
        let file = folder.join(folders::file_name(book));
        let kept = safe::read(&file, lua::MAX_BYTES)
            .ok()
            .flatten()
            .and_then(|bytes| lua::parse(&bytes))
            .and_then(|t| t.str("partial_md5_checksum").map(|md5| md5.into_owned()));
        let other = kept
            .zip(folders::partial_md5(Path::new(book)).ok())
            .is_some_and(|(kept, now)| kept != now);
        if other && sdr(store, &went).is_dir() && fs::remove_dir_all(&folder).is_ok() {
            plain_copy::remove(store, book);
            let data = store.parent().unwrap_or(store);
            let mut list = history(data);
            list.retain(|entry| entry.0 != book);
            let _ = write_history(store, list);
        }
    }

    /// The new name is as recently read as the old one
    fn follow_history(&self, old: &str, new: &str) {
        let Some(store) = &self.store else { return };
        let mut list = history(store.parent().unwrap_or(store));
        let Some(time) = list.iter().find(|e| e.0 == old).map(|e| e.1) else {
            return;
        };
        list.push((new.to_owned(), time));
        // Without it only the order of the library is off
        let _ = write_history(store, latest_first(list));
    }

    /// Notes where the book with this fingerprint is
    pub(crate) fn remember(&self, md5: &str, book: &str) {
        let Some(pointer) = self.store.as_deref().and_then(|s| pointer(s, md5)) else {
            return;
        };
        let Some(text) = pointer_text(book) else {
            return;
        };
        let same = safe::read(&pointer, MOST_NOTE_BYTES)
            .is_ok_and(|b| b.as_deref() == Some(text.as_bytes()));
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
    listed(&data.join(STORE).join(HISTORY))
}

/// Finished books that have been read on since: they are under way again for
/// Kashkol's library, and stay marked finished.
pub fn read_again(data: &Path) -> Vec<String> {
    let list = listed(&data.join(STORE).join(READ_AGAIN));
    list.into_iter().map(|entry| entry.0).collect()
}

/// Puts `book` into [`read_again`], or takes it out.
pub fn set_read_again(data: &Path, book: &str, again: bool) -> crate::Result<()> {
    let book = canonical(book).into_owned();
    let store = data.join(STORE);
    let mut list = listed(&store.join(READ_AGAIN));
    let was = list.len();
    list.retain(|entry| entry.0 != book);
    if again {
        list.insert(0, (book, 0));
    } else if list.len() == was {
        return Ok(());
    }
    write_list(&store, READ_AGAIN, list)
}

fn listed(file: &Path) -> Vec<(String, i64)> {
    let table = safe::read(file, lua::MAX_BYTES)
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

/// The names of the collections `book` is in, as they were taken over from
/// KOReader. Kashkol only shows them.
pub fn collections(data: &Path, book: &str) -> Vec<String> {
    let book = canonical(book);
    let file = data.join(STORE).join(COLLECTIONS);
    let table = safe::read(&file, lua::MAX_BYTES)
        .ok()
        .flatten()
        .and_then(|bytes| lua::parse(&bytes));
    let holds = |books: &Table| {
        books.list().any(|entry| {
            let Value::Table(entry) = entry else {
                return false;
            };
            entry.str("file").is_some_and(|f| canonical(&f) == book)
        })
    };
    table
        .iter()
        .flat_map(|t| &t.0)
        .filter_map(|(name, books)| match (name, books) {
            (Key::String(name), Value::Table(books)) if holds(books) => {
                // KOReader's own name for its first one.
                Some(match name.as_slice() {
                    b"favorites" => "Favorites".to_owned(),
                    name => String::from_utf8_lossy(name).into_owned(),
                })
            }
            _ => None,
        })
        .collect()
}

/// One entry for each book, with its newest time
pub(crate) fn latest_first(mut list: Vec<(String, i64)>) -> Vec<(String, i64)> {
    list.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    let mut seen = HashSet::new();
    list.retain(|entry| seen.insert(entry.0.clone()));
    list
}

/// Puts `book` first in the history
pub fn note_read(data: &Path, book: &str, now: i64) -> crate::Result<()> {
    let book = canonical(book).into_owned();
    if let Ok(md5) = folders::partial_md5(Path::new(&book)) {
        RecordFolders::own(data).remember(&md5, &book);
    }
    let mut list = history(data);
    list.retain(|entry| entry.0 != book);
    // A clock set back, as after an empty battery, must not put the book
    // behind the others.
    let now = list.first().map_or(now, |last| now.max(last.1 + 1));
    list.insert(0, (book, now));
    write_history(&data.join(STORE), list)
}

fn write_history(store: &Path, list: Vec<(String, i64)>) -> crate::Result<()> {
    write_list(store, HISTORY, list)
}

fn write_list(store: &Path, name: &str, mut list: Vec<(String, i64)>) -> crate::Result<()> {
    list.truncate(MAX_HISTORY);
    let file = store.join(name);
    crate::error::IoContext::context(fs::create_dir_all(store), "create", store)?;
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
