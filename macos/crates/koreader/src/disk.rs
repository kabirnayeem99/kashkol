//! Reads a Kindle that is a disk: what KOReader noted about books, and Kashkol
//! if it is there. Nothing is written. What cannot be read is left for another
//! time.

use crate::device::EReaderBook;
use crate::kashkol::{self, Found, KashkolRecord, Store};
use crate::records::{self, Record, Stored};
use crate::sidecar::Sidecar;
use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Where the Kindle itself sees its disk
pub(crate) const DISK: &str = "/mnt/us";
/// More than a person has; a damaged disk could seem to hold endless books
pub(crate) const MAX_BOOKS: usize = 20_000;
/// Folders inside folders, which a damaged disk could nest without end
pub(crate) const MAX_DEPTH: u32 = 32;
/// Far more than a record or a list of books needs
const MAX_FILE: u64 = 32 * 1024 * 1024;
const KOREADER: &str = "koreader";

/// A book on a Kindle that KOReader or Kashkol noted something about
#[derive(Debug, Clone, PartialEq)]
pub struct UsbBook {
    pub book: EReaderBook,
    pub koreader: Option<Sidecar>,
    pub kashkol: Option<KashkolRecord>,
}

/// A whole file and when it was changed; None if it is not there, or if it
/// changed while it was read. It is closed at once, so that the disk can be
/// ejected.
pub(crate) fn read(path: &Path) -> Option<(Vec<u8>, i64)> {
    let modified = |file: &File| file.metadata().ok()?.modified().ok();
    let file = File::open(path).ok()?;
    let before = modified(&file)?;
    let mut contents = Vec::new();
    (&file).take(MAX_FILE).read_to_end(&mut contents).ok()?;
    let same =
        modified(&file) == Some(before) && file.metadata().ok()?.len() == contents.len() as u64;
    let time = before.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    same.then_some((contents, time))
}

/// The partial MD5 that KOReader knows the file at `path` by
pub fn partial_md5_of(path: &Path) -> std::io::Result<String> {
    records::partial_md5(&mut File::open(path)?)
}

/// The files of books on the disk, as paths from where it begins
fn find_books(folder: &Path, under: &str, found: &mut BTreeSet<String>, depth: u32) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let (Some(name), Ok(kind)) = (
            entry.file_name().to_str().map(str::to_owned),
            entry.file_type(),
        ) else {
            continue;
        };
        if found.len() >= MAX_BOOKS || name.starts_with('.') {
            continue;
        }
        if kind.is_dir() {
            // The reading apps' own folders, and those of notes about books
            let own = name == KOREADER || name == "kashkol" || name.ends_with(".sdr");
            if !own && depth < MAX_DEPTH {
                find_books(&entry.path(), &format!("{under}{name}/"), found, depth + 1);
            }
        } else if records::is_book(&name) {
            found.insert(format!("{under}{name}"));
        }
    }
}

/// Whether the folder of the book at `path` has its name
fn is_listed(root: &Path, path: &str) -> bool {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    fs::read_dir(root.join(folder))
        .is_ok_and(|entries| entries.flatten().any(|entry| entry.file_name() == *name))
}

/// The record KOReader would open of the book at `path`
fn record(root: &Path, path: &str, by_hash: bool) -> Option<Record> {
    let md5 = if by_hash {
        partial_md5_of(&root.join(path)).ok()
    } else {
        None
    };
    let koreader = format!("{DISK}/{KOREADER}");
    let found = records::candidates(&format!("{DISK}/{path}"), &koreader, md5.as_deref())
        .iter()
        .map(|place| {
            let on_disk = root.join(place.strip_prefix(DISK)?.trim_start_matches('/'));
            let (contents, modified) = read(&on_disk)?;
            Some(Stored { contents, modified })
        })
        .collect();
    records::opened(found).ok().flatten()
}

/// What calibre and Kashkol's Mac app wrote about books sent over Wi-Fi, in the
/// folder above the book that has such a list
fn calibre_list_entry(
    root: &Path,
    path: &str,
    lists: &mut HashMap<String, Vec<serde_json::Value>>,
) -> Option<serde_json::Value> {
    let mut at = path.rfind('/');
    while let Some(end) = at {
        let (folder, rest) = (&path[..end], &path[end + 1..]);
        let list = lists.entry(folder.to_owned()).or_insert_with(|| {
            ["metadata.calibre", ".metadata.calibre"]
                .iter()
                .find_map(|name| read(&root.join(folder).join(name)))
                .and_then(|(contents, _)| serde_json::from_slice(&contents).ok())
                .unwrap_or_default()
        });
        let entry = list.iter().find(|b| b["lpath"].as_str() == Some(rest));
        if let Some(entry) = entry {
            return Some(entry.clone());
        }
        at = folder.rfind('/');
    }
    None
}

/// As calibre's list tells of it, else as its file is named
fn ereader_book(path: String, size: Option<u64>, entry: Option<&serde_json::Value>) -> EReaderBook {
    let text = |key: &str| Some(entry?[key].as_str()?.to_owned());
    let name = path.rsplit('/').next().unwrap_or(&path);
    EReaderBook {
        uuid: text("uuid"),
        title: text("title")
            .unwrap_or_else(|| name.rsplit_once('.').map_or(name, |n| n.0).to_owned()),
        authors: entry
            .and_then(|e| e["authors"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|a| a.as_str().map(str::to_owned))
            .collect(),
        size,
        path,
    }
}

/// The books at `paths` on the disk at `root`, as calibre's list or their files'
/// names tell of them. macOS lists files on a Kindle whose names have certain
/// Bengali letters, but cannot open them: those are known by name only.
pub fn books_on_disk(root: &Path, paths: Vec<String>) -> Vec<EReaderBook> {
    let mut lists = HashMap::new();
    paths
        .into_iter()
        .map(|path| {
            let size = fs::metadata(root.join(&path)).ok().map(|m| m.len());
            let entry = calibre_list_entry(root, &path, &mut lists);
            ereader_book(path, size, entry.as_ref())
        })
        .collect()
}

/// The books on the Kindle at `root` that KOReader or Kashkol noted something
/// about
pub fn read_kindle_disk(root: &Path) -> Vec<UsbBook> {
    let store = match Store::find(root) {
        Found::Unknown => return Vec::new(),
        Found::Nothing => None,
        Found::Store(store) => Some(store),
    };
    let mut paths: BTreeSet<String> = store.iter().flat_map(Store::books).collect();
    if root.join(KOREADER).is_dir() {
        find_books(root, "", &mut paths, 0);
    }
    let by_hash = root.join(KOREADER).join(records::BY_HASH).is_dir();
    let history = read(&root.join(KOREADER).join("history.lua"));
    let history = history
        .map(|(c, _)| kashkol::last_opened_times(&c))
        .unwrap_or_default();
    let mut lists = HashMap::new();
    let mut books = Vec::new();
    for path in paths {
        let size = fs::metadata(root.join(&path)).ok().map(|m| m.len());
        // One that macOS lists but cannot open has a copy of its record.
        if size.is_none()
            && !(store.as_ref().is_some_and(|s| s.has_copy(&path)) && is_listed(root, &path))
        {
            continue;
        }
        let koreader = record(root, &path, by_hash);
        let opened = history.get(&format!("{DISK}/{path}")).copied();
        let theirs = (opened, koreader.as_ref().map(|r| r.modified));
        let kashkol = store.as_ref().and_then(|s| s.book(&path, theirs));
        if koreader.is_none() && kashkol.is_none() {
            continue;
        }
        let entry = calibre_list_entry(root, &path, &mut lists);
        books.push(UsbBook {
            book: ereader_book(path, size, entry.as_ref()),
            koreader: koreader.map(|r| r.sidecar),
            kashkol,
        });
    }
    books
}
