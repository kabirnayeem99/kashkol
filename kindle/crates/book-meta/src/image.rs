//! Tells what kind of image a cover candidate is, and whether crengine would accept it.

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
    let kind = if data.starts_with(b"\x89PNG") {
        png_header_is_whole(data).then_some(ImageKind::Png)
    } else if data.starts_with(b"\xff\xd8") {
        jpeg_header_is_whole(data).then_some(ImageKind::Jpeg)
    } else if data.starts_with(b"GIF8") {
        (data.len() > 13).then_some(ImageKind::Gif)
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        (data.len() > 20).then_some(ImageKind::Webp)
    } else if starts_like_svg(data) {
        data.windows(4)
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
    if data.get(12..16) != Some(b"IHDR") {
        return false;
    }
    let mut at = 8;
    while let Some(chunk) = data.get(at..).and_then(|rest| rest.first_chunk::<8>()) {
        if chunk[4..] == *b"IDAT" {
            return true;
        }
        let length = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize;
        at = at.saturating_add(length).saturating_add(12);
    }
    false
}

/// The marker segments up to the start of the scan must be complete and include a frame.
fn jpeg_header_is_whole(data: &[u8]) -> bool {
    let mut at = 2;
    let mut has_frame = false;
    loop {
        // Like libjpeg, skip stray bytes until a marker.
        while data.get(at).is_some_and(|&byte| byte != 0xff) {
            at += 1;
        }
        while data.get(at) == Some(&0xff) {
            at += 1;
        }
        let Some(&marker) = data.get(at) else {
            return false;
        };
        at += 1;
        match marker {
            0x00 | 0x01 | 0xd0..=0xd8 => continue,
            0xd9 => return false,
            0xda => return has_frame,
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => has_frame = true,
            _ => {}
        }
        let Some(&length) = data.get(at..).and_then(|rest| rest.first_chunk::<2>()) else {
            return false;
        };
        at += usize::from(u16::from_be_bytes(length)).max(2);
    }
}
