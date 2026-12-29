//! Copies what KOReader and Kashkol keep about their owner to this Mac:
//! settings, reading progress, highlights and statistics. Nothing on the e-reader
//! is changed.

use crate::{Error, Result};
use kashkol_koreader::{EReaderConnection, KoreaderFile};
use serde::{Deserialize, Serialize};
use std::fs::{self, DirBuilder};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

const UNFINISHED: &str = ".unfinished-";
/// How many files are read with one command
const TOGETHER: usize = 40;
/// A database can change while it is copied
const TRIES: usize = 3;
/// Less than a day, so that connecting at the same hour each day is enough
const FRESH: Duration = Duration::from_secs(20 * 60 * 60);

const HOW_TO_RESTORE: &str = "\
A copy of what KOReader keeps: its settings, reading progress, highlights and
statistics, and if Kashkol runs on the e-reader, its own of these (in the
folder kashkol/data/store). The books themselves are not in it.

To put it back after the e-reader was reset:

1. Install KOReader and put your books back, in the same folders as before.
2. Close KOReader and connect the e-reader by USB.
3. Copy what is in the folder \"Files\" onto the e-reader's disk. The folders in
   it are where they belong: merge them with those that are there, do not
   replace them. In the Finder, hold Option while dragging to be offered Merge.
   On a Kobo a folder is hidden, press Command-Shift-Period to see it.
4. Eject the e-reader and open KOReader.

This folder can hold passwords that you entered in KOReader and the keys of its
SSH server. Do not share it.
";

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Backup {
    pub folder: PathBuf,
    /// Unix seconds
    pub made_at: i64,
    /// What could not be copied. Only known right after it was made.
    pub problems: Vec<String>,
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

fn make_folder(path: &Path) -> Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(io_error(path))
}

/// The newest finished one of an e-reader
pub fn latest(backups: &Path, ereader: &str) -> Option<Backup> {
    fs::read_dir(backups.join(ereader))
        .ok()?
        .flatten()
        .filter(|f| !f.file_name().to_string_lossy().starts_with('.') && f.path().is_dir())
        .filter_map(|f| Some((f.metadata().ok()?.created().ok()?, f.path())))
        .max()
        .map(|(made, folder)| Backup {
            folder,
            made_at: made
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
            problems: Vec::new(),
        })
}

pub fn is_due(latest: Option<&Backup>) -> bool {
    let now = SystemTime::now();
    latest.is_none_or(|b| {
        let made = SystemTime::UNIX_EPOCH + Duration::from_secs(b.made_at.max(0) as u64);
        now.duration_since(made).is_ok_and(|age| age > FRESH)
    })
}

/// Older ones are never removed: after a reset, a new one has less in it
pub fn back_up(
    ereader: &mut dyn EReaderConnection,
    backups: &Path,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Backup> {
    let folder = backups.join(&ereader.info().name);
    make_folder(&folder)?;
    for left in fs::read_dir(&folder).map_err(io_error(&folder))?.flatten() {
        if left.file_name().to_string_lossy().starts_with(UNFINISHED) {
            let _ = fs::remove_dir_all(left.path());
        }
    }
    let name = kashkol_library::local_time()?;
    let unfinished = folder.join(format!("{UNFINISHED}{name}"));
    let ans = fill(ereader, &unfinished, progress).and_then(|problems| {
        let done = folder.join(&name);
        fs::rename(&unfinished, &done).map_err(io_error(&done))?;
        Ok(Backup {
            problems,
            ..latest(backups, &ereader.info().name).unwrap_or_default()
        })
    });
    if ans.is_err() {
        let _ = fs::remove_dir_all(&unfinished);
    }
    ans
}

fn fill(
    ereader: &mut dyn EReaderConnection,
    folder: &Path,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Vec<String>> {
    let files: Vec<KoreaderFile> = ereader
        .files_to_back_up()?
        .into_iter()
        .filter(|f| is_inside(&f.place))
        .collect();
    let into = folder.join("Files");
    make_folder(&into)?;
    let mut problems = Vec::new();
    for (i, some) in files.chunks(TOGETHER).enumerate() {
        progress(i * TOGETHER, files.len());
        problems.extend(copy(ereader, some, &into)?);
    }
    progress(files.len(), files.len());
    for database in files.iter().filter(|f| is_database(&f.place)) {
        // With its journal, which belongs to it
        let parts: Vec<KoreaderFile> = files
            .iter()
            .filter(|f| {
                f.place
                    .strip_prefix(&database.place)
                    .is_some_and(|rest| ["", "-journal", "-wal"].contains(&rest))
            })
            .cloned()
            .collect();
        let path = into.join(&database.place);
        for tried in 1.. {
            let Err(reason) = kashkol_library::check_database(&path) else {
                break;
            };
            if tried == TRIES {
                problems.push(format!("{}: {reason}", database.place));
                break;
            }
            for part in &parts {
                let _ = fs::remove_file(into.join(&part.place));
            }
            copy(ereader, &parts, &into)?;
        }
    }
    let note = folder.join("How to restore.txt");
    fs::write(&note, HOW_TO_RESTORE).map_err(io_error(&note))?;
    Ok(problems)
}

fn copy(
    ereader: &mut dyn EReaderConnection,
    files: &[KoreaderFile],
    into: &Path,
) -> Result<Vec<String>> {
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let mut problems = Vec::new();
    for (file, contents) in files.iter().zip(ereader.read_files(&paths)?) {
        let Some(contents) = contents else {
            problems.push(format!("{}: could not be read", file.place));
            continue;
        };
        let path = into.join(&file.place);
        if let Some(parent) = path.parent() {
            make_folder(parent)?;
        }
        let written = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .and_then(|mut f| f.write_all(&contents));
        match written {
            // Two names that are the same to macOS
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                problems.push(format!("{}: {e}", file.place));
            }
            other => other.map_err(io_error(&path))?,
        }
    }
    Ok(problems)
}

/// The e-reader says where files go, and must not reach other places
fn is_inside(place: &str) -> bool {
    !place.is_empty()
        && Path::new(place)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

fn is_database(place: &str) -> bool {
    place.ends_with(".sqlite3") || place.ends_with(".sqlite")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert!(is_inside("koreader/settings/a.lua") && is_inside(".adds/koreader/b"));
        for bad in ["", "/etc/passwd", "../a", "a/../../b"] {
            assert!(!is_inside(bad), "{bad}");
        }
    }

    #[test]
    fn when_it_is_due() {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let made = |ago: i64| Backup {
            made_at: now - ago,
            ..Backup::default()
        };
        assert!(is_due(None) && is_due(Some(&made(21 * 3600))));
        assert!(!is_due(Some(&made(3600))) && !is_due(Some(&made(-3600))));
    }
}
