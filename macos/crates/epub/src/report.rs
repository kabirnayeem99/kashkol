use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    RemoveMissingFiles,
    AddUnmanifestedFiles,
    RemoveUnmanifestedFiles,
    RemoveBrokenNcxLinks,
    ZeroXpgtMargins,
    RemoveXpgtFiles,
    RemovePageMap,
    RemoveGpPageMap,
    RemoveDrmMetaTags,
    RemoveLegacyJackets,
    RemoveBrokenCovers,
    RemoveNonDcElements,
    EncodeHtmlUtf8,
    RemoveEmbeddedFonts,
    RemoveJavascript,
    SmartenPunctuation,
    StripKobo,
    RemoveItunesFiles,
    RemoveCalibreBookmarks,
    RemoveOsArtifacts,
    RemoveUnusedImages,
    StripSpans,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub file: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionReport {
    pub action: Action,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub file: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanUpReport {
    pub changed: bool,
    pub mimetype_repaired: bool,
    pub actions: Vec<ActionReport>,
    pub warnings: Vec<Warning>,
}
