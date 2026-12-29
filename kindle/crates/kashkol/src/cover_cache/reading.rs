//! Reads a book's cover and keeps it, now or ahead of the reader.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::BookPreview;
use super::kept::{encode, received_file, replace};
use crate::catalogue::authors_line;
use crate::file_details::{
    Custom, MAX_TEXT, clip, custom_props, from_file_name, open_quietly, read_meta,
};
use crate::picture;

/// Details and cover pixels, and whether the answer is worth keeping.
pub(super) fn load(book: &Path, custom: &Custom, size: (usize, usize)) -> (BookPreview, bool) {
    let mut titles = from_file_name(book);
    let mut keep = fs::metadata(book).is_ok();
    let meta = read_meta(book).map_err(|transient| keep &= !transient);
    let mut refused = false;
    let mut decode = |data: &[u8]| {
        let picture = picture::decode_for(data, size.0, size.1);
        refused |= picture
            .as_ref()
            .is_err_and(|e| *e == picture::Failure::TooLarge);
        picture.ok()
    };
    let mut picture = custom.cover.as_deref().and_then(|path| {
        let mut data = Vec::new();
        let file = open_quietly(path).ok()?;
        // One byte more shows a file that is too large.
        file.take(picture::MAX_FILE_BYTES + 1)
            .read_to_end(&mut data)
            .ok()?;
        decode(&data)
    });
    let mut refused_in_book = false;
    if let Ok(meta) = meta {
        if picture.is_none() {
            refused_in_book = meta.cover_refused;
            picture = meta.cover.and_then(|c| decode(&c.data));
        }
        if let Some(title) = meta.title.filter(|t| !t.trim().is_empty()) {
            titles.title = title;
            titles.authors = String::new();
        }
        if let Some(authors) = meta.authors {
            titles.authors = authors;
        }
    }
    if let Some(path) = &custom.metadata {
        let own = custom_props(path);
        titles.title = own.title.unwrap_or(titles.title);
        titles.authors = own.authors.unwrap_or(titles.authors);
    }
    // Once for each state of the book: the preview without a cover is kept.
    if (refused || refused_in_book) && picture.is_none() {
        eprintln!("a cover is too large to show");
    }
    titles.title = clip(titles.title, MAX_TEXT);
    titles.authors = clip(authors_line(&titles.authors), MAX_TEXT);
    let cover = picture.map(|p| picture::cover(&p, size.0, size.1));
    (BookPreview { titles, cover }, keep)
}

/// See [`super::CoverCache::cover_job`].
pub struct CoverJob {
    pub(super) book: PathBuf,
    pub(super) custom: Custom,
    pub(super) file: Option<PathBuf>,
    pub(super) cache: Option<PathBuf>,
    pub(super) size: (usize, usize),
}

impl CoverJob {
    /// The cover, if the book has one.
    pub fn run(self) -> Option<Vec<u8>> {
        self.make().0.cover
    }

    /// Reads the book and keeps what was found; true if it was written.
    pub(super) fn make(self) -> (BookPreview, bool) {
        let (mut preview, keep) = load(&self.book, &self.custom, self.size);
        let saved = encode(&preview, self.size);
        let mut written = false;
        if let Some(file) = self
            .file
            .filter(|_| keep && saved.len() <= picture::MAX_SAVED_BYTES)
        {
            // A failure only means the work is done again.
            written = replace(&file, &saved).is_ok();
        }
        // From calibre, where the book itself has none.
        if preview.cover.is_none() {
            let received = self
                .cache
                .as_deref()
                .and_then(|c| File::open(received_file(c, &self.book)).ok());
            let mut data = Vec::new();
            if received.is_some_and(|f| {
                f.take(picture::MAX_FILE_BYTES)
                    .read_to_end(&mut data)
                    .is_ok()
            }) {
                preview.cover = picture::decode_for(&data, self.size.0, self.size.1)
                    .ok()
                    .map(|g| picture::cover(&g, self.size.0, self.size.1));
            }
        }
        (preview, written)
    }
}

/// Covers being read before they are asked for, on a thread of low priority.
/// Dropping it stops it after the cover in hand.
pub struct CoverPreload(Arc<AtomicBool>);

impl Drop for CoverPreload {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl CoverPreload {
    pub fn start(jobs: Vec<CoverJob>) -> Option<CoverPreload> {
        if jobs.is_empty() {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let spawned = std::thread::Builder::new()
            .name("ahead".into())
            .spawn(move || {
                // Linux gives each thread its own niceness.
                #[cfg(target_os = "linux")]
                let _ = rustix::process::nice(crate::BACKGROUND_NICENESS);
                for job in jobs {
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    job.make();
                }
            });
        spawned.ok().map(|_| CoverPreload(stop))
    }
}
