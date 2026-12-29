//! What the Kindle app and the Mac app both need of KOReader's files. Follows
//! (translates) KOReader's `util.lua` and `docsettings.lua`, which are
//! AGPL-3.0. Nothing here writes a file.

pub mod checksum;
pub mod highlight;
pub mod plain_names;
pub mod record;
pub mod share;
pub mod store_layout;
