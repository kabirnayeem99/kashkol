//! What is known about every book, kept in a file so that the list shows at
//! once, and brought up to date behind it.
//!
//! Books and reading data are only read, the latter from Kashkol's own store.
//! A book's file is read again only when its size or date changed.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use book_library::{Kind, Options, SortBy};
use kashkol_services::calibre::{CalibreList, ListedBook};
use reading_data::RecordFolders;

use crate::cover_cache::{custom_props, from_file_name, open_quietly, plain_text};

const MAGIC: &[u8; 4] = b"KKI3";
/// The list before it had descriptions and page counts: read, and each book
/// looked into again.
const OLD_MAGIC: &[u8; 4] = b"KKI2";
/// As much of a description as a row of the list can show.
const MAX_DESCRIPTION: usize = 200;
const MAX_FILE: u64 = 32 << 20;
const MAX_TEXT: usize = 600;
/// How long after a touch the check for changes waits.
const QUIET: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReadingStatus {
    #[default]
    Unread,
    Reading,
    Finished,
    SetAside,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    /// From the books folder.
    pub path: PathBuf,
    pub title: Box<str>,
    /// Separated by ", ".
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
    /// Of the book, in thousandths.
    pub permille: u16,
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

    fn book(&mut self, old: bool) -> Option<Book> {
        let mut book = Book {
            path: PathBuf::from(OsStr::from_bytes(self.bytes()?)),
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
                1 => ReadingStatus::Reading,
                2 => ReadingStatus::Finished,
                3 => ReadingStatus::SetAside,
                _ => ReadingStatus::Unread,
            },
            permille: u16::from_le_bytes(self.number()?),
            custom: i64::from_le_bytes(self.number()?),
            record: i64::from_le_bytes(self.number()?),
            listed: self.number::<1>()?[0] != 0,
            retry: self.number::<1>()?[0] != 0,
            opened: false,
            ..Book::default()
        };
        if old {
            book.retry = true;
        } else {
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
            put(&mut out, book.path.as_os_str().as_bytes());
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
            out.extend_from_slice(&book.permille.to_le_bytes());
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
        let magic = parser.take(4)?;
        let old = magic == OLD_MAGIC;
        if !old && magic != MAGIC {
            return None;
        }
        let count = u32::from_le_bytes(parser.number()?) as usize;
        let mut books = Vec::with_capacity(count.min(data.len() / 32));
        for _ in 0..count {
            books.push(parser.book(old)?);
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
        let written = File::create(&temporary)
            .and_then(|mut f| {
                f.write_all(&self.encode())?;
                f.sync_all()
            })
            .and_then(|()| fs::rename(&temporary, file));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written
    }

    pub fn position(&self, path: &Path) -> Option<usize> {
        self.books
            .binary_search_by(|b| b.path.as_path().cmp(path))
            .ok()
    }

    /// The book to go on with: the one opened last, whatever its mark, unless
    /// it is finished and has not been read since; else one under way.
    pub fn current(&self) -> Option<usize> {
        (0..self.books.len())
            .filter(|&i| self.books[i].opened || self.books[i].status == ReadingStatus::Reading)
            .max_by_key(|&i| self.books[i].read)
    }
}

/// Lets the check for changes wait while the screen is being touched.
#[derive(Clone, Default)]
pub struct TouchPause {
    touched: Arc<Mutex<Option<Instant>>>,
}

impl TouchPause {
    pub fn touched(&self) {
        *self.touched.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    fn wait(&self, cancel: &AtomicBool) {
        while !cancel.load(Ordering::Relaxed) {
            let touched = *self.touched.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(left) = touched.and_then(|t| QUIET.checked_sub(t.elapsed())) else {
                return;
            };
            std::thread::sleep(left.min(Duration::from_millis(50)));
        }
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
    let epub = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("epub"));
    let mut readable = true;
    if epub {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let meta = open_quietly(file)
            .map_err(|e| book_meta::NotSure::Io(e.kind()))
            .and_then(|f| book_meta::read(f, &name));
        match meta {
            Ok(meta) => {
                title = meta.title.filter(|t| !t.trim().is_empty());
                authors = meta.authors.map(|a| a.replace('\n', ", "));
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
            authors.or_else(|| (!listed.authors.is_empty()).then(|| listed.authors.join(", ")));
        if series.is_none() {
            (series, index) = (listed.series.clone(), listed.series_index);
        }
        tags = tags.or_else(|| (!listed.tags.is_empty()).then(|| listed.tags.join("\n")));
    }
    if let Some(custom) = custom {
        let [own_title, own_authors, own_description] = custom_props(custom);
        description = own_description.or(description);
        title = own_title.or(title);
        authors = own_authors.map(|a| a.replace('\n', ", ")).or(authors);
    }
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let named = stem.rsplit_once(" - ").unwrap_or((&stem, ""));
    // A title from the book goes with no author guessed from the file's name.
    let authors = authors.unwrap_or_else(|| match &title {
        Some(_) => String::new(),
        None => named.1.to_owned(),
    });
    book.description = description.map_or_else(Box::default, |d| one_line(&d));
    book.title = clip(title.as_deref().unwrap_or(named.0));
    book.authors = clip(&authors);
    book.series = series.map_or_else(Box::default, |s| clip(&s));
    book.series_index = index.unwrap_or(0.0) as f32;
    book.tags = tags.map_or_else(Box::default, |s| clip(&s));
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
    book.permille = (share.unwrap_or(0.0).clamp(0.0, 1.0) * 1000.0) as u16;
    book.status = match kept.status() {
        Some(reading_data::ReadingStatus::Finished) => ReadingStatus::Finished,
        Some(reading_data::ReadingStatus::SetAside) => ReadingStatus::SetAside,
        _ => ReadingStatus::Reading,
    };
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
        if name == "custom_metadata.lua" {
            custom = date;
        } else if name.starts_with("metadata.") {
            state = state.max(date);
        }
    }
    (state, custom)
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
    let options = Options {
        sort: SortBy::Name,
        flat: true,
        with_stat: true,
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
        own.follow_moves(paths.iter().filter_map(|p| p.to_str()));
    }

    let mut books = Vec::with_capacity(listing.items.len());
    let (mut failed, mut read) = (Vec::new(), 0);
    for entry in &listing.items {
        if control.cancel.load(Ordering::Relaxed) {
            return Err(ScanError::Cancelled);
        }
        control.done.fetch_add(1, Ordering::Relaxed);
        let file = listing.path(entry);
        let script = file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("sh"));
        let (Kind::Book, false, Ok(path)) = (entry.kind, script, file.strip_prefix(folder)) else {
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
        let listed = calibre.remove(path);
        let old = previous.position(path).map(|i| &previous.books[i]);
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
                    path: path.to_owned(),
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
                        .map(|s| s.join("custom_metadata.lua"));
                    if !read_details(&file, own_details.as_deref(), listed.as_ref(), &mut book) {
                        failed.push(path.to_owned());
                    }
                }
                book
            }
        };
        if old.is_some_and(|o| !rebuild && o.record == state) {
            let old = old.map(|o| (o.status, o.permille, o.pages, o.chapter.clone()));
            (book.status, book.permille, book.pages, book.chapter) = old.unwrap_or_default();
        } else {
            (book.status, book.permille, book.pages, book.chapter) = Default::default();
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
            (listed.title.clone(), listed.authors.join(", "))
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
            let _ = rustix::process::nice(10);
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
pub(crate) mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("kashkol-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_first_look_opens_no_book_and_the_next_reads_them() {
        let folder = folder("quick");
        fs::write(folder.join("A Tale - Someone.epub"), "not a zip").unwrap();
        let control = Control {
            names_only: true,
            ..Control::default()
        };
        let quick = scan(&folder, None, &Catalogue::default(), false, &control)
            .ok()
            .unwrap();
        let book = &quick.catalogue.books[0];
        assert_eq!((&*book.title, &*book.authors), ("A Tale", "Someone"));
        assert_eq!(quick.read, 0);
        assert_eq!(run(&folder, &quick.catalogue, false).read, 1);
    }

    fn run(folder: &Path, previous: &Catalogue, rebuild: bool) -> Scanned {
        scan(
            folder,
            Some(&folder.join("data")),
            previous,
            rebuild,
            &Control::default(),
        )
        .ok()
        .unwrap()
    }

    #[test]
    fn only_changed_books_are_read_again() {
        let dir = folder("scan");
        fs::create_dir_all(dir.join("বই")).unwrap();
        fs::write(dir.join("A.epub"), "broken").unwrap();
        fs::write(dir.join("বই/গল্প - লেখক.pdf"), "x").unwrap();
        fs::write(dir.join("shortcut.sh"), "x").unwrap();
        let own = RecordFolders::own(&dir.join("data"));
        let kept = own
            .own_folder(dir.join("A.epub").to_str().unwrap())
            .unwrap();
        fs::create_dir_all(&kept).unwrap();
        fs::write(
            kept.join("metadata.epub.lua"),
            r#"return { ["percent_finished"] = 0.25, ["summary"] = { ["status"] = "reading" } }"#,
        )
        .unwrap();
        let first = run(&dir, &Catalogue::default(), false);
        assert_eq!(first.read, 2);
        assert_eq!(first.failed, [PathBuf::from("A.epub")]);
        let a = &first.catalogue.books[0];
        assert_eq!(
            (&*a.title, a.status, a.permille),
            ("A", ReadingStatus::Reading, 250)
        );
        let b = &first.catalogue.books[1];
        assert_eq!((&*b.title, &*b.authors), ("গল্প", "লেখক"));
        assert_eq!(first.catalogue.current(), Some(0));

        let again = run(&dir, &first.catalogue, false);
        assert_eq!(again.read, 0);
        assert_eq!(run(&dir, &first.catalogue, true).read, 2);
        fs::write(dir.join("A.epub"), "broken, longer").unwrap();
        assert_eq!(run(&dir, &first.catalogue, false).read, 1);
        fs::remove_file(dir.join("A.epub")).unwrap();
        assert_eq!(run(&dir, &first.catalogue, false).catalogue.books.len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn calibre_names_the_books_on_its_list() {
        let dir = folder("listed");
        fs::write(dir.join("x.epub"), "x").unwrap();
        fs::write(
            dir.join("metadata.calibre"),
            r#"[{"lpath":"x.epub","title":"Real Title","authors":["One","Two"],
                "series":"S","series_index":2,"tags":["t1","t2"]}]"#,
        )
        .unwrap();
        let first = run(&dir, &Catalogue::default(), false);
        let x = &first.catalogue.books[0];
        assert_eq!((&*x.title, &*x.authors), ("Real Title", "One, Two"));
        // What the user set comes before it.
        let own = RecordFolders::own(&dir.join("data"))
            .own_folder(dir.join("x.epub").to_str().unwrap())
            .unwrap();
        fs::create_dir_all(&own).unwrap();
        fs::write(
            own.join("custom_metadata.lua"),
            r#"return { ["custom_props"] = { ["title"] = "Mine" } }"#,
        )
        .unwrap();
        let mine = run(&dir, &first.catalogue, false);
        assert_eq!(&*mine.catalogue.books[0].title, "Mine");
        assert_eq!(&*mine.catalogue.books[0].authors, "One, Two");
        fs::remove_dir_all(&own).unwrap();
        assert_eq!((&*x.series, x.series_index, &*x.tags), ("S", 2.0, "t1\nt2"));
        fs::write(dir.join("metadata.calibre"), "[]").unwrap();
        let again = run(&dir, &first.catalogue, false);
        assert_eq!((&*again.catalogue.books[0].title, again.read), ("x", 1));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_folder_keeps_the_saved_list() {
        let dir = folder("gone");
        fs::write(dir.join("a.pdf"), "x").unwrap();
        let first = run(&dir, &Catalogue::default(), false);
        fs::remove_file(dir.join("a.pdf")).unwrap();
        // Emptied, as under a mount that has gone.
        let result = scan(&dir, None, &first.catalogue, false, &Control::default());
        assert!(matches!(result, Err(ScanError::Unavailable)));
        fs::remove_dir_all(&dir).unwrap();
        let result = scan(&dir, None, &first.catalogue, false, &Control::default());
        assert!(matches!(result, Err(ScanError::Unavailable)));
    }

    #[test]
    fn the_saved_list_comes_back_and_a_damaged_one_does_not() {
        let dir = folder("saved");
        let book = Book {
            path: "d/নাম.epub".into(),
            title: "নাম".into(),
            tags: "a\nb".into(),
            chapter: "One".into(),
            size: 5,
            read: -3,
            status: ReadingStatus::SetAside,
            permille: 1000,
            retry: true,
            ..Book::default()
        };
        let catalogue = Catalogue { books: vec![book] };
        let file = dir.join("list.kki");
        catalogue.save(&file).unwrap();
        assert_eq!(Catalogue::load(&file), catalogue);
        let data = catalogue.encode();
        for end in 0..data.len() {
            assert!(Catalogue::parse(&data[..end]).is_none(), "{end}");
        }
        // A full disk or a missing folder leaves no half file.
        assert!(catalogue.save(&dir.join("no/list.kki")).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn five_thousand_books_on_disk() {
        let dir = folder("many");
        for i in 0..5000 {
            fs::write(dir.join(format!("Book {i} - Author {}.epub", i % 300)), "x").unwrap();
        }
        let started = Instant::now();
        let first = run(&dir, &Catalogue::default(), false);
        let cold = started.elapsed();
        let started = Instant::now();
        let again = run(&dir, &first.catalogue, false);
        let warm = started.elapsed();
        assert_eq!(
            (first.read, again.read, again.catalogue.books.len()),
            (5000, 0, 5000)
        );
        let file = dir.join("list.kki");
        first.catalogue.save(&file).unwrap();
        let started = Instant::now();
        assert_eq!(Catalogue::load(&file).books.len(), 5000);
        println!(
            "5000 books: first {cold:?}, again {warm:?}, saved list {:?}, {} bytes",
            started.elapsed(),
            fs::metadata(&file).unwrap().len()
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
