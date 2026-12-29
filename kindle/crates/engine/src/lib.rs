//! Reads EPUB books with CREngine, the engine of KOReader, so that places in a book mean the same
//! on both. Pages are grey pictures, one byte for each pixel. Books are only read, never changed.

mod args;
mod contents;
mod document;
mod engine;
mod error;
mod layout;
mod limits;
mod link;
mod one_section;
mod opening;
mod page;
mod page_style;
mod relayout;
mod search;
mod section;
mod selection;
mod setup;

pub use contents::Chapter;
pub use document::Document;
pub use error::{Error, Result};
pub use kashkol_mupdf::{cover_grey, grey_alpha, pdf_page_grey};
pub use layout::{adopt, has_layout, lay_out};
pub use link::{Link, Target};
pub use one_section::{section_of, OneSection, WhichSection};
pub use opening::{Opening, Stage};
pub use page::Picture;
pub use page_style::{Align, PageStyle};
pub use search::Match;
pub use selection::{Rect, Selection};
pub use setup::{
    add_font, end_process, font_names, latest_dom_version, release_caches, set_up, Setup,
};

pub const FIRST_STABLE_DOM_VERSION: u32 = 20200223;

pub const OLDEST_DOM_VERSION: u32 = 20171225;
