mod archive;
mod book;
mod clean_up;
mod css;
mod decode;
mod details;
mod details_cover;
mod drm;
mod error;
mod href;
mod language;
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
pub use details::{write_details, DetailsReport, EpubDetails, NewCover};
pub use error::EpubError;
pub use language::three_letter_code;
pub use quality::{check_details, check_epub, DetailsCheck, Finding, FindingKind, Severity};
pub use report::{Action, ActionReport, Change, CleanUpReport, Warning};
pub use sections::{book_sections, Section};
pub use stats::{count_pages_and_words, PageAndWordCount};
pub use view::{safe_html, ContentsEntry, Resource, SectionFile, WebBook};

pub fn copy_protection(path: &std::path::Path) -> Option<String> {
    match book::EpubPackage::open(path) {
        Err(EpubError::DrmProtected { scheme }) => Some(scheme),
        _ => None,
    }
}
