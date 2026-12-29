mod import;
mod read;
mod snapshot;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportOptions {
    #[serde(rename = "include_originals")]
    pub calibre_backup_formats: bool,
    pub include_deleted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportPhase {
    ReadingDatabase,
    CopyingBooks,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportProgress {
    pub phase: ImportPhase,
    pub done: u32,
    pub total: u32,
    pub title: String,
}

pub type ImportProgressFn = Box<dyn FnMut(ImportProgress) -> bool + Send>;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImportReport {
    pub books_found: u32,
    pub books_imported: u32,
    pub books_already_imported: u32,
    pub books_matched: u32,
    pub files_copied: u32,
    pub covers_copied: u32,
    pub custom_columns: u32,
    pub skipped: Vec<SkippedItem>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedItem {
    pub calibre_id: i64,
    pub title: String,
    pub format: Option<String>,
    pub kind: SkipKind,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipKind {
    OriginalFormat,
    UnsupportedFormat,
    FileMissing,
    Duplicate,
    DeletedInKashkol,
    NoFiles,
    Failed,
    Cover,
    CustomColumn,
}
