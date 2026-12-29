//! The folder of kept covers: how a preview is written in a file, how the files
//! are named and which go when there are too many.

use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use replace_file::{Leftover, Safety};

use super::BookPreview;
use crate::file_details::TitleAndAuthors;
use crate::picture::{self, GREY_STEP};

/// The most the cover cache holds; the oldest entries go first.
pub(super) const CACHE_BYTES: u64 = 48 << 20;
const MAGIC: &[u8; 4] = b"KKC1";
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;
/// A file's size and time
const STAMP_BYTES: usize = 2 * size_of::<u64>();
/// A key is a hash in hex
const KEY_HEX_DIGITS: usize = 2 * size_of::<u64>();
/// Two pixels of a kept cover share a byte
const NIBBLE: u32 = 4;
const HIGH_NIBBLE: u8 = 0xf0;
const LOW_NIBBLE: u8 = 0x0f;
/// The cache is looked through after this many new covers, and then cut to
/// three quarters of what it may hold, so that it is not soon again
pub(super) const PRUNE_EVERY: u32 = 100;
const KEPT: (u64, u64) = (3, 4);

/// FNV-1a.
pub(crate) fn hash(parts: &[&[u8]]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for part in parts {
        for &byte in part.iter().chain(&[0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
        }
    }
    hash
}

pub(super) fn stamp(path: Option<&Path>) -> [u8; STAMP_BYTES] {
    let mut stamp = [0; STAMP_BYTES];
    if let Some(meta) = path.and_then(|p| fs::metadata(p).ok()) {
        stamp[..size_of::<u64>()].copy_from_slice(&meta.size().to_le_bytes());
        stamp[size_of::<u64>()..].copy_from_slice(&meta.mtime().to_le_bytes());
    }
    stamp
}

pub(super) fn encode(preview: &BookPreview, (width, height): (usize, usize)) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    for text in [&preview.titles.title, &preview.titles.authors] {
        out.extend_from_slice(&(text.len() as u16).to_le_bytes());
        out.extend_from_slice(text.as_bytes());
    }
    let (w, h) = if preview.cover.is_some() {
        (width, height)
    } else {
        (0, 0)
    };
    out.extend_from_slice(&(w as u16).to_le_bytes());
    out.extend_from_slice(&(h as u16).to_le_bytes());
    if let Some(pixels) = &preview.cover {
        // Two of the 16 greys to a byte.
        out.extend(
            pixels
                .chunks(2)
                .map(|p| (p[0] & HIGH_NIBBLE) | (p.get(1).copied().unwrap_or(0) >> NIBBLE)),
        );
    }
    out
}

pub(super) fn parse(mut data: &[u8], size: (usize, usize)) -> Option<BookPreview> {
    fn take<'a>(data: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        let (head, tail) = data.split_at_checked(n)?;
        *data = tail;
        Some(head)
    }
    fn number(data: &mut &[u8]) -> Option<usize> {
        let b = take(data, size_of::<u16>())?;
        Some(usize::from(u16::from_le_bytes([b[0], b[1]])))
    }
    if take(&mut data, MAGIC.len())? != MAGIC {
        return None;
    }
    let mut texts = [String::new(), String::new()];
    for text in &mut texts {
        let length = number(&mut data)?;
        *text = String::from_utf8(take(&mut data, length)?.to_vec()).ok()?;
    }
    let found = (number(&mut data)?, number(&mut data)?);
    let cover = if found == (0, 0) {
        None
    } else {
        if found != size || data.len() != (size.0 * size.1).div_ceil(2) {
            return None;
        }
        let mut pixels: Vec<u8> = data
            .iter()
            .flat_map(|&b| [b >> NIBBLE, b & LOW_NIBBLE].map(|half| half * GREY_STEP as u8))
            .collect();
        pixels.truncate(size.0 * size.1);
        Some(pixels)
    };
    let [title, authors] = texts;
    Some(BookPreview {
        titles: TitleAndAuthors { title, authors },
        cover,
    })
}

/// Whether a file in the cache is one this program made.
fn ours(name: &[u8]) -> bool {
    name.split_at_checked(KEY_HEX_DIGITS)
        .is_some_and(|(key, end)| {
            key.iter().all(u8::is_ascii_hexdigit) && matches!(end, b".kkc" | b".tmp")
        })
}

/// Removes the oldest cache files until they take at most `limit` bytes.
pub(super) fn prune(folder: &Path, limit: u64) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter(|e| ours(e.file_name().as_bytes()))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= limit {
        return;
    }
    files.sort();
    for (_, length, path) in files {
        if total <= limit * KEPT.0 / KEPT.1 {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= length;
        }
    }
}

/// Writes `data` as `file`, leaving no half file.
pub(super) fn replace(file: &Path, data: &[u8]) -> io::Result<()> {
    let temporary = file.with_extension("tmp");
    replace_file::replace(file, &temporary, Safety::Cache, Leftover::Removed, data)
}

/// Where a cover sent by calibre for `book` is kept.
pub(super) fn received_file(cache: &Path, book: &Path) -> PathBuf {
    let key = hash(&[book.as_os_str().as_bytes()]);
    cache.join(format!("{key:016x}.cal"))
}

/// Keeps the cover calibre sent for `book`; too large a one is left out.
pub fn keep_cover(cache: &Path, book: &Path, jpeg: &[u8]) {
    if jpeg.len() as u64 <= picture::MAX_FILE_BYTES {
        // Without it the book only shows a drawn cover.
        let _ = fs::create_dir_all(cache).and_then(|()| replace(&received_file(cache, book), jpeg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cache_entry_comes_back_and_a_damaged_one_does_not() {
        let preview = BookPreview {
            titles: TitleAndAuthors {
                title: "উপন্যাস".into(),
                authors: "A".into(),
            },
            cover: Some(vec![0, 17, 255, 34, 51, 68]),
        };
        let data = encode(&preview, (2, 3));
        let back = parse(&data, (2, 3)).unwrap();
        assert_eq!((back.titles, back.cover), (preview.titles, preview.cover));
        for end in 0..data.len() {
            assert!(parse(&data[..end], (2, 3)).is_none(), "{end}");
        }
        assert!(parse(&data, (3, 2)).is_none());
    }

    #[test]
    fn the_cache_is_bounded() {
        let folder = std::env::temp_dir().join(format!("kashkol-prune-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for i in 0..10 {
            fs::write(folder.join(format!("{i:016x}.kkc")), [0; 100]).unwrap();
        }
        fs::write(folder.join("mine.kkc"), [0; 100]).unwrap();
        fs::write(folder.join("keep.txt"), [0; 100]).unwrap();
        prune(&folder, 500);
        let left = fs::read_dir(&folder).unwrap().count();
        // Three of ours, and the two that are not.
        assert_eq!(left, 5);
        prune(&folder, 0);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        fs::remove_dir_all(&folder).unwrap();
    }
}
