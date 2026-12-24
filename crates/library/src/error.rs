use std::io;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not {action} {}: {source}", path.display())]
    Io {
        action: String,
        path: PathBuf,
        source: io::Error,
    },
    #[error("library database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("damaged data in the library database: {0}")]
    DamagedData(String),
    #[error("{} is not a Kashkol library", .0.display())]
    NotALibrary(PathBuf),
    #[error("{} is already a Kashkol library", .0.display())]
    AlreadyALibrary(PathBuf),
    #[error("{} belongs to a calibre library, which Kashkol never writes to", .0.display())]
    InsideCalibreLibrary(PathBuf),
    #[error("{} is not a calibre library (it has no metadata.db)", .0.display())]
    NotACalibreLibrary(PathBuf),
    #[error("could not read calibre's database: {0}")]
    Calibre(String),
    #[error("this library was made by a newer Kashkol (database version {found}, this one knows {supported})")]
    NewerLibrary { found: i64, supported: i64 },
    #[error("another Kashkol process is busy with this library")]
    Busy,
    #[error("there is no book with id {0}")]
    BookNotFound(i64),
    #[error("there is no book file with id {0}")]
    FileNotFound(i64),
    #[error("there is no highlight with id {0}")]
    HighlightNotFound(i64),
    #[error("book {book_id} already has a file of the format {format}")]
    FormatExists { book_id: i64, format: String },
    #[error("expected a file of the format {expected}, got {found:?}")]
    WrongFormat { expected: String, found: String },
    #[error("book file {0} was never replaced, there is no original to put back")]
    NoOriginal(i64),
    #[error("there is no custom column named {0}")]
    ColumnNotFound(String),
    #[error("{} is not a book file Kashkol knows", .0.display())]
    UnsupportedFormat(PathBuf),
    #[error("{} is still being written to", .0.display())]
    FileChanging(PathBuf),
    #[error("invalid {field}: {reason}")]
    InvalidValue { field: String, reason: String },
}

impl Error {
    pub(crate) fn invalid(field: &str, reason: impl Into<String>) -> Self {
        Error::InvalidValue {
            field: field.to_owned(),
            reason: reason.into(),
        }
    }
}

pub(crate) trait IoContext<T> {
    fn context(self, action: &str, path: &Path) -> Result<T>;
}

impl<T> IoContext<T> for io::Result<T> {
    fn context(self, action: &str, path: &Path) -> Result<T> {
        self.map_err(|source| Error::Io {
            action: action.to_owned(),
            path: path.to_owned(),
            source,
        })
    }
}
