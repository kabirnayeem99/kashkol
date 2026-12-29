//! What the file of a book that is in no library tells of it

use crate::library::file_name;
use crate::model::BookDetails;
use crate::{epub, names, Result};
use std::path::Path;

/// Title and authors of a file that is in no library, as adding it would find
/// them. The file is only read.
pub fn title_and_authors(path: &Path) -> Result<(String, Vec<String>)> {
    let name = file_name(path)?;
    let (stem, format) = names::split_ext(&name);
    let mut details = if holds_details(&format) {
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

pub(crate) fn holds_details(format: &str) -> bool {
    matches!(format, "epub" | "kepub")
}
