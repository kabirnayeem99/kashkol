//! Licence: AGPL-3.0-only. Follows (translates) `calibre.koplugin` of
//! KOReader, which is AGPL-3.0: `metadata.lua` and `wireless.lua`. The other
//! side of the protocol is calibre's `devices/smart_device_app/driver.py`.
//!
//! Works with calibre in two ways:
//!
//! - [`CalibreList`]: the files calibre keeps in the books folder
//! - [`connect`]: the wireless device connection, started only by the user
//!
//! All that arrives over the network is untrusted. Nothing is logged.

mod files;
mod list;
mod path;
mod proto;
mod session;

pub use list::{CalibreList, ListedBook};
pub use session::{connect, find, Cancel, Config, End, Event, MayDelete, Server, DISCOVERY_PORT};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no calibre was found on this network")]
    NotFound,
    #[error("calibre could not be reached")]
    Unreachable,
    #[error("the calibre password is not correct")]
    WrongPassword,
    #[error("calibre stopped answering")]
    Timeout,
    #[error("the connection to calibre was lost")]
    Disconnected,
    #[error("calibre sent something unexpected")]
    Protocol,
    #[error("the connection was cancelled")]
    Cancelled,
    #[error("the book list is too large to read")]
    TooLarge,
    #[error("a file could not be read or written: {0}")]
    Files(#[from] std::io::Error),
}

/// What calibre may send, as KOReader lists the formats it reads
pub const EXTENSIONS: &[&str] = &[
    "epub", "kepub", "pdf", "mobi", "azw", "azw3", "prc", "pdb", "fb2", "fb3", "fbz", "djvu",
    "cbz", "cbr", "cbt", "txt", "rtf", "doc", "docx", "html", "htm", "chm", "xps",
];
