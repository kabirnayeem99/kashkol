//! Replacing a file so that power loss or an error at any step leaves a
//! complete one: written beside it, synced, then renamed over it. FAT has no
//! hard links, so the old file is kept by renaming it to `.old` first, as
//! KOReader does; readers fall back to that name.

use crate::error::{IoContext, Result};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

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

pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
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
    let mut file = step(Step::Create)
        .and_then(|()| File::create(tmp))
        .context("create", tmp)?;
    step(Step::Write)
        .and_then(|()| fill(&mut file))
        .context("write", tmp)?;
    step(Step::Sync)
        .and_then(|()| file.sync_all())
        .context("write", tmp)?;
    drop(file);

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
    if let Some(folder) = path.parent() {
        let _ = File::open(folder).and_then(|f| f.sync_all());
    }
    Ok(())
}
