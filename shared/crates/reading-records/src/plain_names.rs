//! Second copies of Kashkol's own records, for books whose names a Mac cannot
//! open on the Kindle's disk. Some letters can be written whole or as a letter
//! and a mark; macOS lists such a name as it is written, but then looks for it
//! with the letters whole. The copies have names without such letters, and say
//! inside which book they are of (`doc_path`).

use crate::checksum::digest;

/// The folder of the copies, in Kashkol's store
pub const FOLDER: &str = "plain-names";

/// Marks that Unicode can join to the letter before them: on Latin letters, on
/// Arabic ones, and the dot of Hindi, Bengali and Punjabi.
const MARKS: [(char, char); 5] = [
    ('\u{300}', '\u{36f}'),
    ('\u{653}', '\u{655}'),
    ('\u{93c}', '\u{93c}'),
    ('\u{9bc}', '\u{9bc}'),
    ('\u{a3c}', '\u{a3c}'),
];

/// Whether a Mac may not find the file of this name.
pub fn needs_copy(book: &str) -> bool {
    let joins = |c: char| {
        MARKS
            .iter()
            .any(|&(first, last)| (first..=last).contains(&c))
    };
    book.chars().any(joins)
}

/// The name of the copy for the book at this path on the Kindle
pub fn copy_name(book: &str) -> String {
    format!("{}.lua", digest(book.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_in_two_parts_need_a_copy() {
        assert!(needs_copy("/mnt/us/books/হুমা\u{9af}\u{9bc}ূন.epub"));
        assert!(needs_copy("/mnt/us/books/Cafe\u{301}.epub"));
        for whole in ["হুমা\u{9df}ূন", "Café", "آگ کا دریا", "Dune"] {
            assert!(!needs_copy(whole), "{whole}");
        }
    }

    #[test]
    fn a_copy_has_a_name_any_disk_takes() {
        let name = copy_name("/mnt/us/books/বই.epub");
        assert!(name.is_ascii() && name.ends_with(".lua"), "{name}");
        assert_ne!(name, copy_name("/mnt/us/books/বই ২.epub"));
    }
}
