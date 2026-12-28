use std::fmt;

#[derive(Debug)]
pub enum Error {
    /// From SQLite: a lock or journal the file system refuses, a damaged file.
    Database(rusqlite::Error),
    /// Its schema is of a version this program does not write.
    ReadOnly,
    /// The copy to be kept could not be written.
    File(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(f, "statistics database: {error}"),
            Self::ReadOnly => f.write_str("statistics database: of another version"),
            Self::File(error) => write!(f, "statistics copy: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::ReadOnly => None,
            Self::File(error) => Some(error),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::File(error)
    }
}
