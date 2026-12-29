//! Licence: AGPL-3.0-only. Parts follow (translate) KOReader's code, which
//! is AGPL-3.0: `frontend/docsettings.lua`, `luasettings.lua`, `dump.lua`,
//! `util.lua` (partialMD5, file names) and `readerannotation.lua`. The table
//! parser follows the `luadata` crate of the KOReader fork.
//!
//! The data of the Kashkol e-reader app, in KOReader's formats, in Kashkol's
//! own folder ([`RecordFolders::own`]). KOReader's data is read once, by
//! [`import`], and never written:
//!
//! - [`RecordFolders`] and [`ReadingRecord`]: place, highlights, notes, bookmarks and
//!   appearance of one book, in KOReader's `.sdr` record
//! - [`AppSettings`]: the app's own settings
//! - [`export`]: highlights as text or Markdown
//!
//! Every file is written to a temporary file, synced and renamed, and a file
//! changed by someone else in the meantime is merged, not overwritten.

mod annotation;
mod appearance;
mod book;
mod error;
pub mod export;
mod folders;
mod highlight;
pub mod import;
pub use luadata::edit as lua;
mod merge;
mod page;
mod plain_copy;
mod progress;
mod safe;
mod searches;
mod settings;
mod spelling;
mod store;
mod time;
pub mod zone;

pub use annotation::{Annotation, AnnotationId, NewHighlight};
pub use appearance::{Alignment, Appearance};
pub use book::{Place, ReadingMark, ReadingRecord, Saved, SavedPlace};
pub use error::{Error, Result};
pub use folders::{MetadataFolder, RecordFolders};
pub use highlight::{Highlight, PageBox, ReadingStatus};
pub use koreader_files::{record, store_layout};
pub use page::PageNumber;
pub use progress::Progress;
pub use searches::{forget_searches, keep_search, searches, Searches};
pub use settings::*;
pub use spelling::canonical;
pub use store::{
    book_of_fingerprint, collections, history, note_read, read_again, set_read_again,
    statistics_file,
};
pub use time::*;
