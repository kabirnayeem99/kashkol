//! Licence: AGPL-3.0-only. Parts follow (translate) KOReader's code, which
//! is AGPL-3.0: `frontend/docsettings.lua`, `luasettings.lua`, `dump.lua`,
//! `util.lua` (partialMD5, file names) and `readerannotation.lua`. The table
//! parser follows the `luadata` crate of the KOReader fork.
//!
//! The data of the Kashkol e-reader app, in KOReader's formats, in Kashkol's
//! own folder ([`Locations::own`]). KOReader's data is read once, by
//! [`import`], and never written:
//!
//! - [`Locations`] and [`Book`]: position, highlights, notes, bookmarks and
//!   look of one book, in KOReader's `.sdr` metadata
//! - [`AppSettings`]: the app's own settings
//! - [`export`]: highlights as text or Markdown
//!
//! Every file is written to a temporary file, synced and renamed, and a file
//! changed by someone else in the meantime is merged, not overwritten.

mod annotation;
mod book;
mod error;
pub mod export;
mod highlight;
pub mod import;
mod location;
mod look;
pub mod lua;
mod merge;
mod safe;
mod searches;
mod settings;
mod spelling;
mod store;
mod time;
pub mod zone;

pub use annotation::{Annotation, AnnotationId, NewHighlight};
pub use book::{Book, Place, Position, Saved};
pub use error::{Error, Result};
pub use highlight::{Highlight, PageBox, ReadingStatus};
pub use location::{Locations, MetadataFolder};
pub use look::{Alignment, Look};
pub use searches::{forget_searches, keep_search, searches, Searches};
pub use settings::*;
pub use spelling::canonical;
pub use store::{
    book_of_fingerprint, collections, history, note_read, read_again, set_read_again,
    statistics_file,
};
pub use time::format_datetime;
