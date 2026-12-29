//! The names in Kashkol's store, its own copy of KOReader's data, which the
//! Kindle writes and the Mac reads. The records in it have KOReader's names,
//! [`crate::record`].

pub use crate::plain_names::FOLDER as PLAIN_NAMES;
pub use crate::record::BY_PATH as RECORDS;

/// The store's folder in Kashkol's data folder
pub const STORE: &str = "store";
/// The store from where the Kindle's disk begins
pub const STORE_ON_DISK: &str = "kashkol/data/store";
/// The store while it is taken over from KOReader, beside [`STORE`]
pub const STORE_BEING_IMPORTED: &str = "store.new";
/// Where a store that was in the way of a new one is kept
pub const STORE_ASIDE: &str = "store.aside";

/// The file that says the store was taken over whole
pub const IMPORTED_MARK: &str = "done";
/// What it holds. A store marked otherwise is of a version this does not know.
pub const IMPORTED_VERSION: &str = "version 1\n";

/// The books last read, as KOReader's file of that name
pub const HISTORY: &str = "history.lua";
/// KOReader's collections
pub const COLLECTIONS: &str = "collection.lua";
/// KOReader's statistics database
pub const STATISTICS: &str = "statistics.sqlite3";
/// Finished books that are being read again
pub const READ_AGAIN: &str = "again.lua";
/// The folder of the notes of where each book is, by its checksum
pub const FINGERPRINTS: &str = "fingerprints";
/// In the record folder of a book that was moved away
pub const MOVED_NOTE: &str = "moved";

#[cfg(test)]
mod tests {
    use super::*;

    /// Both apps find what is already on a Kindle by these.
    #[test]
    fn the_names_on_disk_stay() {
        assert!(STORE_ON_DISK.ends_with(&format!("/{STORE}")));
        assert_eq!(STORE_ON_DISK, "kashkol/data/store");
        assert_eq!(
            [STORE_BEING_IMPORTED, STORE_ASIDE],
            ["store.new", "store.aside"]
        );
        assert_eq!([IMPORTED_MARK, IMPORTED_VERSION], ["done", "version 1\n"]);
        assert_eq!([RECORDS, PLAIN_NAMES], ["docsettings", "plain-names"]);
        assert_eq!(
            [HISTORY, COLLECTIONS, STATISTICS, READ_AGAIN],
            [
                "history.lua",
                "collection.lua",
                "statistics.sqlite3",
                "again.lua"
            ]
        );
        assert_eq!([FINGERPRINTS, MOVED_NOTE], ["fingerprints", "moved"]);
    }
}
