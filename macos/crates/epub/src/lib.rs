mod archive;
mod book;
mod css;
mod decode;
mod details;
mod drm;
mod error;
mod href;
mod markup;
mod modify;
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

pub use details::{write_details, Details, DetailsReport, NewCover};
pub use error::EpubError;
pub use modify::{modify_epub, ModifyOptions};
pub use quality::{check_epub, check_metadata, BookMetadata, Finding, FindingKind, Severity};
pub use report::{Action, ActionReport, Change, ModifyReport, Warning};
pub use sections::{book_sections, Section};
pub use stats::{count_pages_and_words, BookStatistics};
pub use view::{safe_html, EpubView, Resource, SpineDoc, TocEntry};

pub fn protection(path: &std::path::Path) -> Option<String> {
    match book::Book::open(path) {
        Err(EpubError::DrmProtected { scheme }) => Some(scheme),
        _ => None,
    }
}
