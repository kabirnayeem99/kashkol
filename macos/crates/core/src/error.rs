use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Library(#[from] kashkol_library::Error),
    #[error(transparent)]
    Hardcover(#[from] kashkol_hardcover::Error),
    #[error(transparent)]
    EReader(#[from] kashkol_koreader::Error),
    #[error(transparent)]
    Epub(#[from] kashkol_epub::EpubError),
    #[error(transparent)]
    Tool(#[from] kashkol_tools::Error),
    #[error("could not use {}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{} is read-only", .0.display())]
    ReadOnly(PathBuf),
    #[error("no e-reader is connected")]
    NotConnected,
    #[error("“{title}” has no {what}")]
    Missing { title: String, what: String },
    #[error("this suggestion no longer exists")]
    SuggestionNotFound,
    #[error("the suggestion in {} is damaged: {reason}", path.display())]
    DamagedSuggestion { path: PathBuf, reason: String },
    #[error("a suggestion has to change something")]
    EmptySuggestion,
}
