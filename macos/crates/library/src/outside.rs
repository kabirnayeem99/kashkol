//! What the file of a book that is in no library tells of it

use crate::library::file_name;
use crate::model::BookDetails;
use crate::{epub, names, Result};
use book_files::format;
use std::path::Path;

/// Title and authors of a file that is in no library, as adding it would find
/// them. The file is only read.
pub fn title_and_authors(path: &Path) -> Result<(String, Vec<String>)> {
    let name = file_name(path)?;
    let format::FileName { stem, format, .. } = format::split(&name);
    let mut details = if format::holds_epub(&format) {
        epub::read_details(path).unwrap_or_default()
    } else {
        BookDetails::default()
    };
    details.fill_from(details_from_name(stem));
    Ok((details.title, details.authors))
}

/// The cover inside a file that is in no library
pub fn cover_in_file(path: &Path) -> Option<Vec<u8>> {
    epub::read(path).ok()?.cover
}

pub(crate) fn details_from_name(stem: &str) -> BookDetails {
    let (title, authors) = names::parse_stem(stem);
    let mut from_name = BookDetails {
        title,
        authors,
        ..BookDetails::default()
    };
    from_name.tidy();
    if from_name.title.is_empty() {
        from_name.title = "Untitled".to_owned();
    }
    from_name
}

pub(crate) struct FileContents {
    pub(crate) details: BookDetails,
    pub(crate) cover: Option<Vec<u8>>,
    pub(crate) warning: Option<String>,
}

pub(crate) fn describe(path: &Path, stem: &str, format: &str) -> FileContents {
    let from_name = details_from_name(stem);
    if !format::holds_epub(format) {
        return FileContents {
            details: from_name,
            cover: None,
            warning: None,
        };
    }
    match epub::read(path) {
        Ok(info) => {
            let mut details = info.details;
            details.fill_from(from_name);
            FileContents {
                details,
                cover: info.cover,
                warning: info.cover_problem.map(|e| format!("no cover: {e}")),
            }
        }
        Err(e) => FileContents {
            details: from_name,
            cover: None,
            warning: Some(format!("book details taken from the file name: {e}")),
        },
    }
}
