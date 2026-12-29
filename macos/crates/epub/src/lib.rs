mod archive;
mod book;
mod clean_up;
mod contents;
mod cover;
mod css;
mod date;
mod decode;
mod details;
mod details_cover;
mod drm;
mod error;
mod href;
mod markup;
mod opf;
mod quality;
mod report;
mod script;
mod sections;
mod stats;
mod text;
mod toc;
mod tree;
mod view;

pub use clean_up::{clean_up_book, CleanUpOptions};
pub use contents::ContentsEntry;
pub use cover::{cover_name, CoverSources};
pub use date::date_prefix;
pub use details::{write_details, DetailsReport, EpubDetails, NewCover};
pub use epub_rules::cover::ManifestItem;
pub use epub_rules::cover_page::MAX_COVER_PAGE_BYTES;
pub use error::EpubError;
pub use quality::{check_details, check_epub, DetailsCheck, Finding, FindingKind, Severity};
pub use report::{Action, ActionReport, Change, CleanUpReport, Warning};
pub use sections::{book_sections, Section};
pub use stats::{count_pages_and_words, PageAndWordCount};
pub use view::{safe_html, Resource, SectionFile, WebBook};

/// A piece of HTML text with its entities, such as `&amp;`, written out
pub fn decode_html(text: &str) -> String {
    markup::decode_entities(text).into_owned()
}

pub fn copy_protection(path: &std::path::Path) -> Option<String> {
    match book::EpubPackage::open(path) {
        Err(EpubError::DrmProtected { scheme }) => Some(scheme),
        _ => None,
    }
}
