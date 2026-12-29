//! Where KOReader keeps a book's progress and which file wins: `docsettings.lua`.
//!
//! Names already read from a folder rule out most files without a request.

use std::cell::OnceCell;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, SeekFrom};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use luadata::{Limits, Table};

use crate::fs::{FileSystem, FileType, retry};
use crate::md5;

/// KOReader's `document_metadata_folder` setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MetadataFolder {
    #[default]
    BesideBook,
    /// Under `<data dir>/docsettings`, mirroring the book's path.
    DataDir,
    /// Under `<data dir>/hashdocsettings`, named after the book's content.
    ContentHash,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecordFolder {
    Doc,
    Dir,
    Hash,
}

/// Names matched ignoring case, because FAT does. A match only means the file
/// may exist: the request that follows uses KOReader's exact path.
#[derive(Default)]
pub(crate) struct Names(HashSet<Box<[u8]>>);

impl Names {
    fn fold(name: &[u8]) -> Box<[u8]> {
        match std::str::from_utf8(name) {
            Ok(text) => text.to_lowercase().into_bytes().into(),
            Err(_) => name.to_ascii_lowercase().into(),
        }
    }

    /// Keeps the names that can matter to a sidecar lookup.
    pub(crate) fn note(&mut self, name: &[u8]) {
        let ends = |tail: &[u8]| {
            name.len() >= tail.len() && name[name.len() - tail.len()..].eq_ignore_ascii_case(tail)
        };
        if ends(b".sdr") || ends(b".lua") || ends(b".lua.old") {
            self.0.insert(Self::fold(name));
        }
    }

    fn has(&self, name: &[u8]) -> bool {
        self.0.contains(&Self::fold(name))
    }
}

/// What a listing knows about the folder being listed.
pub(crate) struct Folder {
    beside: Names,
    mirrored: Names,
}

/// A book the browser is looking at.
pub(crate) struct Book<'a> {
    pub path: &'a Path,
    hash: OnceCell<Option<String>>,
}

impl<'a> Book<'a> {
    pub(crate) fn new(path: &'a Path) -> Self {
        Book {
            path,
            hash: OnceCell::new(),
        }
    }

    fn name(&self) -> &[u8] {
        self.path.file_name().map_or(&[], OsStr::as_bytes)
    }
}

/// Progress values of an opened book. `table` is `None` when no file is usable.
pub(crate) struct Opened {
    pub table: Option<Table>,
}

pub(crate) struct Sidecars<'a> {
    fs: &'a dyn FileSystem,
    preference: MetadataFolder,
    data_dir: Option<&'a Path>,
    hash_enabled: bool,
    history: Names,
    buffer: Vec<u8>,
}

impl<'a> Sidecars<'a> {
    pub(crate) fn new(
        fs: &'a dyn FileSystem,
        preference: MetadataFolder,
        data_dir: Option<&'a Path>,
    ) -> io::Result<Self> {
        let mut sidecars = Sidecars {
            fs,
            preference,
            data_dir,
            hash_enabled: false,
            history: Names::default(),
            buffer: Vec::new(),
        };
        if let Some(data) = data_dir {
            sidecars.hash_enabled = retry(|| fs.stat(&data.join("hashdocsettings")))
                .is_ok_and(|s| s.file_type == FileType::Folder);
            sidecars.history = sidecars.names_in(&data.join("history"))?;
        }
        Ok(sidecars)
    }

    /// Names of a folder that may not exist.
    fn names_in(&self, path: &Path) -> io::Result<Names> {
        let read = retry(|| {
            let mut names = Names::default();
            self.fs
                .read_dir(path, &mut |name, _| names.note(name.as_bytes()))?;
            Ok(names)
        });
        match read {
            Err(e) if is_absent(&e) => Ok(Names::default()),
            result => result,
        }
    }

    /// `beside` holds the names read from `path` itself.
    pub(crate) fn folder(&self, path: &Path, beside: Names) -> io::Result<Folder> {
        let mirrored = match self.data_dir {
            Some(data) => {
                let mut mirror = data.join("docsettings").into_os_string();
                mirror.push(path);
                self.names_in(Path::new(&mirror))?
            }
            None => Names::default(),
        };
        Ok(Folder { beside, mirrored })
    }

    /// Whether finding a progress file means reading the book.
    pub(crate) fn reads_books(&self) -> bool {
        self.preference == MetadataFolder::ContentHash || self.hash_enabled
    }

    fn locations(&self) -> impl Iterator<Item = RecordFolder> {
        use RecordFolder::*;
        let order = match self.preference {
            MetadataFolder::BesideBook => [Doc, Dir, Hash],
            MetadataFolder::DataDir => [Dir, Doc, Hash],
            MetadataFolder::ContentHash => [Hash, Doc, Dir],
        };
        let hash = self.reads_books();
        order.into_iter().filter(move |&l| l != Hash || hash)
    }

    /// The `.sdr` folder of a book at a location, or `None` if it cannot exist.
    fn sdr(&self, folder: &Folder, book: &Book, location: RecordFolder) -> Option<PathBuf> {
        // Like KOReader, drop the last suffix of the whole path, even one that
        // belongs to a parent folder.
        let path = book.path.as_os_str().as_bytes();
        let dot = path.iter().rposition(|&c| c == b'.');
        let stem = &path[..dot.unwrap_or(path.len())];
        let name_start = path.len() - book.name().len();
        let known = |names: &Names| {
            let in_name = dot.is_none_or(|d| d >= name_start);
            !in_name || names.has(&[&stem[name_start..], b".sdr"].concat())
        };
        let with_sdr = |mut bytes: Vec<u8>| {
            bytes.extend_from_slice(b".sdr");
            PathBuf::from(OsString::from_vec(bytes))
        };
        match location {
            RecordFolder::Doc => known(&folder.beside).then(|| with_sdr(stem.to_vec())),
            RecordFolder::Dir => {
                let root = self.data_dir?.join("docsettings");
                known(&folder.mirrored)
                    .then(|| with_sdr([root.as_os_str().as_bytes(), stem].concat()))
            }
            RecordFolder::Hash => {
                let data = self.data_dir?;
                match book.hash.get_or_init(|| self.partial_md5(book.path)) {
                    Some(hash) => Some(
                        data.join("hashdocsettings")
                            .join(&hash[..2])
                            .join(format!("{hash}.sdr")),
                    ),
                    None => self.sdr(folder, book, RecordFolder::Doc),
                }
            }
        }
    }

    /// `util.partialMD5`: up to twelve 1 KiB samples spread through the file.
    fn partial_md5(&self, path: &Path) -> Option<String> {
        const SAMPLE_BYTES: u64 = 1024;
        // After the start of the file: at this offset, then four times as far
        // each time.
        const FIRST_OFFSET: u64 = 1024;
        const LAST_STEP: i32 = 10;
        let mut file = retry(|| self.fs.open(path)).ok()?;
        let mut samples = Vec::new();
        for offset in std::iter::once(0).chain((0..=LAST_STEP).map(|i| FIRST_OFFSET << (2 * i))) {
            file.seek(SeekFrom::Start(offset)).ok()?;
            let before = samples.len();
            (&mut file)
                .take(SAMPLE_BYTES)
                .read_to_end(&mut samples)
                .ok()?;
            if samples.len() == before {
                break;
            }
        }
        Some(md5::hex_digest(&samples))
    }

    fn history_file(&self, book: &Book) -> Option<(PathBuf, OsString)> {
        let data = self.data_dir?;
        let path = book.path.as_os_str().as_bytes();
        let folder = &path[..path.len() - book.name().len()];
        let mut name = [b"[", folder, b"] ", book.name(), b".lua"].concat();
        name.iter_mut()
            .filter(|c| **c == b'/')
            .for_each(|c| *c = b'#');
        let name = OsString::from_vec(name);
        Some((data.join("history").join(&name), name))
    }

    fn is_file(&self, path: &Path) -> bool {
        retry(|| self.fs.stat(path)).is_ok_and(|s| s.file_type == FileType::File)
    }

    /// `hasSidecarFile`: what makes KOReader call a book opened.
    pub(crate) fn has_been_opened(&self, folder: &Folder, book: &Book) -> bool {
        let metadata = metadata_name(book);
        let beside = self.locations().any(|location| {
            self.sdr(folder, book, location)
                .is_some_and(|sdr| self.is_file(&sdr.join(&metadata)))
        });
        beside
            || self.history_file(book).is_some_and(|(path, name)| {
                self.history.has(name.as_bytes()) && self.is_file(&path)
            })
    }

    /// The progress of a book, or `None` if it has never been opened.
    pub(crate) fn open(&mut self, folder: &Folder, book: &Book, keys: &[&str]) -> Option<Opened> {
        let (first, alone) = {
            let mut places = self
                .locations()
                .filter_map(|l| Some((l, self.sdr(folder, book, l)?)));
            (places.next(), places.next().is_none())
        };

        let legacy_history = self.history_file(book).filter(|(_, name)| {
            let old = [name.as_bytes(), b".old"].concat();
            self.history.has(name.as_bytes()) || self.history.has(&old)
        });
        let kpdfview = [book.name(), b".kpdfview.lua"].concat();
        let has_kpdfview = folder.beside.has(&kpdfview);
        let simple = alone && legacy_history.is_none() && !has_kpdfview;

        let metadata = metadata_name(book);
        let legacy_name = |sdr: &Path| {
            let mut name = book.name().to_vec();
            name.extend_from_slice(b".lua");
            sdr.join(OsStr::from_bytes(&name))
        };

        // The usual case: one place to look, where the current file beats its backup.
        if simple
            && let Some((location, sdr)) = &first
            && !(*location == RecordFolder::Doc && self.is_file(&legacy_name(sdr)))
        {
            let current = sdr.join(&metadata);
            return match self.read(&current, keys) {
                Ok(Some(table)) => Some(Opened { table: Some(table) }),
                Err(e) if is_absent(&e) => None,
                Err(_) if !self.is_file(&current) => None,
                _ => Some(Opened {
                    table: self.read(&with_old(&current), keys).ok().flatten(),
                }),
            };
        }
        if first.is_none() && legacy_history.is_none() {
            return None;
        }
        if !self.has_been_opened(folder, book) {
            return None;
        }

        let mut paths = Vec::new();
        let hash_enabled = self.hash_enabled;
        for location in [RecordFolder::Doc, RecordFolder::Dir, RecordFolder::Hash] {
            if location == RecordFolder::Hash && !hash_enabled {
                continue;
            }
            let Some(sdr) = self.sdr(folder, book, location) else {
                continue;
            };
            let current = sdr.join(&metadata);
            let backup = with_old(&current);
            paths.extend([(current, false), (backup, true)]);
            if location == RecordFolder::Doc {
                paths.push((legacy_name(&sdr), false));
            }
        }
        if let Some((path, _)) = legacy_history {
            let backup = with_old(&path);
            paths.extend([(path, false), (backup, true)]);
        }
        if has_kpdfview {
            let mut path = book.path.as_os_str().to_owned();
            path.push(".kpdfview.lua");
            paths.push((path.into(), false));
        }
        let table = self
            .newest_first(paths)
            .iter()
            .find_map(|path| self.read(path, keys).ok().flatten());
        Some(Opened { table })
    }

    /// `buildCandidates`. The flag marks a backup of the path before it.
    fn newest_first(&self, paths: Vec<(PathBuf, bool)>) -> Vec<PathBuf> {
        let mut found: Vec<(i64, PathBuf)> = Vec::new();
        let mut previous_exists = false;
        for (path, is_backup) in paths {
            let stat = retry(|| self.fs.stat(&path))
                .ok()
                .filter(|s| s.file_type == FileType::File);
            if let Some(stat) = &stat {
                // A current file never sorts behind its own backup.
                if is_backup
                    && previous_exists
                    && let Some(current) = found.last_mut()
                {
                    current.0 = current.0.max(stat.modified);
                }
                found.push((stat.modified, path));
            }
            previous_exists = stat.is_some();
        }
        // Stable, so equal times keep the order of priority.
        found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
        found.into_iter().map(|(_, path)| path).collect()
    }

    /// `Ok(None)` for a file KOReader would reject: empty, damaged or without entries.
    fn read(&mut self, path: &Path, keys: &[&str]) -> io::Result<Option<Table>> {
        let limits = Limits::default();
        let mut file = retry(|| self.fs.open(path))?;
        self.buffer.clear();
        (&mut file)
            .take(limits.max_bytes as u64 + 1)
            .read_to_end(&mut self.buffer)?;
        let wanted = |key: &[u8]| keys.iter().any(|k| k.as_bytes() == key);
        Ok(luadata::parse_selected(&self.buffer, limits, wanted)
            .ok()
            .filter(|document| document.has_entries)
            .map(|document| document.table))
    }

    /// The custom metadata file KOReader would read for a book.
    pub(crate) fn custom_metadata(
        &mut self,
        folder: &Folder,
        book: &Book,
        keys: &[&str],
    ) -> Option<Table> {
        let path = self.locations().find_map(|location| {
            let path = self
                .sdr(folder, book, location)?
                .join("custom_metadata.lua");
            self.is_file(&path).then_some(path)
        })?;
        self.read(&path, keys).ok().flatten()
    }
}

fn metadata_name(book: &Book) -> OsString {
    let suffix = crate::books::suffix(book.name());
    let suffix = if suffix.is_empty() { b"_" } else { suffix };
    OsString::from_vec([b"metadata.", suffix, b".lua"].concat())
}

fn with_old(path: &Path) -> PathBuf {
    let mut old = path.as_os_str().to_owned();
    old.push(".old");
    old.into()
}

/// Errors that mean there is nothing at a path.
fn is_absent(error: &io::Error) -> bool {
    use io::ErrorKind::*;
    matches!(
        error.kind(),
        NotFound | NotADirectory | IsADirectory | InvalidFilename
    )
}
