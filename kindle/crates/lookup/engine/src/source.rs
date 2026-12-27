//! Positioned reads from dictionary files, which are never loaded whole. Every
//! length comes from an untrusted file, so ranges are checked before anything
//! is allocated.

use std::fmt;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

/// Why a dictionary cannot be used (any further).
#[derive(Debug)]
pub struct Damage(pub String);

impl fmt::Display for Damage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<io::Error> for Damage {
    fn from(error: io::Error) -> Self {
        Self(error.to_string())
    }
}

pub fn damage<T>(what: impl Into<String>) -> Result<T, Damage> {
    Err(Damage(what.into()))
}

/// Opens a regular file; anything else (a FIFO would block) is refused.
pub fn open_file(path: &Path) -> Result<(File, u64), Damage> {
    let at = |error: io::Error| Damage(format!("{}: {error}", path.display()));
    if !std::fs::metadata(path).map_err(at)?.is_file() {
        return damage(format!("{}: not a regular file", path.display()));
    }
    let file = File::open(path).map_err(at)?;
    let length = file.metadata().map_err(at)?.len();
    Ok((file, length))
}

/// A file, or the unpacked contents of a small compressed one.
pub enum Source {
    File { file: File, length: u64 },
    Memory(Vec<u8>),
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, Damage> {
        let (file, length) = open_file(path)?;
        Ok(Self::File { file, length })
    }

    pub fn length(&self) -> u64 {
        match self {
            Self::File { length, .. } => *length,
            Self::Memory(bytes) => bytes.len() as u64,
        }
    }

    /// Fills `buffer` from `offset`; a file that shrank meanwhile is an error.
    pub fn read_at(&self, buffer: &mut [u8], offset: u64) -> Result<(), Damage> {
        match self {
            Self::File { file, .. } => Ok(file.read_exact_at(buffer, offset)?),
            Self::Memory(bytes) => {
                let found = usize::try_from(offset)
                    .ok()
                    .and_then(|start| bytes.get(start..start.checked_add(buffer.len())?));
                match found {
                    Some(found) => buffer.copy_from_slice(found),
                    None => return damage("read past the end"),
                }
                Ok(())
            }
        }
    }
}
