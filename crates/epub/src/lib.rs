mod archive;
mod book;
mod css;
mod decode;
mod drm;
mod error;
mod href;
mod markup;
mod modify;
mod opf;
mod quality;
mod report;
mod script;
mod stats;
mod text;
mod toc;
mod tree;

pub use error::EpubError;
pub use modify::{modify_epub, ModifyOptions};
pub use quality::{check_epub, check_metadata, BookMetadata, Finding, FindingKind, Severity};
pub use report::{Action, ActionReport, Change, ModifyReport, Warning};
pub use stats::{count_pages_and_words, BookStatistics};

pub fn protection(path: &std::path::Path) -> Option<String> {
    match book::Book::open(path) {
        Err(EpubError::DrmProtected { scheme }) => Some(scheme),
        _ => None,
    }
}
