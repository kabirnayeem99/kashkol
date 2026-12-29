//! Keeps the second copies of [`plain_names`] beside Kashkol's records. Kashkol
//! itself never reads them.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use reading_records::plain_names;

use crate::error::Result;
use crate::folders::{self, Folders, RecordFolders};
use crate::safe::{self, Existing};
use crate::spelling::canonical;

fn file(store: &Path, book: &str) -> PathBuf {
    store
        .join(plain_names::FOLDER)
        .join(plain_names::copy_name(book))
}

fn changed(file: &Path) -> Option<SystemTime> {
    fs::metadata(file).ok()?.modified().ok()
}

fn write(store: &Path, book: &str, record: &[u8]) -> Result<()> {
    let folder = store.join(plain_names::FOLDER);
    crate::error::IoContext::context(fs::create_dir_all(&folder), "create", &folder)?;
    safe::write(&file(store, book), record, Existing::Replace)
}

/// After the record of `book` was written.
pub(crate) fn keep(folders: &RecordFolders, book: &str, record: &[u8]) {
    let Some(store) = &folders.store else { return };
    if plain_names::needs_copy(book) {
        // Without it only the Mac knows less.
        let _ = write(store, book, record);
    }
}

pub(crate) fn remove(store: &Path, book: &str) {
    let _ = fs::remove_file(file(store, book));
}

impl RecordFolders {
    /// Given all the books there are, makes the copies that are missing or
    /// older than their records.
    pub fn copy_records_under_plain_names<'a>(&self, books: impl IntoIterator<Item = &'a str>) {
        let Some(store) = &self.store else { return };
        for book in books.into_iter().filter(|b| plain_names::needs_copy(b)) {
            let book = &*canonical(book);
            let found = Folders::of(self, book).candidates(book);
            let Some(&(_, modified)) = found.first() else {
                continue;
            };
            if changed(&file(store, book)).is_some_and(|at| at >= modified) {
                continue;
            }
            if let Ok(Some(record)) = folders::read_first(found) {
                keep(self, book, &record.bytes);
            }
        }
    }
}
