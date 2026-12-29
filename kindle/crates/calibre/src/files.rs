//! Replacing files so that power loss leaves the old or the new one.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use replace_file::{with_suffix, Leftover, Safety};

pub(crate) fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temporary = with_suffix(path, ".tmp");
    replace_file::replace(
        path,
        &temporary,
        Safety::Durable,
        Leftover::Removed,
        contents,
    )
}

/// `Ok(None)` if there is no file, an error of kind `FileTooLarge` over `max`
pub(crate) fn read(path: &Path, max: u64) -> io::Result<Option<Vec<u8>>> {
    match fs::metadata(path) {
        Ok(meta) if meta.len() > max => Err(ErrorKind::FileTooLarge.into()),
        Ok(_) => fs::read(path).map(Some),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
