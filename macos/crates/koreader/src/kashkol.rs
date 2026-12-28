//! What the Kashkol app on a Kindle notes about books, which is only ever read.
//! It keeps it in its own folder, in KOReader's formats: one metadata file for
//! each book under `docsettings`, by the book's full path.

use crate::device::DeviceBook;
use crate::lua;
use crate::sidecar::{parse_sidecar, sidecar_path, ReadingState};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// From where the disk of the Kindle begins
pub(crate) const STORE: &str = "kashkol/data/store";
/// Where the Kindle itself sees its disk
const DISK: &str = "/mnt/us";
const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_BOOKS: usize = 20_000;

#[derive(Debug, Clone, PartialEq)]
pub struct KashkolBook {
    pub state: ReadingState,
    /// Read in Kashkol after KOReader, as far as the Kindle tells
    pub newer: bool,
    /// When Kashkol took over KOReader's data, Unix seconds
    pub imported: i64,
}

/// A book that Kashkol noted something about, on a Kindle that is a disk
#[derive(Debug, Clone, PartialEq)]
pub struct DiskBook {
    pub book: DeviceBook,
    pub koreader: Option<ReadingState>,
    pub kashkol: KashkolBook,
}

/// The data of Kashkol is of a version this knows
pub(crate) fn is_done(mark: &[u8]) -> bool {
    mark == b"version 1\n"
}

/// The Kindle has two names for its disk
pub(crate) fn canonical(path: &str) -> Cow<'_, str> {
    match path.strip_prefix("/mnt/base-us/") {
        Some(rest) => Cow::Owned(format!("{DISK}/{rest}")),
        None => Cow::Borrowed(path),
    }
}

/// When each book was last opened, from a `history.lua`
pub(crate) fn history(contents: &[u8]) -> HashMap<String, i64> {
    let mut ans = HashMap::new();
    let Ok(list) = lua::parse(&String::from_utf8_lossy(contents)) else {
        return ans;
    };
    for entry in list.list() {
        let (Some(file), Some(time)) = (entry.str("file"), entry.number("time")) else {
            continue;
        };
        let newest = ans.entry(canonical(file).into_owned()).or_insert(0);
        *newest = (time as i64).max(*newest);
    }
    ans
}

/// Whether Kashkol's was read after KOReader's: by the times the readers noted
/// where both did, else by when the files changed.
pub(crate) fn is_newer(kashkol: (Option<i64>, i64), koreader: (Option<i64>, Option<i64>)) -> bool {
    match (kashkol.0, koreader.0) {
        (Some(a), Some(b)) if a != b => a > b,
        _ => koreader.1.is_none_or(|other| kashkol.1 >= other),
    }
}

/// A whole file and when it was changed; None if it is not there, or if it
/// changed while it was read. It is closed at once, so that the disk can be
/// ejected.
fn read(path: &Path) -> Option<(Vec<u8>, i64)> {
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

fn state(path: &Path) -> Option<(ReadingState, i64)> {
    let (contents, time) = read(path)?;
    Some((parse_sidecar(&contents).ok()?, time))
}

/// The metadata files of the store, as the paths of their books from where the
/// disk begins
fn noted(folder: &Path, under: &str, found: &mut Vec<String>, depth: u32) {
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
        if found.len() >= MAX_BOOKS || !kind.is_dir() || depth > 32 {
            continue;
        }
        let Some(stem) = name.strip_suffix(".sdr") else {
            noted(&entry.path(), &format!("{under}{name}/"), found, depth + 1);
            continue;
        };
        let Ok(files) = fs::read_dir(entry.path()) else {
            continue;
        };
        found.extend(files.flatten().filter_map(|file| {
            let name = file.file_name();
            let ext = name
                .to_str()?
                .strip_prefix("metadata.")?
                .strip_suffix(".lua")?;
            Some(format!("{under}{stem}.{ext}"))
        }));
    }
}

/// What calibre and Kashkol's Mac app wrote about books sent over Wi-Fi, in the
/// folder above the book that has such a list
fn listed(
    root: &Path,
    path: &str,
    lists: &mut HashMap<String, Vec<serde_json::Value>>,
) -> Option<(String, serde_json::Value)> {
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
            return Some((rest.to_owned(), entry.clone()));
        }
        at = folder.rfind('/');
    }
    None
}

/// The books on the Kindle at `root` that Kashkol noted something about, with
/// what KOReader noted about the same. Nothing is written. What cannot be read
/// is left for another time.
pub fn read_disk(root: &Path) -> Vec<DiskBook> {
    let store = root.join(STORE);
    let Some((mark, imported)) = read(&store.join("done")) else {
        return Vec::new();
    };
    if !is_done(&mark) {
        return Vec::new();
    }
    let histories = |file: &str| read(&root.join(file)).map(|(c, _)| history(&c));
    let own_history = histories(&format!("{STORE}/history.lua")).unwrap_or_default();
    let other_history = histories("koreader/history.lua").unwrap_or_default();
    let mut paths = Vec::new();
    let docsettings = store.join("docsettings").join(DISK.trim_start_matches('/'));
    noted(&docsettings, "", &mut paths, 0);
    paths.sort();
    let mut lists = HashMap::new();
    let mut books = Vec::new();
    for path in paths {
        let Ok(size) = fs::metadata(root.join(&path)).map(|m| m.len()) else {
            continue;
        };
        let full = format!("{DISK}/{path}");
        let central = format!("docsettings{}", sidecar_path(&full));
        let Some((own, modified)) = state(&store.join(&central)) else {
            continue;
        };
        let other = state(&root.join("koreader").join(&central))
            .or_else(|| state(&root.join(sidecar_path(&path))));
        let newer = is_newer(
            (own_history.get(&full).copied(), modified),
            (
                other_history.get(&full).copied(),
                other.as_ref().map(|o| o.1),
            ),
        );
        let entry = listed(root, &path, &mut lists);
        let text = |key: &str| Some(entry.as_ref()?.1[key].as_str()?.to_owned());
        let name = path.rsplit('/').next().unwrap_or(&path);
        books.push(DiskBook {
            book: DeviceBook {
                uuid: text("uuid"),
                title: text("title")
                    .unwrap_or_else(|| name.rsplit_once('.').map_or(name, |n| n.0).to_owned()),
                authors: entry
                    .as_ref()
                    .and_then(|e| e.1["authors"].as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|a| a.as_str().map(str::to_owned))
                    .collect(),
                size: Some(size),
                path,
            },
            koreader: other.map(|o| o.0),
            kashkol: KashkolBook {
                state: own,
                newer,
                imported,
            },
        });
    }
    books
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_times_noted_count_before_those_of_the_files() {
        assert!(is_newer((Some(2), 0), (Some(1), Some(9))));
        assert!(!is_newer((Some(1), 9), (Some(2), Some(0))));
        assert!(is_newer((None, 5), (Some(2), Some(5))));
        assert!(!is_newer((Some(2), 4), (Some(2), Some(5))));
        assert!(is_newer((None, 0), (None, None)));
    }

    #[test]
    fn five_thousand_books() {
        let disk = std::env::temp_dir().join(format!("kashkol-many-{}", std::process::id()));
        let store = disk.join(STORE);
        for i in 0..5000 {
            let sdr = store.join(format!("docsettings/mnt/us/books/{i}.sdr"));
            fs::create_dir_all(&sdr).unwrap();
            fs::create_dir_all(disk.join("books")).unwrap();
            fs::write(disk.join(format!("books/{i}.epub")), "x").unwrap();
            fs::write(sdr.join("metadata.epub.lua"), "return {}").unwrap();
        }
        fs::write(store.join("done"), "version 1\n").unwrap();
        let books = read_disk(&disk);
        assert_eq!(books.len(), 5000);
        assert!(books
            .iter()
            .all(|b| b.kashkol.newer && b.koreader.is_none()));
        fs::remove_dir_all(&disk).unwrap();
    }
}
