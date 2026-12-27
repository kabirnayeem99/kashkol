//! Broken, hostile and unlucky files must give an error, never a panic.

mod common;

use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use book_meta::{MAX_COVER_BYTES, MAX_ENTRIES, MAX_XML_BYTES, NotSure, read, read_file};
use common::*;

fn open(data: Vec<u8>) -> Result<book_meta::Book, NotSure> {
    read(Cursor::new(data), "book.epub")
}

fn why(entries: &[Entry]) -> NotSure {
    open(zip(entries)).expect_err("should not be sure")
}

#[test]
fn rejects_what_is_not_an_epub() {
    let apple_double = b"\x00\x05\x16\x07\x00\x02\x00\x00Mac OS X        ".to_vec();
    for data in [Vec::new(), b"PK".to_vec(), apple_double, vec![0; 100_000]] {
        assert_eq!(open(data).unwrap_err(), NotSure::NotEpub);
    }
    let mut prefixed = vec![b' '; 100];
    prefixed.extend(simple_book());
    assert_eq!(open(prefixed).unwrap_err(), NotSure::NotEpub);

    let mut entries = parts(&simple_opf(), vec![]);
    entries[0] = entry("mimetype", "application/zip");
    assert_eq!(why(&entries), NotSure::NotEpub);
    entries.remove(0);
    assert_eq!(why(&entries), NotSure::NotEpub);
}

#[test]
fn accepts_a_mimetype_with_a_line_break() {
    let mut entries = parts(&simple_opf(), vec![]);
    entries[0] = entry("mimetype", "application/epub+zip\r\n");
    assert!(open(zip(&entries)).is_ok());
}

#[test]
fn needs_a_container_and_an_opf() {
    let mut entries = parts(&simple_opf(), vec![]);
    entries.remove(1);
    assert_eq!(why(&entries), NotSure::Damaged("no container.xml"));
    let mut entries = parts(&simple_opf(), vec![]);
    entries.remove(2);
    assert_eq!(why(&entries), NotSure::Damaged("no OPF file"));
}

#[test]
fn every_truncation_is_an_error() {
    let whole = simple_book();
    for length in 0..whole.len() {
        assert!(open(whole[..length].to_vec()).is_err(), "length {length}");
    }
}

#[test]
fn zeroed_blocks_and_flipped_bytes_never_panic() {
    let whole = zip64(&parts(&simple_opf(), vec![entry("OPS/cover.jpg", jpeg(1))]));
    let good = open(whole.clone()).expect("readable");
    for size in [1, 4, 64, 512] {
        for at in 0..whole.len() {
            let mut damaged = whole.clone();
            let end = (at + size).min(damaged.len());
            damaged[at..end].fill(0);
            // Damage must be noticed, unless it only touched fields that are not used.
            // A damaged size can read as a cover that is too large.
            if let Ok(book) = open(damaged)
                && !book.cover_refused
            {
                assert_eq!(book, good, "{size} zeros at {at}");
            }
        }
    }
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let plain = simple_book();
    for _ in 0..20_000 {
        let mut damaged = plain.clone();
        for _ in 0..4 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let at = state as usize % damaged.len();
            damaged[at] = (state >> 32) as u8;
        }
        _ = open(damaged);
    }
}

#[test]
fn survives_malformed_markup() {
    let pieces = [
        "<", ">", "/", "?", "!", "--", "[CDATA[", "]]>", "\"", "'", "=", "&", "#", "x", ";", " ",
        "a", ":", "package", "metadata", "title", "html", "body", "img", "svg", "é",
    ];
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    for _ in 0..3000 {
        let mut text = String::from(r#"<?xml version="1.0" encoding="utf-8"?><package>"#);
        for _ in 0..60 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            text.push_str(pieces[state as usize % pieces.len()]);
        }
        _ = open(zip(&parts(&text, vec![])));
        let spine = "\n<itemref idref=\"p\"/>\n";
        let manifest = r#"<item id="p" href="p.xhtml"/>"#;
        let page = text.replace("<package>", "<html><body>");
        let book = parts(
            &opf("3.0", "", manifest, spine),
            vec![entry("OPS/p.xhtml", page)],
        );
        _ = open(zip(&book));
    }
}

#[test]
fn stops_zip_bombs_and_wrong_sizes() {
    let book = |data: Vec<u8>, declared: Option<u32>| {
        let mut image = entry("OPS/cover.jpg", data);
        image.declared_size = declared;
        parts(&simple_opf(), vec![image])
    };
    // Too large by its own word: no cover, and the rest of the book is read.
    let over = vec![0; MAX_COVER_BYTES as usize + 1];
    for (data, declared) in [(over.clone(), None), (jpeg(1), Some(u32::MAX - 1))] {
        let found = open(zip(&book(data, declared))).expect("the book stands");
        assert!(found.cover.is_none() && found.cover_refused);
        assert!(found.title.is_some());
    }
    let mut exact = jpeg(1);
    exact.resize(MAX_COVER_BYTES as usize, 0);
    let found = open(zip(&book(exact, None))).expect("readable");
    assert!(found.cover.is_some() && !found.cover_refused);
    // A false size is noticed while unpacking, which stops there.
    for data in [vec![0; MAX_COVER_BYTES as usize + 1], vec![0; 1 << 20]] {
        assert_eq!(
            why(&book(data, Some(1000))),
            NotSure::Damaged("entry is larger than declared")
        );
    }
    assert_eq!(
        why(&book(vec![0; 10], Some(1000))),
        NotSure::Damaged("entry has the wrong size")
    );

    let mut entries = parts(&simple_opf(), vec![]);
    entries[2] = entry("OPS/book.opf", vec![b' '; MAX_XML_BYTES as usize + 1]);
    assert_eq!(why(&entries), NotSure::TooLarge("OPF"));
}

#[test]
fn limits_entries_depth_and_nodes() {
    let many: Vec<Entry> = (0..MAX_ENTRIES).map(|n| entry(n.to_string(), "")).collect();
    assert_eq!(
        why(&parts(&simple_opf(), many)),
        NotSure::TooLarge("entry count")
    );
    let deep = opf("2.0", &"<a>".repeat(100), "", "");
    assert_eq!(why(&parts(&deep, vec![])), NotSure::TooLarge("XML depth"));
    let wide = opf("2.0", &"<a/>".repeat(70_000), "", "");
    assert_eq!(
        why(&parts(&wide, vec![])),
        NotSure::TooLarge("XML node count")
    );
}

#[test]
fn reports_encryption_and_unknown_methods() {
    let mut image = entry("OPS/cover.jpg", jpeg(1));
    image.method = 12;
    assert_eq!(
        why(&parts(&simple_opf(), vec![image])),
        NotSure::Unsupported("compression method")
    );
    let mut image = entry("OPS/cover.jpg", jpeg(1));
    image.flags = 1;
    assert_eq!(why(&parts(&simple_opf(), vec![image])), NotSure::Encrypted);

    let encryption = |algorithm: &str| {
        let xml = format!(
            r#"<encryption><EncryptedData><EncryptionMethod Algorithm="{algorithm}"/>
<CipherData><CipherReference URI="OPS/font.otf"/></CipherData></EncryptedData></encryption>"#
        );
        open(zip(&parts(
            &simple_opf(),
            vec![entry("META-INF/encryption.xml", xml)],
        )))
    };
    assert!(encryption("http://www.idpf.org/2008/embedding").is_ok());
    assert_eq!(
        encryption("http://www.w3.org/2001/04/xmlenc#aes128-cbc").unwrap_err(),
        NotSure::Drm
    );
}

#[test]
fn does_not_guess_at_old_code_page_names() {
    let manifest = r#"<item id="c" href="é.jpg"/>"#;
    let opf = opf("2.0", r#"<meta name="cover" content="c"/>"#, manifest, "");
    let entries = parts(&opf, vec![entry(b"OPS/\x82.jpg", jpeg(1))]);
    assert_eq!(
        why(&entries),
        NotSure::Unsupported("file names that are not UTF-8")
    );
    // Such a name elsewhere in the ZIP does not matter.
    let entries = parts(&simple_opf(), vec![entry(b"\x82.txt", "")]);
    assert!(open(zip(&entries)).is_ok());
}

#[test]
fn reads_zip64() {
    let entries = parts(&simple_opf(), vec![entry("OPS/cover.jpg", jpeg(1))]);
    assert_eq!(open(zip64(&entries)), open(zip(&entries)));
    assert!(open(zip64(&entries)).expect("readable").cover.is_some());
}

/// Pieces of a file at given offsets, with zeros between them, so that a huge file needs
/// no memory or disk.
struct Sparse {
    pieces: Vec<(u64, Vec<u8>)>,
    length: u64,
    position: u64,
}

impl Read for Sparse {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let count = (self.length.saturating_sub(self.position)).min(out.len() as u64) as usize;
        out[..count].fill(0);
        for (start, data) in &self.pieces {
            for (at, byte) in out[..count].iter_mut().enumerate() {
                let found = (self.position + at as u64)
                    .checked_sub(*start)
                    .and_then(|i| data.get(usize::try_from(i).ok()?));
                if let Some(&found) = found {
                    *byte = found;
                }
            }
        }
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for Sparse {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.position = match to {
            SeekFrom::Start(at) => at,
            SeekFrom::End(by) => self.length.saturating_add_signed(by),
            SeekFrom::Current(by) => self.position.saturating_add_signed(by),
        };
        Ok(self.position)
    }
}

#[test]
fn reaches_past_four_gigabytes() {
    // A ZIP64 book whose directory and end records sit after a 5 GB gap.
    let entries = parts(&simple_opf(), vec![entry("OPS/cover.jpg", jpeg(9))]);
    let small = zip64(&entries);
    let find = |signature: &[u8]| small.windows(4).position(|w| w == signature).unwrap();
    let directory = find(b"PK\x01\x02");
    let gap = 5 << 30;
    let mut tail = small[directory..].to_vec();
    // Move the recorded offsets of the directory and of the ZIP64 end record.
    let record = tail.windows(4).position(|w| w == b"PK\x06\x06").unwrap();
    let locator = tail.windows(4).position(|w| w == b"PK\x06\x07").unwrap();
    for at in [record + 48, locator + 8] {
        let old = u64::from_le_bytes(tail[at..at + 8].try_into().unwrap());
        tail[at..at + 8].copy_from_slice(&(old + gap).to_le_bytes());
    }
    let start = directory as u64 + gap;
    let source = Sparse {
        length: start + tail.len() as u64,
        pieces: vec![(0, small[..directory].to_vec()), (start, tail)],
        position: 0,
    };
    let book = read(source, "a.epub").expect("readable");
    assert!(book.cover.is_some());
}

/// A file that misbehaves after a number of reads.
struct Unreliable {
    data: Cursor<Vec<u8>>,
    reads_left: usize,
    fault: Fault,
    interrupt_next: bool,
}

#[derive(Clone, Copy)]
enum Fault {
    Error,
    Shrink,
    Interrupted,
}

impl Read for Unreliable {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match self.fault {
            Fault::Interrupted => {
                self.interrupt_next = !self.interrupt_next;
                if self.interrupt_next {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                // And hand out very little at a time.
                let few = out.len().min(3);
                return self.data.read(&mut out[..few]);
            }
            _ if self.reads_left > 0 => self.reads_left -= 1,
            Fault::Error => return Err(io::Error::other("card removed")),
            Fault::Shrink => return Ok(0),
        }
        self.data.read(out)
    }
}

impl Seek for Unreliable {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.data.seek(to)
    }
}

#[test]
fn survives_io_trouble() {
    let good = open(simple_book()).expect("readable");
    let run = |fault, reads_left| {
        let source = Unreliable {
            data: Cursor::new(simple_book()),
            reads_left,
            fault,
            interrupt_next: false,
        };
        read(source, "book.epub")
    };
    assert_eq!(run(Fault::Interrupted, 0).as_ref(), Ok(&good));
    for reads in 0..40 {
        match run(Fault::Error, reads) {
            Ok(book) => assert_eq!(book, good),
            Err(why) => assert_eq!(why, NotSure::Io(io::ErrorKind::Other)),
        }
        match run(Fault::Shrink, reads) {
            Ok(book) => assert_eq!(book, good),
            Err(why) => assert_eq!(why, NotSure::Damaged("the file ends early")),
        }
    }
}

#[test]
fn reports_a_vanished_file() {
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-such-book.epub");
    assert_eq!(
        read_file(&missing).unwrap_err(),
        NotSure::Io(io::ErrorKind::NotFound)
    );
    assert_eq!(
        read_file(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap_err(),
        NotSure::NotEpub
    );
}
