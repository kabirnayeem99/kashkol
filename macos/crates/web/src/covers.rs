//! Covers, small ones made on the way and kept in memory only

use crate::http::{Body, Request, Response};
use kashkol_library::Book;
use kashkol_tools::{resize_cover, CoverSizeOptions};
use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::UNIX_EPOCH;

const MAX_SOURCE: u64 = 20 << 20;
const MAX_KEPT: usize = 48 << 20;

#[derive(Default)]
struct CoverMemory {
    images: HashMap<(i64, String), Arc<Vec<u8>>>,
    bytes: usize,
}

#[derive(Default)]
pub(crate) struct Covers {
    kept: Mutex<CoverMemory>,
    /// Big pictures take much memory to decode, so only a few at once
    making: [Mutex<()>; 3],
}

fn image_type(data: &[u8]) -> Option<&'static str> {
    match data {
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

impl Covers {
    pub fn send(&self, book: &Book, small: bool, request: &Request) -> Option<Response> {
        let path = book.cover.as_ref()?;
        let meta = fs::symlink_metadata(path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_SOURCE)?;
        let changed = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        let kind = if small { "s" } else { "f" };
        let etag = format!("\"{kind}-{changed:x}-{:x}\"", meta.len());
        let cached = |r: Response| {
            r.with("ETag", etag.clone())
                .with("Cache-Control", "private, max-age=3600")
        };
        if request.header("If-None-Match") == Some(etag.as_str()) {
            return Some(cached(Response::empty(304)));
        }
        let data = if small {
            self.small(book.id, &etag, || fs::read(path).ok())?
        } else {
            Arc::new(fs::read(path).ok()?)
        };
        let mut response = Response::empty(200).with("Content-Type", image_type(&data)?);
        response.body = Body::Bytes(data);
        Some(cached(response))
    }

    fn small(
        &self,
        id: i64,
        etag: &str,
        read: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<Arc<Vec<u8>>> {
        let key = (id, etag.to_owned());
        let kept = || self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = kept().images.get(&key) {
            return Some(found.clone());
        }
        let turn = self.making[id.unsigned_abs() as usize % self.making.len()]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let original = read()?;
        let options = CoverSizeOptions {
            width: 300,
            height: 450,
            only_shrink: true,
            ..CoverSizeOptions::default()
        };
        let small = match resize_cover(&original, &options) {
            Ok(Some(small)) => small,
            _ => original,
        };
        drop(turn);
        let small = Arc::new(small);
        let mut kept = kept();
        if kept.bytes + small.len() > MAX_KEPT {
            *kept = CoverMemory::default();
        }
        kept.bytes += small.len();
        kept.images.insert(key, small.clone());
        Some(small)
    }
}
