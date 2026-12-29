//! Which of a book's files to take

use crate::model::{Book, BookFile};
use book_files::format::{self, open_rank};

impl Book {
    /// The file to open for one who takes the `accepted` formats: the EPUB,
    /// else the KEPUB, else the first it takes. Missing files never count.
    pub fn best_file<S: AsRef<str>>(&self, accepted: &[S]) -> Option<&BookFile> {
        let present = self.files.iter().filter(|file| !file.missing);
        format::best_to_open(present, |file| (&file.format, &file.name), accepted)
    }

    /// Under which format the library keeps the places of a book that is read
    /// from a file called `name`
    pub fn format_of_copy(&self, name: &str) -> String {
        let parts = format::split(name);
        let has = |wanted: &str| self.files.iter().any(|file| file.format == wanted);
        let plain = format::last_ending(name).1;
        if !has(&parts.format) && format::is_noted_as(name, &plain) && has(&plain) {
            plain
        } else {
            parts.format
        }
    }
}

/// One file of each book, the one the reader of the app opens, else the first.
/// The files of a book are given together.
pub(crate) fn one_to_read<T>(mut files: Vec<T>, key: impl Fn(&T) -> (i64, &str)) -> Vec<T> {
    files.sort_by_key(|file| {
        let (book, format) = key(file);
        let rank = open_rank(format, "", &format::APP_READS);
        (book, rank.unwrap_or(u8::MAX))
    });
    files.dedup_by_key(|file| key(file).0);
    files
}
