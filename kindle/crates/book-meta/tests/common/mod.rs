//! Builds synthetic EPUBs in memory, including broken ones.

// Each test binary uses only some of these.
#![allow(dead_code)]

use miniz_oxide::deflate::compress_to_vec;

pub const STORED: u16 = 0;
pub const DEFLATED: u16 = 8;

pub struct Entry {
    pub name: Vec<u8>,
    pub data: Vec<u8>,
    pub method: u16,
    pub flags: u16,
    /// Lie about the unpacked size.
    pub declared_size: Option<u32>,
}

pub fn entry(name: impl AsRef<[u8]>, data: impl AsRef<[u8]>) -> Entry {
    Entry {
        name: name.as_ref().to_vec(),
        data: data.as_ref().to_vec(),
        method: DEFLATED,
        flags: 0,
        declared_size: None,
    }
}

pub fn zip(entries: &[Entry]) -> Vec<u8> {
    build(entries, false)
}

/// The same ZIP with every size and offset moved into ZIP64 records.
pub fn zip64(entries: &[Entry]) -> Vec<u8> {
    build(entries, true)
}

fn build(entries: &[Entry], wide: bool) -> Vec<u8> {
    let mut file = Vec::new();
    let mut directory = Vec::new();
    for entry in entries {
        let offset = file.len() as u32;
        let packed = if entry.method == DEFLATED {
            compress_to_vec(&entry.data, 6)
        } else {
            entry.data.clone()
        };
        let size = entry.declared_size.unwrap_or(entry.data.len() as u32);
        let mut common = Vec::new();
        put16(&mut common, &[20, entry.flags, entry.method, 0, 0]);
        put32(&mut common, &[crc32(&entry.data)]);

        put32(&mut file, &[0x0403_4b50]);
        file.extend(&common);
        put32(&mut file, &[packed.len() as u32, size]);
        put16(&mut file, &[entry.name.len() as u16, 0]);
        file.extend(&entry.name);
        file.extend(&packed);

        put32(&mut directory, &[0x0201_4b50]);
        put16(&mut directory, &[20]);
        directory.extend(&common);
        let (packed_field, size_field, offset_field) = if wide {
            (u32::MAX, u32::MAX, u32::MAX)
        } else {
            (packed.len() as u32, size, offset)
        };
        put32(&mut directory, &[packed_field, size_field]);
        let extra = if wide { 28 } else { 0 };
        put16(&mut directory, &[entry.name.len() as u16, extra, 0, 0, 0]);
        put32(&mut directory, &[0, offset_field]);
        directory.extend(&entry.name);
        if wide {
            put16(&mut directory, &[1, 24]);
            for value in [u64::from(size), packed.len() as u64, u64::from(offset)] {
                directory.extend(value.to_le_bytes());
            }
        }
    }
    let offset = file.len() as u64;
    let size = directory.len() as u64;
    let count = entries.len() as u64;
    file.extend(&directory);
    if wide {
        let record = file.len() as u64;
        put32(&mut file, &[0x0606_4b50]);
        file.extend(44u64.to_le_bytes());
        put16(&mut file, &[45, 45]);
        put32(&mut file, &[0, 0]);
        for value in [count, count, size, offset] {
            file.extend(value.to_le_bytes());
        }
        put32(&mut file, &[0x0706_4b50, 0]);
        file.extend(record.to_le_bytes());
        put32(&mut file, &[1]);
        end_record(&mut file, u16::MAX, u32::MAX, u32::MAX);
    } else {
        end_record(&mut file, count as u16, size as u32, offset as u32);
    }
    file
}

pub fn end_record(file: &mut Vec<u8>, count: u16, size: u32, offset: u32) {
    put32(file, &[0x0605_4b50]);
    put16(file, &[0, 0, count, count]);
    put32(file, &[size, offset]);
    put16(file, &[0]);
}

fn put16(out: &mut Vec<u8>, values: &[u16]) {
    out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}

fn put32(out: &mut Vec<u8>, values: &[u32]) {
    out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}

pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

pub fn container(opf: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="{opf}" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#
    )
}

pub fn opf(version: &str, metadata: &str, manifest: &str, spine: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="{version}">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">{metadata}</metadata>
  <manifest>{manifest}</manifest>
  <spine>{spine}</spine>
</package>"#
    )
}

/// The smallest JPEG header that passes for a picture; `tag` tells covers apart.
pub fn jpeg(tag: u8) -> Vec<u8> {
    vec![
        0xff, 0xd8, // start of image
        0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0, // frame
        0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0,   // scan
        tag, // data
        0xff, 0xd9,
    ]
}

/// The parts of a small book, with the given OPF at `OPS/book.opf`.
pub fn parts(opf: &str, others: Vec<Entry>) -> Vec<Entry> {
    let mut entries = vec![
        Entry {
            method: STORED,
            ..entry("mimetype", "application/epub+zip")
        },
        entry("META-INF/container.xml", container("OPS/book.opf")),
        entry("OPS/book.opf", opf),
    ];
    entries.extend(others);
    entries
}

pub fn simple_opf() -> String {
    opf(
        "2.0",
        r#"<dc:title>A Made-up Title</dc:title><dc:creator>A. Writer</dc:creator>
           <meta name="cover" content="c"/>"#,
        r#"<item id="c" href="cover.jpg" media-type="image/jpeg"/>"#,
        "",
    )
}

pub fn simple_book() -> Vec<u8> {
    zip(&parts(&simple_opf(), vec![entry("OPS/cover.jpg", jpeg(1))]))
}
