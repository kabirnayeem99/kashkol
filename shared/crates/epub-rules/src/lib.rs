//! The rules about what an EPUB says of itself. Nothing here opens a book or
//! parses XML: each app reads with its own parser and asks these.

pub mod cover;
pub mod cover_page;
pub mod creators;
