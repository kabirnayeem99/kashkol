//! Where KOReader keeps a book's metadata, after `docsettings.lua`.

use crate::error::{IoContext, Result};
use crate::lua::{self, Table};
use crate::safe;
use md5::{Digest, Md5};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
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
pub struct Locations {
    pub preferred: MetadataFolder,
    /// `koreader/docsettings`
    pub dir: Option<PathBuf>,
    /// `koreader/hashdocsettings`
    pub hash: Option<PathBuf>,
    /// Kashkol's own store, see [`Locations::own`]. Then nothing is read or
    /// written beside a book.
    pub store: Option<PathBuf>,
}

impl Locations {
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
            dir: Some(koreader.join("docsettings")),
            hash: Some(koreader.join("hashdocsettings")),
            store: None,
        }
    }
}

/// The name of the metadata file, `metadata.epub.lua`
pub(crate) fn file_name(book: &str) -> String {
    let suffix = book
        .rfind('.')
        .map(|dot| &book[dot + 1..])
        .filter(|s| !s.is_empty())
        .unwrap_or("_");
    format!("metadata.{suffix}.lua")
}

/// The path without its last suffix, anywhere in it as Lua's `(.*)%.`
pub(crate) fn stem(book: &str) -> &str {
    book.rfind('.').map_or(book, |dot| &book[..dot])
}

pub(crate) struct Folders {
    /// Beside the book; never in Kashkol's own store
    pub doc: Option<PathBuf>,
    pub dir: Option<PathBuf>,
    pub hash: Option<PathBuf>,
}

impl Folders {
    pub fn of(locations: &Locations, book: &str) -> Self {
        let hash_enabled = locations.preferred == MetadataFolder::Hash
            || locations.hash.as_deref().is_some_and(Path::is_dir);
        Self {
            doc: locations
                .store
                .is_none()
                .then(|| format!("{}.sdr", stem(book)).into()),
            dir: locations.dir.as_ref().map(|root| {
                let mut path = root.as_os_str().to_owned();
                path.push(format!("{}.sdr", stem(book)));
                path.into()
            }),
            hash: locations
                .hash
                .as_ref()
                .filter(|_| hash_enabled)
                .and_then(|root| {
                    let md5 = partial_md5(Path::new(book)).ok()?;
                    Some(root.join(&md5[..2]).join(format!("{md5}.sdr")))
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
            let old = safe::with_suffix(&file, ".old");
            list.push(Some(file));
            list.push(Some(old));
        };
        if let Some(doc) = &self.doc {
            pair(doc);
            // KOReader's older file name, between the first pair and the next
            let base = book.rsplit('/').next().unwrap_or(book);
            list.push(Some(doc.join(format!("{base}.lua"))));
        }
        for folder in [&self.dir, &self.hash].into_iter().flatten() {
            let file = folder.join(&name);
            let old = safe::with_suffix(&file, ".old");
            list.push(Some(file));
            list.push(Some(old));
        }

        let mut found: Vec<(PathBuf, SystemTime)> = Vec::new();
        let mut previous = false;
        for path in list.into_iter().flatten() {
            let time = fs::metadata(&path)
                .ok()
                .filter(fs::Metadata::is_file)
                .and_then(|m| m.modified().ok());
            if let Some(time) = time {
                // A backup never comes before its file, whatever the times say
                if previous && path.extension().is_some_and(|e| e == "old") {
                    if let Some(primary) = found.last_mut() {
                        primary.1 = primary.1.max(time);
                    }
                }
                found.push((path, time));
            }
            previous = time.is_some();
        }
        // Stable, so ties stay in the order of the locations
        found.sort_by_key(|found| std::cmp::Reverse(found.1));
        found
    }
}

pub(crate) struct Loaded {
    pub bytes: Vec<u8>,
    pub table: Table,
    pub modified: SystemTime,
    /// A `.old` file
    pub backup: bool,
}

/// The newest metadata that can be read. Damaged files are left where they are.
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

/// KOReader's `util.partialMD5`: 1 KiB at 0, 1 KiB, 4 KiB, 16 KiB, ... 1 GiB
pub(crate) fn partial_md5(book: &Path) -> Result<String> {
    let hash = || -> io::Result<String> {
        let mut file = File::open(book)?;
        let mut md5 = Md5::new();
        let mut sample = Vec::with_capacity(1024);
        // LuaJIT's `lshift(1024, -2)` is 0
        for offset in std::iter::once(0).chain((0..=10).map(|i| 1024u64 << (2 * i))) {
            file.seek(SeekFrom::Start(offset))?;
            sample.clear();
            (&file).take(1024).read_to_end(&mut sample)?;
            if sample.is_empty() {
                break;
            }
            md5.update(&sample);
        }
        Ok(md5.finalize().iter().map(|b| format!("{b:02x}")).collect())
    };
    hash().context("read", book)
}
