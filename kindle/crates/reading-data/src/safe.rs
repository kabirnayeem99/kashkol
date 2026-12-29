//! Replacing a file so that power loss or an error at any step leaves a
//! complete one: written beside it, synced, then renamed over it. FAT has no
//! hard links, so the old file is kept by renaming it to `.old` first, as
//! KOReader does; readers fall back to that name.

use crate::error::{IoContext, Result};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;
use std::time::{Duration, SystemTime};

use replace_file::{sync_folder, write_temporary, Failed, Safety};

pub(crate) use replace_file::with_suffix;

/// As KOReader: a file younger than this does not become the `.old` one, so
/// that the backup stays from before this reading session
const BACKUP_AGE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Existing {
    /// Keep it as `.old`, if it is old enough or there is none yet
    Backup,
    /// It is damaged: keep it as `.damaged` and leave `.old` alone
    SetAside,
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    Create,
    Write,
    Sync,
    KeepOld,
    Rename,
}

#[cfg(test)]
thread_local! {
    /// The step that fails, and whether it is as if the power went: nothing
    /// is tidied up
    pub(crate) static FAULT: std::cell::Cell<Option<(Step, bool)>> = const { std::cell::Cell::new(None) };
}

fn step(_step: Step) -> io::Result<()> {
    #[cfg(test)]
    if FAULT.get().is_some_and(|(at, _)| at == _step) {
        return Err(ErrorKind::StorageFull.into());
    }
    Ok(())
}

fn power_lost() -> bool {
    #[cfg(test)]
    return FAULT.get().is_some_and(|(_, lost)| lost);
    #[cfg(not(test))]
    false
}

/// `Ok(None)` if there is no such file
pub(crate) fn read(path: &Path, max: usize) -> Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(None)
        }
        Err(e) => return Err(e).context("open", path),
    };
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .context("read", path)?;
    if bytes.len() > max {
        return Err(crate::Error::TooLarge(path.to_owned()));
    }
    Ok(Some(bytes))
}

pub(crate) fn write(path: &Path, bytes: &[u8], existing: Existing) -> Result<()> {
    write_with(path, existing, |file| file.write_all(bytes))
}

pub(crate) fn write_with(
    path: &Path,
    existing: Existing,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<()> {
    let tmp = with_suffix(path, ".tmp");
    let result = write_through(path, &tmp, fill, existing);
    if result.is_err() && !power_lost() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_through(
    path: &Path,
    tmp: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
    existing: Existing,
) -> Result<()> {
    step(Step::Create).context("create", tmp)?;
    let written = write_temporary(tmp, Safety::Durable, |file| {
        step(Step::Write)?;
        fill(file)?;
        step(Step::Sync)
    });
    match written {
        Ok(()) => {}
        Err(Failed::Create(e)) => return Err(e).context("create", tmp),
        Err(Failed::Write(e)) => return Err(e).context("write", tmp),
    }

    let kept = match existing {
        Existing::Replace => None,
        Existing::SetAside => Some(with_suffix(path, ".damaged")),
        Existing::Backup => {
            let old = with_suffix(path, ".old");
            let aged = fs::metadata(path)
                .and_then(|m| m.modified())
                .is_ok_and(|at| {
                    SystemTime::now()
                        .duration_since(at)
                        .is_ok_and(|age| age > BACKUP_AGE)
                });
            (aged || !old.exists()).then_some(old)
        }
    };
    let mut moved = None;
    if let Some(kept) = kept {
        match step(Step::KeepOld).and_then(|()| fs::rename(path, &kept)) {
            Ok(()) => moved = Some(kept),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e).context("keep a copy of", path),
        }
    }
    if let Err(e) = step(Step::Rename).and_then(|()| fs::rename(tmp, path)) {
        if let (Some(kept), false) = (moved, power_lost()) {
            let _ = fs::rename(kept, path);
        }
        return Err(e).context("replace", path);
    }
    // Some filesystems cannot sync a folder. The file itself is already safe.
    let _ = sync_folder(path);
    Ok(())
}
