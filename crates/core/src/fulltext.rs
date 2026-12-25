//! Gives the text of an EPUB to the search index of the library

use crate::Result;
use kashkol_library::{Library, TextSection};
use std::path::Path;

pub fn index_epub(library: &Library, sha256: &str, path: &Path) -> Result<()> {
    // Not there just now is not the same as without text
    if !path.is_file() {
        return Ok(());
    }
    // A damaged or protected book is done with no text, so that it is not tried again
    let sections = std::panic::catch_unwind(|| kashkol_epub::book_sections(path));
    let sections = sections.ok().and_then(|s| s.ok()).unwrap_or_default();
    let sections = sections
        .into_iter()
        .map(|s| TextSection {
            chapter: s.chapter,
            page: None,
            text: s.text,
        })
        .collect();
    library.index_text(sha256, sections)?;
    Ok(())
}
