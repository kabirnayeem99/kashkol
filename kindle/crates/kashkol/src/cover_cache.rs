//! The list of books, what is shown about each, and the cover cache.
//!
//! Books are only ever read, and what the user changed about one is read from
//! Kashkol's data folder. The one folder written to here is the cache, and
//! nothing but the current screen is held in memory.

mod kept;
mod reading;

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;

use kashkol_services::calibre::CalibreList;

pub(crate) use self::kept::hash;
pub use self::kept::keep_cover;
use self::kept::{CACHE_BYTES, PRUNE_EVERY, encode, parse, prune, received_file, replace, stamp};
use self::reading::load;
pub use self::reading::{CoverJob, CoverPreload};
use crate::catalogue::authors_line;
use crate::description::plain_text;
use crate::file_details::{
    Custom, TitleAndAuthors, clip, custom, custom_props, from_file_name, read_meta,
};
use crate::layout::ScreenMetrics;
use crate::library::Library;
use crate::picture;

const MAX_DESCRIPTION: usize = 6000;
/// The longest a character is in UTF-8
const MOST_UTF8_BYTES: usize = 4;
/// The sizes covers are shown at
const COVER_SIZES: usize = 5;

pub struct BookPreview {
    pub titles: TitleAndAuthors,
    /// Pixels at the size asked for, or `None` for a title cover.
    pub cover: Option<Vec<u8>>,
}

pub struct CoverCache {
    /// The books' files, in the order of `library.catalogue`.
    pub books: Vec<PathBuf>,
    pub library: Library,
    pub error: Option<&'static str>,
    cache: Option<PathBuf>,
    /// Kashkol's data folder.
    data: Option<PathBuf>,
    written: u32,
}

impl CoverCache {
    /// No books yet, while they are being listed.
    pub fn empty() -> CoverCache {
        CoverCache {
            books: Vec::new(),
            library: Library::default(),
            error: None,
            cache: None,
            data: None,
            written: 0,
        }
    }

    /// Lists `folder`.
    pub fn open(folder: &Path, cache: Option<PathBuf>) -> CoverCache {
        Self::open_counting(folder, cache, &AtomicUsize::new(0))
    }

    /// As [`Library::open`], counting the books into `found` as they are met.
    pub fn open_counting(folder: &Path, cache: Option<PathBuf>, found: &AtomicUsize) -> CoverCache {
        Self::open_own(folder, cache, None, found)
    }

    /// As [`Library::open_counting`], with places, custom details and the order
    /// of last reading from the data folder `data`. A saved list is shown as it
    /// is, to be checked later.
    pub fn open_own(
        folder: &Path,
        cache: Option<PathBuf>,
        data: Option<PathBuf>,
        found: &AtomicUsize,
    ) -> CoverCache {
        Self::read(folder, cache, data, found, false)
    }

    /// As [`Library::open_own`], but with no saved list the books are not
    /// opened: the check that follows reads their details.
    pub fn open_at_start(
        folder: &Path,
        cache: Option<PathBuf>,
        data: Option<PathBuf>,
        found: &AtomicUsize,
    ) -> CoverCache {
        Self::read(folder, cache, data, found, true)
    }

    fn read(
        folder: &Path,
        cache: Option<PathBuf>,
        data: Option<PathBuf>,
        found: &AtomicUsize,
        quick: bool,
    ) -> CoverCache {
        let cache = cache.filter(|c| fs::create_dir_all(c).is_ok());
        if let Some(cache) = &cache {
            prune(cache, CACHE_BYTES);
        }
        let library = Library::open(folder, data.clone(), cache.as_deref(), found, quick);
        let mut covers = CoverCache {
            books: Vec::new(),
            error: None,
            library,
            cache,
            data,
            written: 0,
        };
        covers.follow_library();
        covers
    }

    /// Call after the list of `library` changed.
    pub fn follow_library(&mut self) {
        let books = (0..).map_while(|i| self.library.path(i)).collect();
        self.books = books;
        self.error = (self.library.unavailable && self.books.is_empty())
            .then_some("The book folder cannot be read.");
    }

    /// Takes the answer of a check for changes; true if the list changed.
    pub fn take_check(&mut self) -> bool {
        let changed = self.library.take();
        if changed {
            self.follow_library();
        }
        changed
    }

    fn custom(&self, book: &Path) -> Custom {
        let own = self.data.as_deref().zip(book.to_str());
        custom(own.and_then(|(data, book)| reading_data::RecordFolders::own(data).own_folder(book)))
    }

    /// A book's title and author, and its cover filling `size` if it has one,
    /// read now and not kept.
    pub fn details_of(&self, of: &Path, to: (usize, usize)) -> (TitleAndAuthors, Option<Vec<u8>>) {
        let (preview, _) = load(of, &self.custom(of), to);
        (preview.titles, preview.cover)
    }

    /// The cover of `book` at `size` from what is kept, at whichever size it
    /// was kept. Nothing is unpacked or decoded.
    pub fn cached_cover(&self, book: &Path, on: &ScreenMetrics, to: (usize, usize)) -> CachedCover {
        let custom = self.custom(book);
        for kept in cover_sizes(on) {
            let Some(preview) = self
                .cache_file(book, &custom, kept)
                .and_then(|file| self.read_cached(&file, kept))
            else {
                continue;
            };
            let Some(pixels) = preview.cover else {
                // calibre may have sent one for a book that has none.
                let sent = self.cache.as_deref().map(|c| received_file(c, book));
                return match sent {
                    Some(file) if file.is_file() => CachedCover::Unknown,
                    _ => CachedCover::NoCover,
                };
            };
            if kept == to {
                return CachedCover::Cover(pixels);
            }
            let grey = picture::Grey {
                width: kept.0,
                height: kept.1,
                pixels,
            };
            return CachedCover::Cover(picture::cover(&grey, to.0, to.1));
        }
        CachedCover::Unknown
    }

    /// The reading and keeping of the cover of `book` at `size`, to be done
    /// where there is time for it.
    pub fn cover_job(&self, book: &Path, size: (usize, usize)) -> CoverJob {
        let custom = self.custom(book);
        CoverJob {
            file: self.cache_file(book, &custom, size),
            cache: self.cache.clone(),
            book: book.to_owned(),
            custom,
            size,
        }
    }

    /// Forgets every kept cover, after the layout has changed.
    pub fn clear_cache(&self) {
        if let Some(cache) = &self.cache {
            prune(cache, 0);
        }
    }

    fn cache_file(&self, book: &Path, custom: &Custom, size: (usize, usize)) -> Option<PathBuf> {
        let key = hash(&[
            book.as_os_str().as_bytes(),
            &stamp(Some(book)),
            &stamp(custom.cover.as_deref()),
            &stamp(custom.metadata.as_deref()),
            &(size.0 as u32).to_le_bytes(),
            &(size.1 as u32).to_le_bytes(),
        ]);
        Some(self.cache.as_ref()?.join(format!("{key:016x}.kkc")))
    }

    fn read_cached(&self, file: &Path, size: (usize, usize)) -> Option<BookPreview> {
        let mut data = Vec::new();
        File::open(file)
            .ok()?
            .take(picture::MAX_SAVED_BYTES as u64)
            .read_to_end(&mut data)
            .ok()?;
        parse(&data, size)
    }

    /// The preview only if it takes no work to get.
    pub fn cached(&self, index: usize, size: (usize, usize)) -> Option<BookPreview> {
        let book = self.books.get(index)?;
        let file = self.cache_file(book, &self.custom(book), size)?;
        let mut preview = self.read_cached(&file, size)?;
        preview.titles = self.name_only(index);
        Some(preview)
    }

    pub fn preview(&mut self, index: usize, size: (usize, usize)) -> Option<BookPreview> {
        let info = self.name_only(index);
        let book = self.books.get(index)?;
        let custom = self.custom(book);
        let file = self.cache_file(book, &custom, size);
        if let Some(mut preview) = file.as_deref().and_then(|f| self.read_cached(f, size)) {
            preview.titles = info;
            return Some(preview);
        }
        let job = CoverJob {
            book: book.clone(),
            custom,
            file,
            cache: self.cache.clone(),
            size,
        };
        let (mut preview, kept) = job.make();
        if kept {
            self.written += 1;
            if self.written.is_multiple_of(PRUNE_EVERY)
                && let Some(cache) = &self.cache
            {
                prune(cache, CACHE_BYTES);
            }
        }
        preview.titles = info;
        Some(preview)
    }

    /// The preview made by scaling down a cover kept at a larger size, which
    /// takes no reading of the book.
    pub fn scaled(&self, at: usize, on: &ScreenMetrics, to: (usize, usize)) -> Option<BookPreview> {
        let book = self.books.get(at)?;
        let custom = self.custom(book);
        for kept in cover_sizes(on) {
            if kept.0 <= to.0 {
                break;
            }
            let found = self
                .cache_file(book, &custom, kept)
                .and_then(|file| self.read_cached(&file, kept));
            let Some(pixels) = found.and_then(|preview| preview.cover) else {
                continue;
            };
            let grey = picture::Grey {
                width: kept.0,
                height: kept.1,
                pixels,
            };
            let preview = BookPreview {
                titles: self.name_only(at),
                cover: Some(picture::cover(&grey, to.0, to.1)),
            };
            if let Some(file) = self.cache_file(book, &custom, to) {
                // A failure only means the work is done again.
                let _ = replace(&file, &encode(&preview, to));
            }
            return Some(preview);
        }
        None
    }

    /// The work of reading the cover at `size`, if it is not kept yet.
    pub fn missing_cover(&self, index: usize, size: (usize, usize)) -> Option<CoverJob> {
        let book = self.books.get(index)?;
        let job = self.cover_job(book, size);
        job.file
            .as_deref()
            .is_some_and(|f| !f.is_file())
            .then_some(job)
    }

    /// The title and authors the list has.
    pub fn name_only(&self, index: usize) -> TitleAndAuthors {
        match (
            self.library.catalogue.books.get(index),
            self.books.get(index),
        ) {
            (Some(book), _) => TitleAndAuthors {
                title: book.title.to_string(),
                authors: authors_line(&book.authors),
            },
            (None, Some(file)) => {
                let named = from_file_name(file);
                TitleAndAuthors {
                    authors: authors_line(&named.authors),
                    ..named
                }
            }
            (None, None) => TitleAndAuthors::default(),
        }
    }

    /// Removes a book's file, when the user asked. What was kept about its
    /// reading stays. False if the file could not be removed.
    pub fn delete(&mut self, book: &Path) -> bool {
        let Some(index) = self.books.iter().position(|b| b == book) else {
            return false;
        };
        match fs::remove_file(book) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return false,
            _ => {}
        }
        // calibre's list no longer names it. If that fails, calibre sees to it.
        if let Ok(mut list) = CalibreList::open(self.library.folder()) {
            list.prune();
            let _ = list.save();
        }
        self.library.remove(index);
        self.follow_library();
        true
    }

    pub fn exists(&self, index: usize) -> bool {
        self.books.get(index).is_some_and(|b| b.is_file())
    }

    pub fn description(&self, index: usize) -> Option<String> {
        let text = self.description_html(index)?;
        Some(plain_text(&text)).filter(|t| !t.is_empty())
    }

    /// The description as it is kept: the user's own, else the book's.
    pub fn description_html(&self, index: usize) -> Option<String> {
        let book = self.books.get(index)?;
        let custom = self
            .custom(book)
            .metadata
            .and_then(|m| custom_props(&m).description);
        let text = custom.or_else(|| read_meta(book).ok()?.description)?;
        Some(clip(text, MAX_DESCRIPTION * MOST_UTF8_BYTES))
    }
}

/// The sizes covers are kept at, largest first.
fn cover_sizes(metrics: &ScreenMetrics) -> [(usize, usize); COVER_SIZES] {
    let mut sizes = crate::screens::library::cover_sizes(metrics);
    sizes.sort_by_key(|&(width, height)| std::cmp::Reverse(width * height));
    sizes
}

/// What is kept of a book's cover.
#[derive(Debug, PartialEq, Eq)]
pub enum CachedCover {
    Cover(Vec<u8>),
    /// The book has none, or a damaged one.
    NoCover,
    /// The book has not been looked into.
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn books_are_counted_while_they_are_listed() {
        let folder = std::env::temp_dir().join(format!("kashkol-{}-count", std::process::id()));
        fs::create_dir_all(folder.join("A.sdr")).unwrap();
        for name in ["A.epub", "B.PDF", "notes.xyz", "A.sdr/metadata.epub.lua"] {
            fs::write(folder.join(name), "x").unwrap();
        }
        let found = AtomicUsize::new(0);
        let covers = CoverCache::open_counting(&folder, None, &found);
        assert_eq!(covers.books.len(), 2);
        assert_eq!(found.load(Ordering::Relaxed), 2);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_shortcut_script_is_not_a_book() {
        let folder = std::env::temp_dir().join(format!("kashkol-{}-scripts", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for name in ["kashkol.sh", "other.SH", "A Book.epub"] {
            fs::write(folder.join(name), "#!/bin/sh\n").unwrap();
        }
        let covers = CoverCache::open(&folder, None);
        assert_eq!(covers.books, [folder.join("A Book.epub")]);
        fs::remove_dir_all(&folder).unwrap();
    }
}

#[cfg(test)]
mod kept_cover_tests {
    use super::*;

    #[test]
    fn a_cover_kept_at_any_size_is_had_at_any_other() {
        let root = std::env::temp_dir().join(format!("kashkol-covers-{}", std::process::id()));
        let metrics = ScreenMetrics::compute(crate::layout::ScreenShape::PW4);
        let (width, height) = metrics.grid_cover();
        let grid = (width as usize, height as usize);
        for (i, size) in cover_sizes(&metrics).into_iter().enumerate() {
            let folder = root.join(i.to_string());
            fs::create_dir_all(folder.join("books")).unwrap();
            let book = folder.join("books/a.epub");
            fs::write(&book, "not a book").unwrap();
            let covers = CoverCache::open(&folder.join("books"), Some(folder.join("cache")));
            let kept = covers.cached_cover(&book, &metrics, grid);
            assert_eq!(kept, CachedCover::Unknown);
            // As a screen keeps it.
            let preview = BookPreview {
                titles: from_file_name(&book),
                cover: Some(vec![17; size.0 * size.1]),
            };
            let file = covers
                .cache_file(&book, &covers.custom(&book), size)
                .unwrap();
            fs::write(file, encode(&preview, size)).unwrap();
            let kept = covers.cached_cover(&book, &metrics, grid);
            assert!(
                matches!(&kept, CachedCover::Cover(p) if p.len() == grid.0 * grid.1),
                "{size:?}: {kept:?}"
            );
        }
        fs::remove_dir_all(root).unwrap();
    }
}
