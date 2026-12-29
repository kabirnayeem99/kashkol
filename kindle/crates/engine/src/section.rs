//! A copy of an EPUB, in memory, in which every section but one is empty. The
//! engine reads and lays it out in a moment, and since no section is taken out,
//! places in it are places in the whole book. Nothing of the book is changed or
//! recompressed: the empty page is added after the book's files, and a new list
//! of files points the other sections at it.

use flate2::read::DeflateDecoder;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

/// The engine saves no layout of a smaller book, and lays it out quickly anyway
const MIN_BOOK: u64 = 64 << 10;
/// Larger books are not copied into memory
const MAX_BOOK: u64 = 64 << 20;
/// Larger lists of a book's files or sections are not unpacked
const MAX_LIST: usize = 4 << 20;
const EMPTY: &[u8] = b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title></title></head><body></body></html>";

// The records of a ZIP, as PKWARE's APPNOTE.TXT sets them out
const CENTRAL: &[u8] = b"PK\x01\x02";
const LOCAL: &[u8] = b"PK\x03\x04";
const END: &[u8] = b"PK\x05\x06";
const END_BYTES: usize = 22;
const END_COUNT_AT: usize = 10;
const END_LIST_AT: usize = 16;
/// The end record's comment is no longer than its two bytes can say
const MOST_COMMENT: usize = u16::MAX as usize;
/// The very large kind of ZIP says so with all bits set
const MANY_FILES: usize = u16::MAX as usize;
const FAR_LIST: usize = u32::MAX as usize;
const CENTRAL_BYTES: usize = 46;
const CENTRAL_METHOD_AT: usize = 10;
const CENTRAL_CRC_AT: usize = 16;
const CENTRAL_PACKED_AT: usize = 20;
const CENTRAL_UNPACKED_AT: usize = 24;
const CENTRAL_NAME_LENGTH_AT: usize = 28;
const CENTRAL_EXTRA_LENGTH_AT: usize = 30;
const CENTRAL_COMMENT_LENGTH_AT: usize = 32;
const CENTRAL_HEADER_AT: usize = 42;
const LOCAL_BYTES: usize = 30;
const LOCAL_NAME_LENGTH_AT: usize = 26;
const LOCAL_EXTRA_LENGTH_AT: usize = 28;
/// Version 2.0, what a reader needs for a file that is only stored
const VERSION_NEEDED: u8 = 20;
const STORED: usize = 0;
const DEFLATED: usize = 8;
/// The radix of a %xx in a link
const HEX: u32 = 16;

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    let b = b.get(at..at.checked_add(size_of::<u16>())?)?;
    Some(u16::from_le_bytes(b.try_into().ok()?).into())
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    let b = b.get(at..at.checked_add(size_of::<u32>())?)?;
    usize::try_from(u32::from_le_bytes(b.try_into().ok()?)).ok()
}

/// A file as the list at the end of the ZIP has it
struct ZipFile {
    /// Where its record is in the list, and how long that is
    record: usize,
    length: usize,
    method: usize,
    packed: usize,
    unpacked: usize,
    header: usize,
}

pub(crate) struct Book {
    bytes: Vec<u8>,
    list: usize,
    entries: Vec<(String, ZipFile)>,
    /// The entries of the sections, in reading order
    sections: Vec<usize>,
}

impl Book {
    /// None for anything but a plain EPUB with more than one section
    pub(crate) fn read(path: &Path) -> Option<Book> {
        let size = std::fs::metadata(path).ok()?.len();
        if !(MIN_BOOK..=MAX_BOOK).contains(&size) {
            return None;
        }
        Book::parse(std::fs::read(path).ok()?)
    }

    fn parse(bytes: Vec<u8>) -> Option<Book> {
        // The end record is followed only by a comment of up to 64 KiB
        let from = bytes.len().saturating_sub(END_BYTES + MOST_COMMENT);
        let end = (from..bytes.len().checked_sub(END_BYTES - 1)?)
            .rev()
            .find(|&i| bytes[i..].starts_with(END))?;
        let count = u16_at(&bytes, end + END_COUNT_AT)?;
        let list = u32_at(&bytes, end + END_LIST_AT)?;
        // The very large kind of ZIP is left to the engine
        if count == MANY_FILES || list == FAR_LIST {
            return None;
        }
        let mut entries = Vec::with_capacity(count);
        let mut at = list;
        for _ in 0..count {
            if !bytes.get(at..)?.starts_with(CENTRAL) {
                return None;
            }
            let name = u16_at(&bytes, at + CENTRAL_NAME_LENGTH_AT)?;
            let length = CENTRAL_BYTES
                + name
                + u16_at(&bytes, at + CENTRAL_EXTRA_LENGTH_AT)?
                + u16_at(&bytes, at + CENTRAL_COMMENT_LENGTH_AT)?;
            bytes.get(at..at + length)?;
            let entry = ZipFile {
                record: at,
                length,
                method: u16_at(&bytes, at + CENTRAL_METHOD_AT)?,
                packed: u32_at(&bytes, at + CENTRAL_PACKED_AT)?,
                unpacked: u32_at(&bytes, at + CENTRAL_UNPACKED_AT)?,
                header: u32_at(&bytes, at + CENTRAL_HEADER_AT)?,
            };
            let name =
                String::from_utf8_lossy(&bytes[at + CENTRAL_BYTES..at + CENTRAL_BYTES + name])
                    .into_owned();
            entries.push((name, entry));
            at += length;
        }
        let mut book = Book {
            bytes,
            list,
            entries,
            sections: Vec::new(),
        };
        book.sections = book.spine()?;
        (book.sections.len() > 1).then_some(book)
    }

    pub(crate) fn sections(&self) -> usize {
        self.sections.len()
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|(n, _)| n == name)
    }

    fn text(&self, name: &str) -> Option<String> {
        let entry = &self.entries[self.find(name)?].1;
        if entry.unpacked > MAX_LIST {
            return None;
        }
        let at = entry.header;
        if !self.bytes.get(at..)?.starts_with(LOCAL) {
            return None;
        }
        let data = at
            + LOCAL_BYTES
            + u16_at(&self.bytes, at + LOCAL_NAME_LENGTH_AT)?
            + u16_at(&self.bytes, at + LOCAL_EXTRA_LENGTH_AT)?;
        let data = self.bytes.get(data..data.checked_add(entry.packed)?)?;
        let mut out = Vec::new();
        match entry.method {
            STORED => out.extend_from_slice(data),
            DEFLATED => {
                DeflateDecoder::new(data)
                    .take(MAX_LIST as u64)
                    .read_to_end(&mut out)
                    .ok()?;
            }
            _ => return None,
        }
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    /// The sections' entries, counted as the engine counts them: the XHTML files
    /// of the spine that are in the book
    fn spine(&self) -> Option<Vec<usize>> {
        let container = self.text("META-INF/container.xml")?;
        let package = tags(&container)
            .find(|t| t.name == "rootfile")?
            .get("full-path")?;
        let text = self.text(&package)?;
        let folder = package.rfind('/').map_or("", |i| &package[..=i]);
        let mut files = HashMap::new();
        let mut order = Vec::new();
        for tag in tags(&text) {
            match tag.name {
                "item" if tag.get("media-type").as_deref() == Some("application/xhtml+xml") => {
                    if let (Some(id), Some(href)) = (tag.get("id"), tag.get("href")) {
                        files.insert(id, join(folder, &href));
                    }
                }
                "itemref" => order.extend(tag.get("idref")),
                _ => {}
            }
        }
        Some(
            order
                .iter()
                .filter_map(|id| self.find(files.get(id)?))
                .collect(),
        )
    }

    /// The book with only one section in it, counted from 0
    pub(crate) fn only(mut self, section: usize) -> Option<Vec<u8>> {
        let kept = *self.sections.get(section)?;
        let empty = self.list;
        // The old list is taken off the end, to write the new one there
        let old = self.bytes.split_off(self.list);
        let mut out = std::mem::take(&mut self.bytes);
        let size = u32::try_from(EMPTY.len()).ok()?.to_le_bytes();
        let mut crc = flate2::Crc::new();
        crc.update(EMPTY);
        let crc = crc.sum().to_le_bytes();
        out.extend_from_slice(LOCAL);
        out.extend_from_slice(&[VERSION_NEEDED, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&crc);
        out.extend_from_slice(&size);
        out.extend_from_slice(&size);
        out.extend_from_slice(&[1, 0, 0, 0, b'e']);
        out.extend_from_slice(EMPTY);
        let list = out.len();
        for (i, (_, entry)) in self.entries.iter().enumerate() {
            let at = out.len();
            let record = entry.record.checked_sub(self.list)?;
            out.extend_from_slice(old.get(record..record.checked_add(entry.length)?)?);
            if i != kept && self.sections.contains(&i) {
                let header = u32::try_from(empty).ok()?.to_le_bytes();
                let changed: [(usize, &[u8]); _] = [
                    (CENTRAL_METHOD_AT, &[0, 0]),
                    (CENTRAL_CRC_AT, &crc),
                    (CENTRAL_PACKED_AT, &size),
                    (CENTRAL_UNPACKED_AT, &size),
                    (CENTRAL_HEADER_AT, &header),
                ];
                for (field, value) in changed {
                    out[at + field..][..value.len()].copy_from_slice(value);
                }
            }
        }
        let length = u32::try_from(out.len() - list).ok()?.to_le_bytes();
        let count = u16::try_from(self.entries.len()).ok()?.to_le_bytes();
        out.extend_from_slice(END);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&count);
        out.extend_from_slice(&count);
        out.extend_from_slice(&length);
        out.extend_from_slice(&u32::try_from(list).ok()?.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        Some(out)
    }
}

/// An opening tag of an XML file
struct Tag<'a> {
    /// Without its namespace's prefix
    name: &'a str,
    attributes: &'a str,
}

impl Tag<'_> {
    fn get(&self, wanted: &str) -> Option<String> {
        let mut rest = self.attributes;
        loop {
            let (name, after) = rest.split_once('=')?;
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let (value, after) = after[1..].split_once(quote)?;
            if name.trim() == wanted {
                return Some(
                    value
                        .replace("&quot;", "\"")
                        .replace("&apos;", "'")
                        .replace("&lt;", "<")
                        .replace("&gt;", ">")
                        .replace("&amp;", "&"),
                );
            }
            rest = after;
        }
    }
}

/// The tags of a file, those in comments left out
fn tags(text: &str) -> impl Iterator<Item = Tag<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || loop {
        let (_, after) = rest.split_once('<')?;
        if let Some(comment) = after.strip_prefix("!--") {
            rest = comment.split_once("-->")?.1;
            continue;
        }
        let (tag, after) = after.split_once('>')?;
        rest = after;
        if tag.starts_with(['/', '?', '!']) {
            continue;
        }
        let tag = tag.trim_end_matches('/');
        let (name, attributes) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let name = name.rsplit_once(':').map_or(name, |(_, n)| n);
        return Some(Tag { name, attributes });
    })
}

/// The entry a link in the package file points at
fn join(folder: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or_default();
    let mut bytes = Vec::new();
    let mut rest = href.as_bytes();
    while let Some((&b, after)) = rest.split_first() {
        let escaped = (b == b'%')
            .then(|| std::str::from_utf8(after.get(..2)?).ok())
            .flatten()
            .and_then(|h| u8::from_str_radix(h, HEX).ok());
        rest = match escaped {
            Some(byte) => {
                bytes.push(byte);
                &after[2..]
            }
            None => {
                bytes.push(b);
                after
            }
        };
    }
    let mut parts: Vec<&str> = Vec::new();
    let full = format!("{folder}{}", String::from_utf8_lossy(&bytes));
    for part in full.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The number of the section a place is in, counted from 1
pub(crate) fn of_place(place: &str) -> Option<usize> {
    let rest = place.strip_prefix("/body")?;
    let rest = rest.strip_prefix("[1]").unwrap_or(rest);
    let rest = rest.strip_prefix("/DocFragment")?;
    match rest.strip_prefix('[') {
        Some(rest) => rest.split_once(']')?.0.parse().ok(),
        None => Some(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_places() {
        assert_eq!(join("OEBPS/", "../a%20b/c.xhtml#x"), "a b/c.xhtml");
        assert_eq!(of_place("/body/DocFragment[12]/body/p.0"), Some(12));
        assert_eq!(of_place("/body/DocFragment/body"), Some(1));
        assert_eq!(of_place("/body[1]/DocFragment[3]/body[1]/p[1].0"), Some(3));
        assert_eq!(of_place(""), None);
        let tag = tags("<!-- <a> --><opf:item id='x' href=\"a&amp;b\"/>")
            .next()
            .unwrap();
        assert_eq!(
            (tag.name, tag.get("href").unwrap().as_str()),
            ("item", "a&b")
        );
    }

    #[test]
    fn not_a_book() {
        assert!(Book::parse(Vec::new()).is_none());
        assert!(Book::parse(vec![0; 100]).is_none());
        let mut broken = vec![0; 8];
        broken.extend_from_slice(END);
        broken.extend_from_slice(&[0xAA; 18]);
        assert!(Book::parse(broken).is_none());
    }
}
