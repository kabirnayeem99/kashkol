//! What is known about every book, kept in a file so that the list shows at
//! once, and brought up to date behind it.
//!
//! Books and reading data are only read, the latter from Kashkol's own store.
//! A book's file is read again only when its size or date changed.

mod pause;
pub use pause::TouchPause;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};

use book_files::format::KASHKOL_LISTS_TOO;
use book_files::{list, series};
use book_library::{Kind, Listing, Options, SortBy};
use kashkol_services::calibre::{CalibreList, ListedBook};
use reading_data::{Progress, RecordFolders, record};
use replace_file::{Leftover, Safety, replace};

use crate::description::plain_text;
use crate::file_details::{custom_props, from_file_name, is_epub, open_quietly};

const MAGIC: &[u8; 4] = b"KKI5";
/// The list when a book without a number in its series was numbered 0.
const MAGIC_ZERO_NONE: &[u8; 4] = b"KKI4";
/// The list when its authors were in one line, and before that when it had no
/// descriptions and page counts: read, and each book looked into again.
const MAGIC_ONE_LINE: &[u8; 4] = b"KKI3";
const MAGIC_SHORT: &[u8; 4] = b"KKI2";
/// As much of a description as a row of the list can show.
const MAX_DESCRIPTION: usize = 200;
const MAX_FILE: u64 = 32 << 20;
const MAX_TEXT: usize = 600;
/// No saved book takes fewer bytes, so a damaged count asks for no memory
const SMALLEST_BOOK: usize = 32;
// The saved byte of each status
const READING_CODE: u8 = ReadingStatus::Reading as u8;
const FINISHED_CODE: u8 = ReadingStatus::Finished as u8;
const SET_ASIDE_CODE: u8 = ReadingStatus::SetAside as u8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReadingStatus {
    #[default]
    Unread,
    Reading,
    Finished,
    SetAside,
}

impl ReadingStatus {
    /// The status of a book with a reading record, from the one kept in it.
    /// A record without one is of a book being read.
    fn of_record(kept: Option<reading_data::ReadingStatus>) -> Self {
        match kept {
            Some(reading_data::ReadingStatus::Finished) => Self::Finished,
            Some(reading_data::ReadingStatus::SetAside) => Self::SetAside,
            Some(reading_data::ReadingStatus::Reading) | None => Self::Reading,
        }
    }
}

/// A book's file as the list knows it: from the books folder, never the full
/// path that records, history and the engine take.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BookPath(PathBuf);

impl BookPath {
    /// Of a full path; none for a file that is not in `folder`.
    pub fn below(folder: &Path, file: &Path) -> Option<BookPath> {
        file.strip_prefix(folder)
            .ok()
            .map(|p| BookPath(p.to_owned()))
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    pub fn display(&self) -> std::path::Display<'_> {
        self.0.display()
    }

    pub fn to_str(&self) -> Option<&str> {
        self.0.to_str()
    }

    /// The full path, in the books folder `folder`.
    pub fn full(&self, folder: &Path) -> PathBuf {
        folder.join(&self.0)
    }
}

/// For a path already told from the books folder, as calibre's list has it.
impl<P: Into<PathBuf>> From<P> for BookPath {
    fn from(path: P) -> Self {
        BookPath(path.into())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub path: BookPath,
    pub title: Box<str>,
    /// One a line; [`authors_line`] for the reader.
    pub authors: Box<str>,
    pub series: Box<str>,
    pub series_index: f32,
    /// As the book says it, such as `en`.
    pub language: Box<str>,
    /// One to a line.
    pub tags: Box<str>,
    /// The start of the description, in one line of plain text.
    pub description: Box<str>,
    /// How many pages the book has, 0 if that is not known.
    pub pages: u32,
    /// The chapter the reader was last in, if it told.
    pub chapter: Box<str>,
    pub size: u64,
    /// Seconds since 1970, as are the other times.
    pub modified: i64,
    /// When last read, or else when the file was made.
    pub read: i64,
    pub status: ReadingStatus,
    pub progress: Progress,
    /// Date of the user's own `custom_metadata.lua`, 0 if there is none.
    pub(crate) custom: i64,
    /// Date of the kept place and marks, 0 if there are none.
    pub(crate) record: i64,
    /// The details come from calibre's list.
    pub(crate) listed: bool,
    /// The file could not be read this time; try again.
    pub(crate) retry: bool,
    /// Opened here and not finished since, or finished and read on. Told by
    /// the record of openings, so not kept in the list's file.
    pub(crate) opened: bool,
}

/// The books, in the order of their paths.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catalogue {
    pub books: Vec<Book>,
}

fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    let length = bytes.len().min(u16::MAX.into());
    out.extend_from_slice(&(length as u16).to_le_bytes());
    out.extend_from_slice(&bytes[..length]);
}

struct Parser<'a>(&'a [u8]);

impl<'a> Parser<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(head)
    }

    fn number<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let length = u16::from_le_bytes(self.number()?);
        self.take(length.into())
    }

    fn text(&mut self) -> Option<Box<str>> {
        std::str::from_utf8(self.bytes()?).ok().map(Into::into)
    }

    fn book(&mut self, short: bool) -> Option<Book> {
        let mut book = Book {
            path: OsStr::from_bytes(self.bytes()?).into(),
            title: self.text()?,
            authors: self.text()?,
            series: self.text()?,
            series_index: f32::from_le_bytes(self.number()?),
            language: self.text()?,
            tags: self.text()?,
            chapter: self.text()?,
            size: u64::from_le_bytes(self.number()?),
            modified: i64::from_le_bytes(self.number()?),
            read: i64::from_le_bytes(self.number()?),
            status: match self.number::<1>()?[0] {
                READING_CODE => ReadingStatus::Reading,
                FINISHED_CODE => ReadingStatus::Finished,
                SET_ASIDE_CODE => ReadingStatus::SetAside,
                _ => ReadingStatus::Unread,
            },
            progress: Progress(u16::from_le_bytes(self.number()?)),
            custom: i64::from_le_bytes(self.number()?),
            record: i64::from_le_bytes(self.number()?),
            listed: self.number::<1>()?[0] != 0,
            retry: self.number::<1>()?[0] != 0,
            opened: false,
            ..Book::default()
        };
        if !short {
            book.description = self.text()?;
            book.pages = u32::from_le_bytes(self.number()?);
        }
        Some(book)
    }
}

impl Catalogue {
    fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&(self.books.len() as u32).to_le_bytes());
        for book in &self.books {
            put(&mut out, book.path.as_path().as_os_str().as_bytes());
            for text in [&book.title, &book.authors, &book.series] {
                put(&mut out, text.as_bytes());
            }
            out.extend_from_slice(&book.series_index.to_le_bytes());
            for text in [&book.language, &book.tags, &book.chapter] {
                put(&mut out, text.as_bytes());
            }
            out.extend_from_slice(&book.size.to_le_bytes());
            out.extend_from_slice(&book.modified.to_le_bytes());
            out.extend_from_slice(&book.read.to_le_bytes());
            out.push(book.status as u8);
            out.extend_from_slice(&book.progress.0.to_le_bytes());
            out.extend_from_slice(&book.custom.to_le_bytes());
            out.extend_from_slice(&book.record.to_le_bytes());
            out.push(book.listed.into());
            out.push(book.retry.into());
            put(&mut out, book.description.as_bytes());
            out.extend_from_slice(&book.pages.to_le_bytes());
        }
        out
    }

    fn parse(data: &[u8]) -> Option<Catalogue> {
        let mut parser = Parser(data);
        let magic = parser.take(MAGIC.len())?;
        let short = magic == MAGIC_SHORT;
        let zero_is_none = short || magic == MAGIC_ONE_LINE || magic == MAGIC_ZERO_NONE;
        if !zero_is_none && magic != MAGIC {
            return None;
        }
        let count = u32::from_le_bytes(parser.number()?) as usize;
        let mut books = Vec::with_capacity(count.min(data.len() / SMALLEST_BOOK));
        for _ in 0..count {
            let mut book = parser.book(short)?;
            if zero_is_none {
                book.retry = true;
                if book.series_index == 0.0 {
                    book.series_index = series::NO_NUMBER;
                }
            }
            books.push(book);
        }
        parser.0.is_empty().then_some(Catalogue { books })
    }

    /// The saved list; empty if there is none or it is damaged.
    pub fn load(file: &Path) -> Catalogue {
        let mut data = Vec::new();
        let read = File::open(file).and_then(|f| f.take(MAX_FILE).read_to_end(&mut data));
        read.ok()
            .and_then(|_| Catalogue::parse(&data))
            .unwrap_or_default()
    }

    /// Replaces the file, or leaves the old one.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let temporary = file.with_extension("new");
        let bytes = self.encode();
        replace(
            file,
            &temporary,
            Safety::DurableFile,
            Leftover::Removed,
            &bytes,
        )
    }

    pub fn position(&self, path: &BookPath) -> Option<usize> {
        self.books.binary_search_by(|b| b.path.cmp(path)).ok()
    }

    /// The book to go on with: the one opened last, whatever its mark, unless
    /// it is finished and has not been read since; else one under way.
    pub fn current(&self) -> Option<usize> {
        (0..self.books.len())
            .filter(|&i| self.books[i].opened || self.books[i].status == ReadingStatus::Reading)
            .max_by_key(|&i| self.books[i].read)
    }
}

/// What a check found.
pub struct Scanned {
    pub catalogue: Catalogue,
    /// EPUB files that could not be read; they are listed by their names.
    pub failed: Vec<PathBuf>,
    /// How many books had to be read.
    pub read: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ScanError {
    /// The folder is not there, as when a computer has the storage.
    Unavailable,
    Cancelled,
}

#[derive(Default)]
pub struct Control {
    pub touch_pause: TouchPause,
    pub cancel: AtomicBool,
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    /// Books read, for the tests.
    pub(crate) reads: AtomicU64,
    /// Books met, for a count shown while the first list is made.
    pub seen: Option<Arc<AtomicUsize>>,
    /// No book's file is opened: names, order and places now, the rest at the
    /// next look.
    pub names_only: bool,
}

/// What parts the authors in [`Book::authors`]. Their names can hold commas.
pub(crate) const AUTHORS_APART: char = '\n';

/// The authors, from one a line, in one line.
pub(crate) fn authors_line(authors: &str) -> String {
    authors.replace(AUTHORS_APART, ", ")
}

fn clip(text: &str) -> Box<str> {
    let mut end = MAX_TEXT.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim().into()
}

fn modified(path: &Path) -> i64 {
    fs::metadata(path).map_or(0, |m| m.mtime())
}

/// Fills in the details: what the user set, else what the EPUB says, else
/// calibre's list, else the file's name. False if it is an EPUB that cannot be
/// read.
fn read_details(
    file: &Path,
    custom: Option<&Path>,
    listed: Option<&ListedBook>,
    book: &mut Book,
) -> bool {
    let (mut title, mut authors, mut series, mut tags) = (None, None, None, None);
    let mut index = None;
    let mut description = None;
    book.language = Box::default();
    book.retry = false;
    let epub = is_epub(file);
    let mut readable = true;
    if epub {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let meta = open_quietly(file)
            .map_err(|e| book_meta::NotSure::Io(e.kind()))
            .and_then(|f| book_meta::read(f, &name));
        match meta {
            Ok(meta) => {
                title = meta.title.filter(|t| !t.trim().is_empty());
                authors = meta.authors;
                series = meta.series;
                index = meta.series_index;
                tags = meta.keywords;
                description = meta.description;
                book.language = meta.language.map_or_else(Box::default, |s| clip(&s));
            }
            Err(e) => {
                book.retry = matches!(e, book_meta::NotSure::Io(_));
                readable = false;
            }
        }
    }
    if let Some(listed) = listed {
        title = title.or_else(|| Some(listed.title.clone()).filter(|t| !t.is_empty()));
        authors =
            authors.or_else(|| (!listed.authors.is_empty()).then(|| listed.authors.join("\n")));
        if series.is_none() {
            (series, index) = (listed.series.clone(), listed.series_index);
        }
        tags = tags.or_else(|| (!listed.tags.is_empty()).then(|| listed.tags.join("\n")));
    }
    if let Some(custom) = custom {
        let own = custom_props(custom);
        description = own.description.or(description);
        title = own.title.or(title);
        authors = own.authors.or(authors);
        // A series of the user's own has their number, or none.
        if own.series.is_some() {
            index = None;
        }
        series = own.series.or(series);
        index = own.series_index.or(index);
        tags = own.keywords.or(tags);
    }
    let named = from_file_name(file);
    // A title from the book goes with no author guessed from the file's name.
    let authors = authors.unwrap_or_else(|| match &title {
        Some(_) => String::new(),
        None => named.authors,
    });
    book.description = description.map_or_else(Box::default, |d| one_line(&d));
    book.title = clip(title.as_deref().unwrap_or(&named.title));
    book.authors = clip(&list::tidy(authors.lines()).join("\n"));
    book.series = series.map_or_else(Box::default, |s| clip(&s));
    book.series_index = index.map_or(series::NO_NUMBER, |n| n as f32);
    book.tags = tags.map_or_else(Box::default, |s| clip(&list::tidy(s.lines()).join("\n")));
    readable
}

/// The first words of a description, without its HTML.
fn one_line(html: &str) -> Box<str> {
    let text = plain_text(html);
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut end = MAX_DESCRIPTION.min(words.len());
    while !words.is_char_boundary(end) {
        end -= 1;
    }
    words[..end].into()
}

/// Takes the status and how far the book is from the user's own store.
pub(crate) fn read_record(own: &RecordFolders, path: &str, book: &mut Book) {
    let Ok(kept) = own.open(path) else { return };
    let share = kept.share_without_notes().or(kept.saved_place().fraction);
    book.progress = Progress::from_record(share.unwrap_or(0.0));
    book.status = ReadingStatus::of_record(kept.status());
    book.pages = kept.pages().unwrap_or(0);
    book.chapter = kept
        .table()
        .str("chapter_title")
        .map_or_else(Box::default, |c| clip(&c));
}

/// The date of the newest file in `folder` that keeps a place, and of the
/// user's own details.
fn record_dates(folder: &Path) -> (i64, i64) {
    let (mut state, mut custom) = (0, 0);
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let date = modified(&entry.path());
        if name == record::CUSTOM_DETAILS {
            custom = date;
        } else if name.starts_with(record::FILE_PREFIX) {
            state = state.max(date);
        }
    }
    (state, custom)
}

/// The book's name in the list, if the file in `folder` is one to list: not a
/// folder, and not a script.
fn book_in(folder: &Path, kind: Kind, file: &Path) -> Option<BookPath> {
    let script = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sh"));
    (kind == Kind::Book && !script)
        .then(|| BookPath::below(folder, file))
        .flatten()
}

/// The files to look through. Fails if the storage is not there, as far as can
/// be told from the books `previous` had.
fn list_files(folder: &Path, previous: &Catalogue) -> Result<Listing, ScanError> {
    let options = Options {
        sort: SortBy::Name,
        flat: true,
        with_stat: true,
        extra_extensions: KASHKOL_LISTS_TOO.map(str::to_owned).into(),
        ..Options::default()
    };
    let listing = book_library::list(folder, &options).map_err(|_| ScanError::Unavailable)?;
    // Storage that has gone can look like an empty folder.
    if listing.items.is_empty()
        && !previous.books.is_empty()
        && fs::read_dir(folder).map_or(true, |mut d| d.next().is_none())
    {
        return Err(ScanError::Unavailable);
    }
    Ok(listing)
}

/// Looks through `folder`. What `previous` knows about unchanged files is kept,
/// unless `rebuild` asks to read every book again. Places, the order of last
/// reading and the user's own details come from the data folder `data`.
pub fn scan(
    folder: &Path,
    data: Option<&Path>,
    previous: &Catalogue,
    rebuild: bool,
    control: &Control,
) -> Result<Scanned, ScanError> {
    control.touch_pause.wait(&control.cancel);
    let listing = list_files(folder, previous)?;
    control.total.store(listing.items.len(), Ordering::Relaxed);
    let mut calibre: HashMap<PathBuf, ListedBook> = CalibreList::open(folder)
        .map(|list| list.books().map(|b| (PathBuf::from(&b.lpath), b)).collect())
        .unwrap_or_default();

    let own = data.map(RecordFolders::own);
    let read_at: HashMap<PathBuf, i64> = data.map_or_else(HashMap::new, |data| {
        reading_data::history(data)
            .into_iter()
            .map(|(book, time)| (book.into(), time))
            .collect()
    });
    if let Some(own) = own.as_ref().filter(|_| !control.names_only) {
        let paths: Vec<PathBuf> = listing.items.iter().map(|e| listing.path(e)).collect();
        let paths = || paths.iter().filter_map(|p| p.to_str());
        own.follow_moves(paths());
        own.copy_records_under_plain_names(paths());
    }

    let mut books = Vec::with_capacity(listing.items.len());
    let (mut failed, mut read) = (Vec::new(), 0);
    for entry in &listing.items {
        if control.cancel.load(Ordering::Relaxed) {
            return Err(ScanError::Cancelled);
        }
        control.done.fetch_add(1, Ordering::Relaxed);
        let file = listing.path(entry);
        let Some(path) = book_in(folder, entry.kind, &file) else {
            continue;
        };
        if let Some(seen) = &control.seen {
            seen.fetch_add(1, Ordering::Relaxed);
        }
        let details = entry.dates;
        let size = details.map_or(0, |d| d.size);
        let changed_at = details.map_or(0, |d| d.modified);
        let name = file.to_str();
        let store = own
            .as_ref()
            .zip(name)
            .and_then(|(own, name)| own.own_folder(name));
        let (state, custom) = store.as_deref().map_or((0, 0), record_dates);
        let listed = calibre.remove(path.as_path());
        let old = previous.position(&path).map(|i| &previous.books[i]);
        let same = old.filter(|o| {
            !rebuild
                && !o.retry
                && (o.size, o.modified, o.custom) == (size, changed_at, custom)
                && o.listed == listed.is_some()
        });
        let mut book = match same {
            Some(old) => old.clone(),
            None => {
                control.touch_pause.wait(&control.cancel);
                let mut book = Book {
                    path: path.clone(),
                    size,
                    modified: changed_at,
                    custom,
                    listed: listed.is_some(),
                    ..Book::default()
                };
                if control.names_only {
                    name_only(&file, listed.as_ref(), &mut book);
                } else {
                    read += 1;
                    control.reads.fetch_add(1, Ordering::Relaxed);
                    let own_details = store
                        .as_deref()
                        .filter(|_| custom != 0)
                        .map(|s| s.join(record::CUSTOM_DETAILS));
                    if !read_details(&file, own_details.as_deref(), listed.as_ref(), &mut book) {
                        failed.push(path.as_path().to_owned());
                    }
                }
                book
            }
        };
        if old.is_some_and(|o| !rebuild && o.record == state) {
            let old = old.map(|o| (o.status, o.progress, o.pages, o.chapter.clone()));
            (book.status, book.progress, book.pages, book.chapter) = old.unwrap_or_default();
        } else {
            (book.status, book.progress, book.pages, book.chapter) = Default::default();
            if let Some((own, name)) = own.as_ref().zip(name).filter(|_| state != 0) {
                control.touch_pause.wait(&control.cancel);
                read_record(own, name, &mut book);
            }
        }
        book.record = state;
        book.read = name
            .and_then(|n| read_at.get(Path::new(&*reading_data::canonical(n))))
            .copied()
            // One read elsewhere without a record counts from its file's date;
            // one never opened comes after all that were.
            .unwrap_or(if book.status == ReadingStatus::Unread {
                0
            } else {
                changed_at
            });
        books.push(book);
    }
    books.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Scanned {
        catalogue: Catalogue { books },
        failed,
        read,
    })
}

/// What is known of a book without opening it.
fn name_only(file: &Path, listed: Option<&ListedBook>, book: &mut Book) {
    let name = from_file_name(file);
    let (title, authors) = match listed {
        Some(listed) if !listed.title.trim().is_empty() => {
            (listed.title.clone(), listed.authors.join("\n"))
        }
        _ => (name.title, name.authors),
    };
    (book.title, book.authors) = (title.into(), authors.into());
    book.retry = true;
}

/// A check running behind the screen. Dropping it stops it.
pub struct Scan {
    pub control: Arc<Control>,
    answer: Receiver<Result<Scanned, ScanError>>,
}

impl Scan {
    /// Starts at low priority; `wake` is called when the answer is there.
    pub fn start(
        folder: PathBuf,
        data: Option<PathBuf>,
        previous: Catalogue,
        rebuild: bool,
        gate: TouchPause,
        wake: impl FnOnce() + Send + 'static,
    ) -> Scan {
        let control = Arc::new(Control {
            touch_pause: gate,
            ..Control::default()
        });
        let shared = control.clone();
        let (sender, answer) = mpsc::channel();
        std::thread::spawn(move || {
            // Linux gives each thread its own niceness.
            #[cfg(target_os = "linux")]
            let _ = rustix::process::nice(crate::BACKGROUND_NICENESS);
            let found = scan(&folder, data.as_deref(), &previous, rebuild, &shared);
            if sender.send(found).is_ok() {
                wake();
            }
        });
        Scan { control, answer }
    }

    pub fn try_take(&self) -> Option<Result<Scanned, ScanError>> {
        self.answer.try_recv().ok()
    }

    pub fn wait(self) -> Result<Scanned, ScanError> {
        self.answer.recv().unwrap_or(Err(ScanError::Cancelled))
    }

    /// Books looked at, and in all; 0 in all while still listing.
    pub fn progress(&self) -> (usize, usize) {
        (
            self.control.done.load(Ordering::Relaxed),
            self.control.total.load(Ordering::Relaxed),
        )
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.control.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(crate) mod tests;
