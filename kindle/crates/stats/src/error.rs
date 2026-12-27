use std::fmt;

#[derive(Debug)]
pub enum Error {
    /// From SQLite: a lock or journal the file system refuses, a damaged file.
    Database(rusqlite::Error),
    /// Its schema is of a version this program does not write.
    ReadOnly,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(f, "statistics database: {error}"),
            Self::ReadOnly => f.write_str("statistics database: of another version"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::ReadOnly => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}
