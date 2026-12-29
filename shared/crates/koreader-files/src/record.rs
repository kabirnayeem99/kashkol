//! The names of a book's reading record and the order in which its copies
//! count, after `docsettings.lua`. Paths are text, as the Mac also names files
//! on the e-reader.

use std::cmp::Reverse;
use std::time::SystemTime;

/// KOReader's folder for records kept apart from the books, by their paths
pub const BY_PATH: &str = "docsettings";
/// And its folder for those kept by the books' checksum
pub const BY_HASH: &str = "hashdocsettings";
/// What KOReader adds to the name of the copy from before
pub const BACKUP_SUFFIX: &str = ".old";

/// The path without its last suffix, anywhere in it as Lua's `(.*)%.`
pub fn stem(book: &str) -> &str {
    book.rfind('.').map_or(book, |dot| &book[..dot])
}

/// The name of the record file, `metadata.epub.lua`
pub fn file_name(book: &str) -> String {
    let suffix = book
        .rfind('.')
        .map(|dot| &book[dot + 1..])
        .filter(|s| !s.is_empty())
        .unwrap_or("_");
    format!("metadata.{suffix}.lua")
}

/// The name KOReader gave the record before that, only ever beside the book
pub fn earlier_name(book: &str) -> String {
    let base = book.rsplit('/').next().unwrap_or(book);
    format!("{base}.lua")
}

/// The record folder of a book: beside it, or under [`BY_PATH`]
pub fn folder(book: &str) -> String {
    format!("{}.sdr", stem(book))
}

/// The record folder under [`BY_HASH`], `ab/abcd….sdr`. `None` if `md5` is not
/// a checksum
pub fn hash_folder(md5: &str) -> Option<String> {
    Some(format!("{}/{md5}.sdr", md5.get(..2)?))
}

/// One copy of a record that is there
#[derive(Debug)]
pub struct Copy<T> {
    pub item: T,
    pub modified: SystemTime,
    /// The copy from before, [`BACKUP_SUFFIX`]
    pub backup: bool,
}

/// The copies in the order KOReader tries them. `places` are all the places a
/// copy can be, the most preferred first and each backup right after its file,
/// with `None` where there is none. The newest comes first, the more preferred
/// of two changed at once; a backup never comes before its file, whatever the
/// times say.
pub fn newest_first<T>(places: impl IntoIterator<Item = Option<Copy<T>>>) -> Vec<(T, SystemTime)> {
    let mut found: Vec<(T, SystemTime)> = Vec::new();
    let mut previous = false;
    for place in places {
        let there = place.is_some();
        if let Some(copy) = place {
            if previous
                && copy.backup
                && let Some(primary) = found.last_mut()
            {
                primary.1 = primary.1.max(copy.modified);
            }
            found.push((copy.item, copy.modified));
        }
        previous = there;
    }
    // Stable, so ties stay in the order of the places
    found.sort_by_key(|found| Reverse(found.1));
    found
}
