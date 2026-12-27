//! The last searches, each list in a small file of Kashkol's own.

use std::fs;
use std::path::Path;

use crate::error::IoContext;
use crate::safe::{self, Existing};

/// How many are kept.
const KEPT: usize = 3;
/// The longest a search is kept at, in characters.
const LONGEST: usize = 100;
/// A file larger than this was not written here.
const MAX_BYTES: usize = 4096;

/// Which search: each has its own list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Searches {
    Library,
    /// One list for all books.
    Books,
}

impl Searches {
    fn file(self) -> &'static str {
        match self {
            Searches::Library => "library-searches",
            Searches::Books => "book-searches",
        }
    }
}

/// The newest first; none if the file is missing or damaged.
pub fn searches(data: &Path, of: Searches) -> Vec<String> {
    let read = safe::read(&data.join(of.file()), MAX_BYTES).ok().flatten();
    let text = read.and_then(|bytes| String::from_utf8(bytes).ok());
    text.iter()
        .flat_map(|text| text.lines())
        .filter_map(tidy)
        .take(KEPT)
        .collect()
}

fn tidy(search: &str) -> Option<String> {
    let cut: String = search.trim().chars().take(LONGEST).collect();
    let cut = cut.trim_end();
    (!cut.is_empty() && !cut.chars().any(char::is_control)).then(|| cut.to_owned())
}

/// Puts `search` first; the same words in other capitals are not kept twice.
pub fn keep_search(data: &Path, of: Searches, search: &str) -> crate::Result<()> {
    let Some(search) = tidy(search) else {
        return Ok(());
    };
    let mut list = searches(data, of);
    let folded = search.to_lowercase();
    list.retain(|one| one.to_lowercase() != folded);
    list.insert(0, search);
    list.truncate(KEPT);
    fs::create_dir_all(data).context("create", data)?;
    let text = list.join("\n");
    safe::write(&data.join(of.file()), text.as_bytes(), Existing::Replace)
}

pub fn forget_searches(data: &Path, of: Searches) -> crate::Result<()> {
    let file = data.join(of.file());
    match fs::remove_file(&file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).context("remove", &file)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_are_kept_newest_first_without_doubles() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("data");
        let (library, books) = (Searches::Library, Searches::Books);
        assert!(searches(&data, library).is_empty());
        for one in ["jane", "  নদী  ", "", "   ", "Austen", "JANE"] {
            keep_search(&data, library, one).unwrap();
        }
        assert_eq!(searches(&data, library), ["JANE", "Austen", "নদী"]);
        keep_search(&data, library, "دریا").unwrap();
        assert_eq!(searches(&data, library), ["دریا", "JANE", "Austen"]);
        // The other list is apart.
        assert!(searches(&data, books).is_empty());
        keep_search(&data, books, &"অ".repeat(150)).unwrap();
        assert_eq!(searches(&data, books)[0].chars().count(), 100);

        forget_searches(&data, library).unwrap();
        forget_searches(&data, library).unwrap();
        assert!(searches(&data, library).is_empty());
        assert_eq!(searches(&data, books).len(), 1);

        fs::write(data.join("book-searches"), [0xff, 0xfe, 0]).unwrap();
        assert!(searches(&data, books).is_empty());
        fs::write(data.join("book-searches"), "a".repeat(5000)).unwrap();
        assert!(searches(&data, books).is_empty());
        keep_search(&data, books, "ball").unwrap();
        assert_eq!(searches(&data, books), ["ball"]);
    }
}
