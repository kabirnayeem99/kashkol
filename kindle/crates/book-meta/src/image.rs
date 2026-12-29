//! Tells what kind of image a cover candidate is, and whether crengine would accept it.

use std::ops::Range;

/// The kind of the cover's bytes, judged by their contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    Jpeg,
    Png,
    Gif,
    Webp,
    Svg,
}

impl ImageKind {
    pub fn mime_type(self) -> &'static str {
        match self {
            ImageKind::Jpeg => "image/jpeg",
            ImageKind::Png => "image/png",
            ImageKind::Gif => "image/gif",
            ImageKind::Webp => "image/webp",
            ImageKind::Svg => "image/svg+xml",
        }
    }
}

pub(crate) enum Verdict {
    Image(ImageKind),
    /// Recognised but broken: crengine looks for another cover.
    Broken,
    /// Not an image crengine knows. It still settles on it, and then shows no cover.
    Unknown,
}

pub(crate) fn inspect(data: &[u8]) -> Verdict {
    /// The GIF signature and logical screen descriptor.
    const GIF_HEADER_BYTES: usize = 13;
    const WEBP_FORM_TYPE: Range<usize> = 8..12;
    const WEBP_HEADER_BYTES: usize = 20;
    let kind = if data.starts_with(b"\x89PNG") {
        png_header_is_whole(data).then_some(ImageKind::Png)
    } else if data.starts_with(b"\xff\xd8") {
        jpeg_header_is_whole(data).then_some(ImageKind::Jpeg)
    } else if data.starts_with(b"GIF8") {
        (data.len() > GIF_HEADER_BYTES).then_some(ImageKind::Gif)
    } else if data.starts_with(b"RIFF") && data.get(WEBP_FORM_TYPE) == Some(b"WEBP") {
        (data.len() > WEBP_HEADER_BYTES).then_some(ImageKind::Webp)
    } else if starts_like_svg(data) {
        data.windows(b"<svg".len())
            .any(|tag| tag == b"<svg")
            .then_some(ImageKind::Svg)
    } else {
        return Verdict::Unknown;
    };
    kind.map_or(Verdict::Broken, Verdict::Image)
}

fn starts_like_svg(data: &[u8]) -> bool {
    [&b"<?xml"[..], b"<svg"].iter().any(|start| {
        data.get(..start.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(start))
    })
}

/// The chunks up to the first image data must be complete.
fn png_header_is_whole(data: &[u8]) -> bool {
    const IHDR_TYPE: Range<usize> = 12..16;
    const SIGNATURE_BYTES: usize = 8;
    /// The length and type that start a chunk.
    const CHUNK_HEADER_BYTES: usize = 8;
    const CHUNK_TYPE_AT: usize = 4;
    /// What a chunk has besides its data: length, type and CRC.
    const CHUNK_FRAME_BYTES: usize = 12;
    if data.get(IHDR_TYPE) != Some(b"IHDR") {
        return false;
    }
    let mut at = SIGNATURE_BYTES;
    while let Some(chunk) = data
        .get(at..)
        .and_then(|rest| rest.first_chunk::<CHUNK_HEADER_BYTES>())
    {
        if chunk[CHUNK_TYPE_AT..] == *b"IDAT" {
            return true;
        }
        let length = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize;
        at = at.saturating_add(length).saturating_add(CHUNK_FRAME_BYTES);
    }
    false
}

/// The marker segments up to the start of the scan must be complete and include a frame.
fn jpeg_header_is_whole(data: &[u8]) -> bool {
    // Marker codes of ITU-T T.81.
    const MARKER_PREFIX: u8 = 0xff;
    const TEM: u8 = 0x01;
    const RST0: u8 = 0xd0;
    const SOI: u8 = 0xd8;
    const EOI: u8 = 0xd9;
    const SOS: u8 = 0xda;
    const SOF0: u8 = 0xc0;
    const SOF15: u8 = 0xcf;
    const DHT: u8 = 0xc4;
    const JPG: u8 = 0xc8;
    const DAC: u8 = 0xcc;
    let mut at = 2;
    let mut has_frame = false;
    loop {
        // Like libjpeg, skip stray bytes until a marker.
        while data.get(at).is_some_and(|&byte| byte != MARKER_PREFIX) {
            at += 1;
        }
        while data.get(at) == Some(&MARKER_PREFIX) {
            at += 1;
        }
        let Some(&marker) = data.get(at) else {
            return false;
        };
        at += 1;
        match marker {
            0 | TEM | RST0..=SOI => continue,
            EOI => return false,
            SOS => return has_frame,
            SOF0..=SOF15 if !matches!(marker, DHT | JPG | DAC) => has_frame = true,
            _ => {}
        }
        let Some(&length) = data.get(at..).and_then(|rest| rest.first_chunk::<2>()) else {
            return false;
        };
        at += usize::from(u16::from_be_bytes(length)).max(2);
    }
}
