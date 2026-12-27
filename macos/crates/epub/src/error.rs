use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EpubError {
    #[error("cannot {operation} {path}: {message}")]
    Io {
        operation: String,
        path: String,
        message: String,
    },
    #[error("not a readable zip file: {message}")]
    NotAZip { message: String },
    #[error("not a valid EPUB: {message}")]
    InvalidEpub { message: String },
    #[error("{file} inside the book is damaged: {message}")]
    CorruptFile { file: String, message: String },
    #[error("the book contains an unsafe file path: {file}")]
    UnsafePath { file: String },
    #[error("the book is too large to unpack safely: {message}")]
    TooLarge { message: String },
    #[error("the book is DRM protected ({scheme}) and cannot be processed")]
    DrmProtected { scheme: String },
    #[error("{path} already exists; choose a new output path")]
    OutputExists { path: String },
}

pub(crate) type Result<T> = std::result::Result<T, EpubError>;

pub(crate) fn io_error(operation: &str, path: &Path, error: &std::io::Error) -> EpubError {
    EpubError::Io {
        operation: operation.to_owned(),
        path: path.display().to_string(),
        message: error.to_string(),
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> EpubError {
    EpubError::InvalidEpub {
        message: message.into(),
    }
}
