//! What an e-reader's folders hold: where KOReader is, the books, and the files to back up.

use crate::device::EReaderBook;
use crate::link::KoreaderFile;
use serde_json::Value;
use std::collections::HashMap;

/// In `/mnt/us`, the slash that follows it is the third
const SLASHES_BEFORE_DISK_END: usize = 2;

/// Where KOReader is on the e-readers that have its SSH server, and where books
/// are if its settings do not say
pub(crate) const PLACES: [(&str, &str, &[&str]); 3] = [
    (
        "Kindle",
        "/mnt/us/koreader",
        &["/mnt/us/books", "/mnt/us/documents"],
    ),
    ("Kobo", "/mnt/onboard/.adds/koreader", &["/mnt/onboard"]),
    (
        "PocketBook",
        "/mnt/ext1/applications/koreader",
        &["/mnt/ext1/Books", "/mnt/ext1"],
    ),
];

/// What KOReader keeps about its owner, in its own folder
pub(crate) const KEPT: &str =
    "settings.reader.lua defaults.custom.lua defaults.persistent.lua history.lua \
                    settings docsettings hashdocsettings history styletweaks patches";

/// Where the disk that a computer sees by USB begins, such as `/mnt/us`
pub(crate) fn disk_of(koreader: &str) -> &str {
    koreader
        .match_indices('/')
        .nth(SLASHES_BEFORE_DISK_END)
        .map_or(koreader, |(end, _)| &koreader[..end])
}

/// The books in what `find` and `ls` say of the folder for books, with what
/// calibre and Kashkol wrote about them
pub(crate) fn listed_books(list: &[u8], known: &HashMap<String, Value>) -> Vec<EReaderBook> {
    let mut books = Vec::new();
    // A name that is not text cannot be one that came from here
    for line in list
        .split(|b| *b == b'\n')
        .filter_map(|l| std::str::from_utf8(l).ok())
    {
        let Some((size, path)) = line.split_once(" ./") else {
            continue;
        };
        let name = path.rsplit('/').next().unwrap_or(path);
        let entry = known.get(path);
        let text = |key: &str| Some(entry?.get(key)?.as_str()?.to_owned());
        books.push(EReaderBook {
            uuid: text("uuid"),
            title: text("title")
                .unwrap_or_else(|| name.rsplit_once('.').map_or(name, |(n, _)| n).to_owned()),
            authors: entry
                .and_then(|e| e.get("authors")?.as_array())
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect(),
            size: size.trim().parse().ok(),
            path: path.to_owned(),
        });
    }
    books.sort_by_key(|b| b.title.to_lowercase());
    books
}

/// The files that `find` named, each with its place from where the disk begins
pub(crate) fn files_listed(found: &[u8], disk: &str) -> Vec<KoreaderFile> {
    let mut files: Vec<KoreaderFile> = found
        .split(|b| *b == b'\n')
        .filter_map(|line| std::str::from_utf8(line).ok())
        .filter_map(|path| {
            // `find` keeps the / that its folder ended with
            let place = path.strip_prefix(disk)?.trim_start_matches('/');
            Some(KoreaderFile {
                path: path.to_owned(),
                place: place.to_owned(),
            })
        })
        .collect();
    files.sort_by(|a, b| a.place.cmp(&b.place));
    // Kashkol's metadata files are found both ways
    files.dedup_by(|a, b| a.place == b.place);
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disks() {
        for (disk, (_, koreader, _)) in ["/mnt/us", "/mnt/onboard", "/mnt/ext1"].iter().zip(PLACES)
        {
            assert_eq!(disk_of(koreader), *disk);
        }
    }
}
