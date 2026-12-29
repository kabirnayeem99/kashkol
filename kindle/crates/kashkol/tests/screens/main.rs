//! Whole screens with made-up books: golden pictures at the Paperwhite 4's size,
//! the other screen sizes, KOReader's custom details and a thousand books.
//!
//! Needs the fonts, with `MutalaNastaliq-Regular.ttf` among them:
//! `KASHKOL_FONTS`, else `kindle/fonts`. `KASHKOL_BLESS=1` rewrites the goldens.

mod books;
#[path = "../common/mod.rs"]
mod common;
mod details;
mod library;
mod loading;
mod strip;
