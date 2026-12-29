//! Where KOReader keeps a book's record, after `docsettings.lua`.

use crate::error::{IoContext, Result};
use crate::lua::{self, Table};
use crate::safe;
use koreader_files::{checksum, record};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// KOReader's `document_metadata_folder` setting
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MetadataFolder {
    #[default]
    Doc,
    Dir,
    Hash,
}

#[derive(Debug, Clone, Default)]
pub struct RecordFolders {
    pub preferred: MetadataFolder,
    /// `koreader/docsettings`
    pub dir: Option<PathBuf>,
    /// `koreader/hashdocsettings`
    pub hash: Option<PathBuf>,
    /// Kashkol's own store, see [`RecordFolders::own`]. Then nothing is read or
    /// written beside a book.
    pub store: Option<PathBuf>,
}

impl RecordFolders {
    /// The folders of the KOReader installed at `koreader`, and the one it is
    /// set to use. Only reads.
    pub fn of_koreader(koreader: &Path) -> Self {
        let preferred = safe::read(&koreader.join("settings.reader.lua"), lua::MAX_BYTES)
            .ok()
            .flatten()
            .and_then(|bytes| lua::parse(&bytes))
            .and_then(|t| match t.str("document_metadata_folder").as_deref() {
                Some("dir") => Some(MetadataFolder::Dir),
                Some("hash") => Some(MetadataFolder::Hash),
                _ => None,
            })
            .unwrap_or_default();
        Self {
            preferred,
            dir: Some(koreader.join(record::BY_PATH)),
            hash: Some(koreader.join(record::BY_HASH)),
            store: None,
        }
    }
}

pub(crate) use record::file_name;
#[cfg(test)]
pub(crate) use record::stem;

pub(crate) struct Folders {
    /// Beside the book; never in Kashkol's own store
    pub doc: Option<PathBuf>,
    pub dir: Option<PathBuf>,
    pub hash: Option<PathBuf>,
}

impl Folders {
    pub fn of(folders: &RecordFolders, book: &str) -> Self {
        let hash_enabled = folders.preferred == MetadataFolder::Hash
            || folders.hash.as_deref().is_some_and(Path::is_dir);
        Self {
            doc: folders.store.is_none().then(|| record::folder(book).into()),
            dir: folders.dir.as_ref().map(|root| {
                let mut path = root.as_os_str().to_owned();
                path.push(record::folder(book));
                path.into()
            }),
            hash: folders
                .hash
                .as_ref()
                .filter(|_| hash_enabled)
                .and_then(|root| {
                    let md5 = partial_md5(Path::new(book)).ok()?;
                    Some(root.join(record::hash_folder(&md5)?))
                }),
        }
    }

    /// Where to write, the first one that works
    pub fn for_writing(&self, preferred: MetadataFolder) -> Vec<&Path> {
        match preferred {
            MetadataFolder::Doc => [self.doc.as_ref(), self.dir.as_ref()]
                .into_iter()
                .flatten()
                .map(PathBuf::as_path)
                .collect(),
            MetadataFolder::Dir => self
                .dir
                .as_deref()
                .or(self.doc.as_deref())
                .into_iter()
                .collect(),
            MetadataFolder::Hash => self
                .hash
                .as_deref()
                .or(self.doc.as_deref())
                .into_iter()
                .collect(),
        }
    }

    /// The metadata files there are, the one KOReader would read first
    pub(crate) fn candidates(&self, book: &str) -> Vec<(PathBuf, SystemTime)> {
        let name = file_name(book);
        let mut list = Vec::new();
        let mut pair = |folder: &Path| {
            let file = folder.join(&name);
            let old = safe::with_suffix(&file, record::BACKUP_SUFFIX);
            list.push(Some(file));
            list.push(Some(old));
        };
        if let Some(doc) = &self.doc {
            pair(doc);
            // KOReader's older file name, between the first pair and the next
            list.push(Some(doc.join(record::earlier_name(book))));
        }
        for folder in [&self.dir, &self.hash].into_iter().flatten() {
            let file = folder.join(&name);
            let old = safe::with_suffix(&file, record::BACKUP_SUFFIX);
            list.push(Some(file));
            list.push(Some(old));
        }

        let places = list.into_iter().flatten().map(|path| {
            let modified = fs::metadata(&path)
                .ok()
                .filter(fs::Metadata::is_file)
                .and_then(|m| m.modified().ok())?;
            let backup = path.extension().is_some_and(|e| e == "old");
            Some(record::Copy {
                item: path,
                modified,
                backup,
            })
        });
        record::newest_first(places)
    }
}

pub(crate) struct Loaded {
    pub bytes: Vec<u8>,
    pub table: Table,
    pub modified: SystemTime,
    /// A `.old` file
    pub backup: bool,
}

/// The newest record that can be read. Damaged files are left where they are.
pub(crate) fn load(folders: &Folders, book: &str) -> Result<Option<Loaded>> {
    read_first(folders.candidates(book))
}

/// The first of `candidates` that can be read
pub(crate) fn read_first(candidates: Vec<(PathBuf, SystemTime)>) -> Result<Option<Loaded>> {
    for (path, modified) in candidates {
        let Some(bytes) = safe::read(&path, lua::MAX_BYTES)? else {
            continue;
        };
        if let Some(table) = lua::parse(&bytes).filter(|t| !t.is_empty()) {
            return Ok(Some(Loaded {
                backup: path.extension().is_some_and(|e| e == "old"),
                bytes,
                table,
                modified,
            }));
        }
    }
    Ok(None)
}

/// The checksum KOReader knows the book by
pub(crate) fn partial_md5(book: &Path) -> Result<String> {
    File::open(book)
        .and_then(|mut file| checksum::partial_md5(&mut file))
        .context("read", book)
}
