//! The list of books, what is shown about each, and the cover cache.
//!
//! Books are only ever read, and what the user changed about one is read from
//! Kashkol's data folder. The one folder written to here is the cache, and
//! nothing but the current screen is held in memory.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::{sync::Arc, time::SystemTime};

use luadata::{Limits, Value};

use crate::{layout::ScreenMetrics, library::Library, picture};
use kashkol_services::calibre::CalibreList;

/// The most the cover cache holds; the oldest entries go first.
const CACHE_BYTES: u64 = 48 << 20;
const MAGIC: &[u8; 4] = b"KKC1";
/// Longest title or author list kept.
const MAX_TEXT: usize = 600;
const MAX_DESCRIPTION: usize = 6000;
/// `O_NOATIME` on ARM, so that reading a book does not change KOReader's "last read" order.
#[cfg(target_os = "linux")]
const O_NOATIME: i32 = 0o1000000;

pub fn open_quietly(path: &Path) -> io::Result<File> {
    // Opening a pipe would block, so look first.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    options.custom_flags(O_NOATIME);
    #[cfg(not(target_os = "linux"))]
    options.custom_flags(0);
    // Refused unless the caller owns the file.
    options.open(path).or_else(|_| File::open(path))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TitleAndAuthors {
    pub title: String,
    pub authors: String,
}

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

/// What the user keeps for a book that replaces the book's own details.
#[derive(Default)]
struct Custom {
    cover: Option<PathBuf>,
    metadata: Option<PathBuf>,
}

fn custom(folder: Option<PathBuf>) -> Custom {
    let mut custom = Custom::default();
    let Some(Ok(entries)) = folder.map(fs::read_dir) else {
        return custom;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name == "custom_metadata.lua" {
            custom.metadata = Some(entry.path());
        } else if name.as_bytes().starts_with(b"cover.") {
            custom.cover = Some(entry.path());
        }
    }
    custom
}

/// `title`, `authors` and `description` set by hand.
pub(crate) fn custom_props(path: &Path) -> [Option<String>; 3] {
    let limits = Limits::default();
    let mut data = Vec::new();
    let read = open_quietly(path)
        .and_then(|file| file.take(limits.max_bytes as u64).read_to_end(&mut data));
    let parsed = read
        .ok()
        .and_then(|_| luadata::parse_selected(&data, limits, |k| k == b"custom_props").ok());
    let props = parsed
        .as_ref()
        .and_then(|d| d.table.get("custom_props"))
        .and_then(Value::as_table);
    ["title", "authors", "description"].map(|key| {
        props
            .and_then(|p| p.get(key))
            .and_then(Value::as_bytes)
            .map(|v| String::from_utf8_lossy(v).into_owned())
            .filter(|v| !v.trim().is_empty())
    })
}

/// `Title - Author.epub`, as downloaded books are often named.
pub(crate) fn from_file_name(book: &Path) -> TitleAndAuthors {
    let stem = book.file_stem().unwrap_or_default().to_string_lossy();
    let (title, authors) = stem.rsplit_once(" - ").unwrap_or((&stem, ""));
    TitleAndAuthors {
        title: title.trim().to_owned(),
        authors: authors.trim().to_owned(),
    }
}

fn clip(mut text: String, limit: usize) -> String {
    let mut end = limit.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

fn read_meta(book: &Path) -> Result<book_meta::Book, bool> {
    let epub = book
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("epub"));
    if !epub {
        return Err(false);
    }
    // `true` marks a failure that may not happen again.
    let file = open_quietly(book).map_err(|_| true)?;
    let name = book.file_name().unwrap_or_default().to_string_lossy();
    book_meta::read(file, &name).map_err(|e| matches!(e, book_meta::NotSure::Io(_)))
}

/// The language a book says it is in, or nothing.
pub fn language(book: &Path) -> String {
    read_meta(book)
        .ok()
        .and_then(|m| m.language)
        .unwrap_or_default()
}

/// The title a book gives itself, else the one in its file name.
pub fn title(book: &Path) -> String {
    read_meta(book)
        .ok()
        .and_then(|m| m.title)
        .filter(|t| !t.trim().is_empty())
        .map_or_else(|| from_file_name(book).title, |t| clip(t, MAX_TEXT))
}

/// Details and cover pixels, and whether the answer is worth keeping.
fn load(book: &Path, custom: &Custom, size: (usize, usize)) -> (BookPreview, bool) {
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
            titles.authors = authors.replace('\n', ", ");
        }
    }
    if let Some(path) = &custom.metadata {
        let [title, authors, _] = custom_props(path);
        titles.title = title.unwrap_or(titles.title);
        titles.authors = authors.map_or(titles.authors, |a| a.replace('\n', ", "));
    }
    // Once for each state of the book: the preview without a cover is kept.
    if (refused || refused_in_book) && picture.is_none() {
        eprintln!("a cover is too large to show");
    }
    titles.title = clip(titles.title, MAX_TEXT);
    titles.authors = clip(titles.authors, MAX_TEXT);
    let cover = picture.map(|p| picture::cover(&p, size.0, size.1));
    (BookPreview { titles, cover }, keep)
}

/// FNV-1a.
pub(crate) fn hash(parts: &[&[u8]]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        for &byte in part.iter().chain(&[0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

fn stamp(path: Option<&Path>) -> [u8; 16] {
    let mut stamp = [0; 16];
    if let Some(meta) = path.and_then(|p| fs::metadata(p).ok()) {
        stamp[..8].copy_from_slice(&meta.size().to_le_bytes());
        stamp[8..].copy_from_slice(&meta.mtime().to_le_bytes());
    }
    stamp
}

fn encode(preview: &BookPreview, (width, height): (usize, usize)) -> Vec<u8> {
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
                .map(|p| (p[0] & 0xf0) | (p.get(1).copied().unwrap_or(0) >> 4)),
        );
    }
    out
}

fn parse(mut data: &[u8], size: (usize, usize)) -> Option<BookPreview> {
    fn take<'a>(data: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        let (head, tail) = data.split_at_checked(n)?;
        *data = tail;
        Some(head)
    }
    fn number(data: &mut &[u8]) -> Option<usize> {
        let b = take(data, 2)?;
        Some(usize::from(u16::from_le_bytes([b[0], b[1]])))
    }
    if take(&mut data, 4)? != MAGIC {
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
            .flat_map(|&b| [(b >> 4) * 17, (b & 15) * 17])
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
    name.split_at_checked(16).is_some_and(|(key, end)| {
        key.iter().all(u8::is_ascii_hexdigit) && matches!(end, b".kkc" | b".tmp")
    })
}

/// Removes the oldest cache files until they take at most `limit` bytes.
fn prune(folder: &Path, limit: u64) {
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
        if total <= limit * 3 / 4 {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= length;
        }
    }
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
            if self.written.is_multiple_of(100)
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
                authors: book.authors.to_string(),
            },
            (None, Some(file)) => from_file_name(file),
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
            .and_then(|m| custom_props(&m)[2].take());
        let text = custom.or_else(|| read_meta(book).ok()?.description)?;
        Some(clip(text, MAX_DESCRIPTION * 4))
    }
}

/// The sizes covers are kept at, largest first.
fn cover_sizes(metrics: &ScreenMetrics) -> [(usize, usize); 5] {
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

/// See [`Library::cover_job`].
pub struct CoverJob {
    book: PathBuf,
    custom: Custom,
    file: Option<PathBuf>,
    cache: Option<PathBuf>,
    size: (usize, usize),
}

impl CoverJob {
    /// The cover, if the book has one.
    pub fn run(self) -> Option<Vec<u8>> {
        self.make().0.cover
    }

    /// Reads the book and keeps what was found; true if it was written.
    fn make(self) -> (BookPreview, bool) {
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
                let _ = rustix::process::nice(10);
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

/// Writes `data` as `file`, leaving no half file.
fn replace(file: &Path, data: &[u8]) -> io::Result<()> {
    let temporary = file.with_extension("tmp");
    let written = File::create(&temporary)
        .and_then(|mut f| f.write_all(data))
        .and_then(|()| fs::rename(&temporary, file));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Where a cover sent by calibre for `book` is kept.
fn received_file(cache: &Path, book: &Path) -> PathBuf {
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

/// Removes HTML tags and decodes the common character references.
pub fn plain_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find(['<', '&']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('<') {
            let Some(end) = rest.find('>') else { break };
            let tag = rest[1..end].trim_start_matches('/').to_ascii_lowercase();
            let name = tag.split(|c: char| !c.is_ascii_alphanumeric()).next();
            if matches!(
                name,
                Some("p" | "br" | "div" | "li" | "h1" | "h2" | "h3" | "h4")
            ) {
                out.push('\n');
            }
            rest = &rest[end + 1..];
            continue;
        }
        let entity = rest
            .find(';')
            .filter(|&end| end <= 10)
            .and_then(|end| Some((decode_entity(&rest[1..end])?, end)));
        match entity {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    if !rest.starts_with('<') {
        out.push_str(rest);
    }
    let lines: Vec<&str> = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    clip(lines.join("\n"), MAX_DESCRIPTION)
}

pub(crate) fn decode_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        _ => {
            let number = name.strip_prefix('#')?;
            let value = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(value)?
        }
    })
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

    #[test]
    fn names_from_files() {
        let info = from_file_name(Path::new("/b/The End - A. Writer.epub"));
        assert_eq!((&*info.title, &*info.authors), ("The End", "A. Writer"));
    }

    #[test]
    fn descriptions_lose_their_markup() {
        let html = "<div><p>One &amp; two&#x2014;</p><P class=x>three &bogus; <b>four</b>";
        assert_eq!(plain_text(html), "One & two—\nthree &bogus; four");
        assert_eq!(plain_text("a < b"), "a");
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
