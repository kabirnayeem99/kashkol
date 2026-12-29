//! Replacing a file: written under a temporary name beside it and renamed over
//! it, so that a half-written one is never read. The caller says how far it
//! must survive a power loss, [`Safety`].

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// What is synced. A sync is slow on the Kindle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Safety {
    /// Durable: the file, then after the rename its folder
    Durable,
    /// Durable file: the file is synced, the folder is not
    DurableFile,
    /// As [`Safety::DurableFile`], but only the data (`fdatasync`)
    DurableData,
    /// Cache: nothing is synced. It can be made again, or losing it matters
    /// little.
    Cache,
}

/// What becomes of the temporary file if replacing fails
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leftover {
    Removed,
    /// Left, to be written over the next time
    Left,
}

/// Why [`write_temporary`] failed
#[derive(Debug)]
pub enum Failed {
    Create(io::Error),
    /// Writing or syncing
    Write(io::Error),
}

impl From<Failed> for io::Error {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::Create(e) | Failed::Write(e) => e,
        }
    }
}

/// `path` with `suffix` after its whole name
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Replaces `path` with `bytes`, by way of `temporary`. The folder must be
/// there.
pub fn replace(
    path: &Path,
    temporary: &Path,
    safety: Safety,
    leftover: Leftover,
    bytes: &[u8],
) -> io::Result<()> {
    let written = write_temporary(temporary, safety, |file| file.write_all(bytes))
        .map_err(io::Error::from)
        .and_then(|()| fs::rename(temporary, path));
    match &written {
        Ok(()) if safety == Safety::Durable => {
            // Some filesystems cannot; the file itself is synced already
            let _ = sync_folder(path);
        }
        Err(_) if leftover == Leftover::Removed => {
            let _ = fs::remove_file(temporary);
        }
        _ => {}
    }
    written
}

/// The first half of [`replace`], for a caller with more to do before the
/// rename: `temporary` is created, filled, synced as `safety` says and closed.
pub fn write_temporary(
    temporary: &Path,
    safety: Safety,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<(), Failed> {
    let mut file = File::create(temporary).map_err(Failed::Create)?;
    fill(&mut file)
        .and_then(|()| match safety {
            Safety::Durable | Safety::DurableFile => file.sync_all(),
            Safety::DurableData => file.sync_data(),
            Safety::Cache => Ok(()),
        })
        .map_err(Failed::Write)
}

/// Syncs the folder of `path`, so that a rename in it survives a power loss
pub fn sync_folder(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(folder) => File::open(folder)?.sync_all(),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: [Safety; 4] = [
        Safety::Durable,
        Safety::DurableFile,
        Safety::DurableData,
        Safety::Cache,
    ];

    #[test]
    fn the_file_is_replaced_and_nothing_is_left_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.txt");
        let temporary = with_suffix(&path, ".tmp");
        assert_eq!(temporary, folder.path().join("a.txt.tmp"));
        for (i, safety) in EVERY.into_iter().enumerate() {
            let text = i.to_string();
            replace(
                &path,
                &temporary,
                safety,
                Leftover::Removed,
                text.as_bytes(),
            )
            .unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
            assert!(!temporary.exists());
        }
    }

    #[test]
    fn a_failed_rename_leaves_the_temporary_file_only_if_asked() {
        let folder = tempfile::tempdir().unwrap();
        // A folder with something in it cannot be renamed over.
        let path = folder.path().join("a");
        fs::create_dir_all(path.join("in")).unwrap();
        let temporary = path.with_extension("new");
        for (leftover, stays) in [(Leftover::Removed, false), (Leftover::Left, true)] {
            assert!(replace(&path, &temporary, Safety::Cache, leftover, b"x").is_err());
            assert_eq!(temporary.exists(), stays);
        }
    }

    #[test]
    fn a_failure_says_at_which_step() {
        let folder = tempfile::tempdir().unwrap();
        let nowhere = folder.path().join("no/a.tmp");
        let failed = write_temporary(&nowhere, Safety::Cache, |_| Ok(()));
        assert!(matches!(failed, Err(Failed::Create(_))));
        let failed = write_temporary(&folder.path().join("a.tmp"), Safety::Cache, |_| {
            Err(io::ErrorKind::StorageFull.into())
        });
        assert!(matches!(failed, Err(Failed::Write(_))));
    }
}
