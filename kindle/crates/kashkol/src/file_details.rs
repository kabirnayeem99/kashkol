//! What tells of a book: its own file, the file's name and what the user
//! changed about it. All of it is only read.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use book_files::format;
use book_files::title::title_and_authors;
use luadata::{Limits, Value};
use reading_data::record;

/// Longest title or author list kept.
pub(crate) const MAX_TEXT: usize = 600;
/// `O_NOATIME` on ARM, so that reading a book does not change KOReader's "last read" order.
#[cfg(target_os = "linux")]
const O_NOATIME: i32 = 0o1000000;

pub fn open_quietly(path: &Path) -> io::Result<File> {
    // Opening a pipe would block, so look first.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    options.custom_flags(O_NOATIME);
    #[cfg(not(target_os = "linux"))]
    options.custom_flags(0);
    // Refused unless the caller owns the file.
    options.open(path).or_else(|_| File::open(path))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TitleAndAuthors {
    pub title: String,
    pub authors: String,
}

/// What the user keeps for a book that replaces the book's own details.
#[derive(Default)]
pub(crate) struct Custom {
    pub(crate) cover: Option<PathBuf>,
    pub(crate) metadata: Option<PathBuf>,
}

/// In the book's `folder` of Kashkol's store.
pub(crate) fn custom(folder: Option<PathBuf>) -> Custom {
    let mut custom = Custom::default();
    let Some(Ok(entries)) = folder.map(fs::read_dir) else {
        return custom;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name == record::CUSTOM_DETAILS {
            custom.metadata = Some(entry.path());
        } else if name.as_bytes().starts_with(record::COVER_PREFIX.as_bytes()) {
            custom.cover = Some(entry.path());
        }
    }
    custom
}

/// What was set by hand in KOReader's or Kashkol's book information.
#[derive(Default)]
pub(crate) struct OwnDetails {
    pub(crate) title: Option<String>,
    /// One a line
    pub(crate) authors: Option<String>,
    pub(crate) series: Option<String>,
    pub(crate) series_index: Option<f64>,
    /// One a line
    pub(crate) keywords: Option<String>,
    pub(crate) description: Option<String>,
}

pub(crate) fn custom_props(path: &Path) -> OwnDetails {
    let limits = Limits::default();
    let mut data = Vec::new();
    let read = open_quietly(path)
        .and_then(|file| file.take(limits.max_bytes as u64).read_to_end(&mut data));
    let parsed = read
        .ok()
        .and_then(|_| luadata::parse_selected(&data, limits, |k| k == b"custom_props").ok());
    let props = parsed
        .as_ref()
        .and_then(|d| d.table.get("custom_props"))
        .and_then(Value::as_table);
    let text = |key: &str| {
        let value = String::from_utf8_lossy(props?.get(key)?.as_bytes()?).into_owned();
        Some(value).filter(|v| !v.trim().is_empty())
    };
    OwnDetails {
        title: text("title"),
        authors: text("authors"),
        series: text("series"),
        series_index: props
            .and_then(|p| p.get("series_index"))
            .and_then(Value::as_number)
            .or_else(|| text("series_index")?.trim().parse().ok()),
        keywords: text("keywords"),
        description: text("description"),
    }
}

/// Whether the file is an EPUB by its name, or a KEPUB, which is one inside.
pub(crate) fn is_epub(book: &Path) -> bool {
    let name = book.file_name().unwrap_or_default().to_string_lossy();
    format::holds_epub(&format::format_of(&name))
}

/// `Title - Author.epub`, as downloaded books are often named.
pub(crate) fn from_file_name(book: &Path) -> TitleAndAuthors {
    let name = book.file_name().unwrap_or_default().to_string_lossy();
    let (title, authors) = title_and_authors(format::split(&name).stem);
    TitleAndAuthors {
        title: title.to_owned(),
        authors: authors.join("\n"),
    }
}

pub(crate) fn clip(mut text: String, limit: usize) -> String {
    let mut end = limit.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

/// What an EPUB says of itself. True marks a failure that may not happen again.
pub(crate) fn read_meta(book: &Path) -> Result<book_meta::Book, bool> {
    if !is_epub(book) {
        return Err(false);
    }
    let file = open_quietly(book).map_err(|_| true)?;
    let name = book.file_name().unwrap_or_default().to_string_lossy();
    book_meta::read(file, &name).map_err(|e| matches!(e, book_meta::NotSure::Io(_)))
}

/// The language a book says it is in, or nothing.
pub fn language(book: &Path) -> String {
    read_meta(book)
        .ok()
        .and_then(|m| m.language)
        .unwrap_or_default()
}

/// The title a book gives itself, else the one in its file name.
pub fn title(book: &Path) -> String {
    read_meta(book)
        .ok()
        .and_then(|m| m.title)
        .filter(|t| !t.trim().is_empty())
        .map_or_else(|| from_file_name(book).title, |t| clip(t, MAX_TEXT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_files() {
        let info = from_file_name(Path::new("/b/The End - A. Writer.epub"));
        assert_eq!((&*info.title, &*info.authors), ("The End", "A. Writer"));
        let copy = from_file_name(Path::new("/b/Sapiens - Harari & Another (2).kepub.epub"));
        assert_eq!(
            (&*copy.title, &*copy.authors),
            ("Sapiens", "Harari\nAnother")
        );
    }
}
