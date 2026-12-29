//! What the tests share. Not every test file uses all of it.
#![allow(dead_code)]

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use kashkol::canvas::Canvas;
use kashkol::device::desktop::write_png;

pub fn fonts_folder() -> PathBuf {
    std::env::var_os("KASHKOL_FONTS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts"),
        PathBuf::from,
    )
}

pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |c, _| {
            (c >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(c & 1))
        })
    })
}

/// A ZIP of stored entries.
pub fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, data) in entries {
        let offset = out.len() as u32;
        // Sizes and checksum, shared by both headers.
        // Version, flags, method, time and date.
        let mut common = vec![0; 10];
        common[..2].copy_from_slice(&20u16.to_le_bytes());
        common.extend(crc32(data).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(*data);
        directory.extend(b"PK\x01\x02");
        directory.extend(20u16.to_le_bytes());
        directory.extend(&common);
        directory.extend([0; 10]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let (at, length) = (out.len() as u32, directory.len() as u32);
    out.extend(directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend(length.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// Compares the canvas with `golden/NAME.png`; `KASHKOL_BLESS=1` rewrites it.
pub fn golden(name: &str, canvas: &Canvas) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("KASHKOL_BLESS").is_some() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_png(&path, canvas).unwrap();
        return;
    }
    let mut reader = png::Decoder::new(BufReader::new(File::open(&path).expect("no golden")))
        .read_info()
        .unwrap();
    let mut wanted = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut wanted).unwrap();
    let different = wanted
        .iter()
        .zip(&canvas.pixels)
        .filter(|(a, b)| a != b)
        .count();
    if wanted != canvas.pixels {
        let actual = std::env::temp_dir().join(format!("kashkol-{name}-actual.png"));
        write_png(&actual, canvas).unwrap();
        panic!(
            "{name}: {different} pixels differ, see {}",
            actual.display()
        );
    }
}
