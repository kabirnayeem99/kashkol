//! Licence: AGPL-3.0-or-later. Parts follow (translate) KOReader's code, which
//! is AGPL-3.0: `frontend/docsettings.lua`, `luasettings.lua`, `dump.lua`,
//! `util.lua` (partialMD5, file names) and `readerannotation.lua`. The table
//! parser follows the `luadata` crate of the KOReader fork.
//!
//! The data of the Kashkol e-reader app, kept so that KOReader, installed
//! beside it, reads and writes the same files:
//!
//! - [`Locations`] and [`Book`]: position, highlights, notes, bookmarks and
//!   look of one book, in KOReader's `.sdr` metadata
//! - [`AppSettings`]: the app's own settings
//! - [`export`]: highlights as text or Markdown
//!
//! Every file is written to a temporary file, synced and renamed, and a file
//! changed by KOReader in the meantime is merged, not overwritten.

mod annotation;
mod book;
mod error;
pub mod export;
mod highlight;
mod location;
mod look;
pub mod lua;
mod merge;
mod safe;
mod settings;
mod time;

pub use annotation::{Annotation, AnnotationId, NewHighlight};
pub use book::{Book, Place, Position, Saved};
pub use error::{Error, Result};
pub use highlight::{Highlight, PageBox, ReadingStatus};
pub use location::{Locations, MetadataFolder};
pub use look::{Alignment, Look};
pub use settings::*;
pub use time::format_datetime;
