//! Finding problems without changing anything. The checks follow calibre's "Quality
//! Check" plugin by Grant Drake (GPL v3).

mod epub;
mod metadata;

use serde::{Deserialize, Serialize};

pub use epub::check_epub;
pub use metadata::{check_metadata, BookMetadata};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    MissingTitle,
    SuspiciousTitle,
    MissingAuthor,
    SuspiciousAuthor,
    MissingTags,
    SuspiciousTags,
    SuspiciousSeries,
    MissingLanguage,
    SuspiciousLanguage,
    InvalidZip,
    UnsafeContent,
    DamagedFile,
    InvalidMimetype,
    InvalidContainer,
    DrmProtected,
    MissingManifestFile,
    UnmanifestedFile,
    MissingToc,
    BrokenTocLink,
    MissingCover,
    BrokenCover,
    ItunesFile,
    CalibreBookmarks,
    OsArtifact,
    EmbeddedFont,
    Javascript,
    NonUtf8Html,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub kind: FindingKind,
    pub severity: Severity,
    pub message: String,
    pub file: Option<String>,
}

impl Finding {
    fn new(kind: FindingKind, severity: Severity, message: impl Into<String>) -> Self {
        Self {
            kind,
            severity,
            message: message.into(),
            file: None,
        }
    }

    fn about(
        kind: FindingKind,
        severity: Severity,
        file: &str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            file: Some(file.to_owned()),
            ..Self::new(kind, severity, message)
        }
    }
}
