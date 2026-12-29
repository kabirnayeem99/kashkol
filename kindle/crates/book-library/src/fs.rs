//! The few disk requests a listing makes, behind a trait so failures can be injected.

use std::ffi::OsString;
use std::io::{self, Read, Seek};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileType {
    File,
    Folder,
    Symlink,
    Other,
}

impl From<std::fs::FileType> for FileType {
    fn from(kind: std::fs::FileType) -> Self {
        if kind.is_file() {
            FileType::File
        } else if kind.is_dir() {
            FileType::Folder
        } else if kind.is_symlink() {
            FileType::Symlink
        } else {
            FileType::Other
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Stat {
    pub file_type: FileType,
    pub size: u64,
    pub modified: i64,
    pub accessed: i64,
    pub device: u64,
    pub inode: u64,
}

pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

pub trait FileSystem {
    /// Visits every entry of a folder, without `.` and `..`, in the order the
    /// system returns them.
    fn read_dir(
        &self,
        path: &Path,
        visit: &mut dyn FnMut(OsString, io::Result<FileType>),
    ) -> io::Result<()>;

    /// Follows symbolic links.
    fn stat(&self, path: &Path) -> io::Result<Stat>;

    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadSeek>>;
}

/// The real file system.
pub struct Disk;

impl FileSystem for Disk {
    fn read_dir(
        &self,
        path: &Path,
        visit: &mut dyn FnMut(OsString, io::Result<FileType>),
    ) -> io::Result<()> {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            // Costs a request only when the folder read did not carry the type.
            visit(entry.file_name(), entry.file_type().map(FileType::from));
        }
        Ok(())
    }

    fn stat(&self, path: &Path) -> io::Result<Stat> {
        let meta = std::fs::metadata(path)?;
        Ok(Stat {
            file_type: meta.file_type().into(),
            size: meta.size(),
            modified: meta.mtime(),
            accessed: meta.atime(),
            device: meta.dev(),
            inode: meta.ino(),
        })
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadSeek>> {
        Ok(Box::new(std::fs::File::open(path)?))
    }
}

/// Repeats a request that a signal interrupted, a bounded number of times.
pub(crate) fn retry<T>(mut request: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    const MAX_RETRIES: u32 = 16;
    let mut attempts = 0;
    loop {
        match request() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted && attempts < MAX_RETRIES => {
                attempts += 1
            }
            result => return result,
        }
    }
}
