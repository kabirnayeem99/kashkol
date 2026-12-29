//! File operations that leave either the old state or the new one, never half a
//! file, and never overwrite.

use crate::error::{Error, IoContext, Result};
use rustix::fs::{RenameFlags, CWD};
use rustix::io::Errno;
use sha2::{Digest, Sha256};
use std::fs::{self, File, TryLockError};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

const LOCK_PATIENCE: Duration = Duration::from_secs(60);

pub(crate) struct WriteLock(#[allow(dead_code)] File);

impl WriteLock {
    pub fn acquire(path: &Path) -> Result<Self> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
            .context("open", path)?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self(file)),
                Err(TryLockError::WouldBlock) if start.elapsed() < LOCK_PATIENCE => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(TryLockError::WouldBlock) => return Err(Error::Busy),
                Err(TryLockError::Error(e)) => return Err(e).context("lock", path),
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub size: u64,
    pub mtime_ns: i64,
}

impl Stamp {
    pub fn of(path: &Path) -> Result<Self> {
        let details = fs::metadata(path).context("read", path)?;
        let modified = details.modified().context("read", path)?;
        let since_epoch = modified.duration_since(UNIX_EPOCH).unwrap_or_default();
        Ok(Self {
            size: details.len(),
            mtime_ns: i64::try_from(since_epoch.as_nanos()).unwrap_or(i64::MAX),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fingerprint {
    pub sha256: String,
    pub stamp: Stamp,
}

impl Fingerprint {
    pub fn of(path: &Path) -> Result<Self> {
        let stamp = Stamp::of(path)?;
        let sha256 = sha256(path)?;
        if Stamp::of(path)? != stamp {
            return Err(Error::FileChanging(path.to_owned()));
        }
        Ok(Self { sha256, stamp })
    }
}

fn sha256(path: &Path) -> Result<String> {
    let mut file = File::open(path).context("open", path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e).context("read", path),
        }
    }
    Ok(hex(&hasher.finalize()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) struct Staged {
    path: PathBuf,
    placed: bool,
}

impl Staged {
    fn new(tmp_dir: &Path) -> Self {
        Self {
            path: tmp_dir.join(uuid::Uuid::new_v4().to_string()),
            placed: false,
        }
    }

    pub fn copy_of(source: &Path, tmp_dir: &Path) -> Result<Self> {
        let staged = Self::new(tmp_dir);
        // On APFS this is a clone, which takes no time or space
        fs::copy(source, &staged.path).context("copy", source)?;
        fs::set_permissions(&staged.path, fs::Permissions::from_mode(0o644))
            .context("set permissions of", &staged.path)?;
        sync(&staged.path)?;
        Ok(staged)
    }

    pub fn containing(bytes: &[u8], tmp_dir: &Path) -> Result<Self> {
        let staged = Self::new(tmp_dir);
        let mut file = File::create_new(&staged.path).context("create", &staged.path)?;
        file.write_all(bytes).context("write", &staged.path)?;
        file.sync_all().context("write", &staged.path)?;
        Ok(staged)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn place(&mut self, target: &Path) -> Result<bool> {
        self.placed = rename_new(&self.path, target)?;
        Ok(self.placed)
    }

    pub fn place_over(&mut self, target: &Path) -> Result<()> {
        fs::rename(&self.path, target).context("replace", target)?;
        self.placed = true;
        Ok(())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.placed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(crate) fn rename_new(from: &Path, to: &Path) -> Result<bool> {
    match rustix::fs::renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(true),
        Err(Errno::EXIST) => Ok(false),
        // Filesystems without the exclusive rename. The write lock keeps other
        // Kashkol processes out, so checking first is good enough.
        Err(Errno::NOTSUP | Errno::INVAL | Errno::NOSYS) => {
            if exists(to)? {
                return Ok(false);
            }
            fs::rename(from, to).context("rename", from)?;
            Ok(true)
        }
        Err(e) => Err(std::io::Error::from(e)).context("rename", from),
    }
}

pub(crate) fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).context("read", path),
    }
}

pub(crate) fn sync(path: &Path) -> Result<()> {
    File::open(path)
        .and_then(|f| f.sync_all())
        .context("write", path)
}

#[derive(Default)]
pub(crate) struct Undo {
    steps: Vec<Step>,
}

enum Step {
    Remove(PathBuf),
    MoveBack { from: PathBuf, to: PathBuf },
    PutBack { old: Staged, target: PathBuf },
}

impl Undo {
    pub fn remove(&mut self, path: PathBuf) {
        self.steps.push(Step::Remove(path));
    }

    pub fn move_back(&mut self, from: PathBuf, to: PathBuf) {
        self.steps.push(Step::MoveBack { from, to });
    }

    pub fn put_back(&mut self, old: Staged, target: PathBuf) {
        self.steps.push(Step::PutBack { old, target });
    }

    pub fn keep(mut self) {
        self.steps.clear();
    }
}

impl Drop for Undo {
    fn drop(&mut self) {
        for step in self.steps.drain(..).rev() {
            let _ = match step {
                Step::Remove(path) => fs::remove_file(path).is_ok(),
                Step::MoveBack { from, to } => rename_new(&from, &to).unwrap_or(false),
                Step::PutBack { mut old, target } => old.place_over(&target).is_ok(),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        assert!(!rename_new(&a, &b).unwrap());
        assert_eq!(fs::read(&b).unwrap(), b"b");
        assert!(rename_new(&a, &dir.path().join("c")).unwrap());
    }

    #[test]
    fn unplaced_files_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let staged = Staged::containing(b"x", dir.path()).unwrap();
        let path = staged.path().to_owned();
        assert!(path.exists());
        drop(staged);
        assert!(!path.exists());
    }

    #[test]
    fn undo_reverses_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = |n: &str| dir.path().join(n);
        fs::write(p("a"), "a").unwrap();
        let mut undo = Undo::default();
        rename_new(&p("a"), &p("b")).unwrap();
        undo.move_back(p("b"), p("a"));
        rename_new(&p("b"), &p("c")).unwrap();
        undo.move_back(p("c"), p("b"));
        drop(undo);
        assert_eq!(fs::read(p("a")).unwrap(), b"a");
    }
}
