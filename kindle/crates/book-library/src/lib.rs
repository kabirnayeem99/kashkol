//! Lists a folder of books as KOReader's file browser does, with as few disk
//! requests as possible. Nothing is ever written.
//!
//! Memory, for names of `n` bytes: a returned entry takes under 100 bytes plus
//! its name. While listing and sorting, allow 500 bytes plus `7n` per entry,
//! and 8 KiB more in the title, author, series and keyword orders. One progress
//! file at a time is held, at most 4 MiB.

mod books;
mod fs;
mod order;
mod sidecar;

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use luadata::{Table, Value};

pub use fs::{Disk, FileSystem, FileType, ReadSeek, Stat};
pub use koreader_files::highlight::ReadingStatus;
pub use sidecar::MetadataFolder;

use crate::fs::retry;
use crate::order::{Key, less, lua_sort, natural_key};
use crate::sidecar::{Book, Folder, Names, Sidecars};

/// Deepest folder the flat view descends into.
const MAX_DEPTH: usize = 32;
/// Longest title, author list, series or keyword list that is compared.
const MAX_PROPERTY: usize = 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Name,
    NaturalName,
    LastRead,
    DateModified,
    Size,
    Type,
    PercentUnopenedFirst,
    PercentUnopenedLast,
    PercentFinishedLast,
    Title,
    Authors,
    Series,
    Keywords,
    Rating,
}

impl SortBy {
    /// Orders that also arrange folders, and so can mix them with books.
    fn includes_folders(self) -> bool {
        use SortBy::*;
        matches!(self, Name | NaturalName | LastRead | DateModified)
    }

    fn needs_stat(self) -> bool {
        use SortBy::*;
        matches!(self, LastRead | DateModified | Size)
    }

    fn needs_properties(self) -> bool {
        use SortBy::*;
        matches!(self, Title | Authors | Series | Keywords | Rating)
    }

    fn needs_progress(self) -> bool {
        use SortBy::*;
        matches!(
            self,
            PercentUnopenedFirst | PercentUnopenedLast | PercentFinishedLast | Rating
        )
    }
}

/// What KOReader's file browser tells of a book and filters by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListedStatus {
    /// Never opened.
    New,
    /// What its reading record says.
    Marked(ReadingStatus),
    /// A status KOReader knows but no filter offers.
    Other,
}

/// What the browser is set to show. The default is KOReader's default.
#[derive(Clone, Debug)]
pub struct Options {
    pub sort: SortBy,
    pub reverse: bool,
    /// Folders and books in one order, where the order allows it.
    pub mixed: bool,
    /// Books from all subfolders, without the folders.
    pub flat: bool,
    pub show_hidden: bool,
    pub show_unsupported: bool,
    /// KOReader's `DALPHA_SORT_CASE_INSENSITIVE`. Only ASCII letters fold.
    pub case_insensitive: bool,
    /// Extensions the user associated with a document viewer.
    pub extra_extensions: Vec<String>,
    /// Only books with one of these statuses, when set.
    pub statuses: Option<Vec<ListedStatus>>,
    pub metadata_folder: MetadataFolder,
    /// KOReader's data folder, needed for progress files kept away from books.
    pub data_folder: Option<PathBuf>,
    /// Report sizes and dates even when the order does not need them.
    pub with_stat: bool,
    /// Report percent and status even when the order does not need them.
    pub with_progress: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            sort: SortBy::Name,
            reverse: false,
            mixed: false,
            flat: false,
            show_hidden: false,
            show_unsupported: false,
            case_insensitive: true,
            extra_extensions: Vec::new(),
            statuses: None,
            metadata_folder: MetadataFolder::BesideBook,
            data_folder: None,
            with_stat: false,
            with_progress: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Book,
}

/// Size in bytes and times in seconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileDates {
    pub size: u64,
    pub modified: i64,
    pub accessed: i64,
}

#[derive(Debug)]
pub struct FolderItem {
    pub name: Box<OsStr>,
    folder: u32,
    pub kind: Kind,
    pub opened: bool,
    /// Present when the order or the options asked for it.
    pub dates: Option<FileDates>,
    /// From 0 to 1, when progress was read and the book has it.
    pub percent: Option<f64>,
    /// Present when progress was read, and always [`ListedStatus::New`] if unopened.
    pub status: Option<ListedStatus>,
}

#[derive(Debug)]
pub struct Listing {
    pub items: Vec<FolderItem>,
    folders: Vec<PathBuf>,
    /// Entries left out because the system could not describe them.
    pub skipped: usize,
    /// The order contradicted itself, where KOReader raises an error.
    pub inconsistent_order: bool,
}

impl Listing {
    pub fn path(&self, entry: &FolderItem) -> PathBuf {
        self.folders[entry.folder as usize].join(&*entry.name)
    }
}

/// Metadata of a book, as needed by the title, author, series and keyword orders.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Properties {
    pub title: Option<Vec<u8>>,
    pub authors: Option<Vec<u8>>,
    pub series: Option<Vec<u8>>,
    pub series_index: Option<f64>,
    pub keywords: Option<Vec<u8>>,
}

/// Supplies metadata that no progress file holds, which KOReader gets by
/// opening the book.
pub trait PropertiesSource {
    fn properties(&self, book: &Path) -> Option<Properties>;
}

/// Knows no book, so unopened ones sort by file name.
impl PropertiesSource for () {
    fn properties(&self, _: &Path) -> Option<Properties> {
        None
    }
}

/// Lists a folder. `folder` should be spelled as KOReader spells it, since
/// progress files kept away from books are named after it.
pub fn list(folder: &Path, options: &Options) -> io::Result<Listing> {
    list_with(&Disk, folder, options, &())
}

pub fn list_with(
    fs: &dyn FileSystem,
    folder: &Path,
    options: &Options,
    source: &dyn PropertiesSource,
) -> io::Result<Listing> {
    let sidecars = Sidecars::new(fs, options.metadata_folder, options.data_folder.as_deref())?;
    let mut scan = Scan {
        fs,
        options,
        source,
        sidecars,
        folders: Vec::new(),
        subfolders: Vec::new(),
        books: Vec::new(),
        skipped: 0,
    };
    scan.folder(folder, &mut Vec::new())?;

    let Scan {
        mut subfolders,
        mut books,
        folders,
        skipped,
        ..
    } = scan;
    let sort = options.sort;
    let mut consistent = true;
    if options.mixed && sort.includes_folders() {
        subfolders.append(&mut books);
        consistent &= arrange(&mut subfolders, sort, options, options.reverse);
    } else {
        consistent &= arrange(&mut books, sort, options, options.reverse);
        // Orders that say nothing about folders leave them by name, never reversed.
        consistent &= if sort.includes_folders() {
            arrange(&mut subfolders, sort, options, options.reverse)
        } else {
            arrange(&mut subfolders, SortBy::Name, options, false)
        };
        subfolders.append(&mut books);
    }
    let mut items: Vec<FolderItem> = subfolders.into_iter().map(|found| found.entry).collect();
    items.shrink_to_fit();
    Ok(Listing {
        items,
        folders,
        skipped,
        inconsistent_order: !consistent,
    })
}

// Keeps the memory bound above true on the Kindle.
#[cfg(target_pointer_width = "32")]
const _: () = assert!(size_of::<Found>() <= 88 && size_of::<Key>() <= 48);

struct Found {
    entry: FolderItem,
    rating: f64,
    properties: Option<Box<Properties>>,
}

fn arrange(found: &mut Vec<Found>, sort: SortBy, options: &Options, reverse: bool) -> bool {
    let mut keyed: Vec<(Key, Found)> = std::mem::take(found)
        .into_iter()
        .map(|f| (sort_key(&f, sort, options.case_insensitive), f))
        .collect();
    let consistent = lua_sort(&mut keyed, &|a, b| {
        if reverse {
            less(&b.0, &a.0)
        } else {
            less(&a.0, &b.0)
        }
    });
    found.extend(keyed.into_iter().map(|(_, f)| f));
    consistent
}

fn sort_key(found: &Found, sort: SortBy, case_insensitive: bool) -> Key {
    let entry = &found.entry;
    // What KOReader compares: folder names carry a slash.
    let name = entry.name.as_bytes();
    let text = match entry.kind {
        Kind::Folder => [name, b"/"].concat(),
        Kind::Book => name.to_vec(),
    };
    let fold = |bytes: &[u8]| -> Box<[u8]> {
        if case_insensitive {
            bytes.to_ascii_lowercase().into()
        } else {
            bytes.into()
        }
    };
    let dates = entry.dates.unwrap_or(FileDates {
        size: 0,
        modified: 0,
        accessed: 0,
    });
    // KOReader rounds down to two decimals before comparing.
    const HUNDREDTHS: f64 = 100.0;
    /// Puts a book set aside before those that were never opened or are at 0.
    const SET_ASIDE_PERCENT: f64 = -0.01;
    let rounded = |p: f64| (p * HUNDREDTHS).floor() / HUNDREDTHS;
    let properties = found.properties.as_deref();
    let title = || {
        let title = properties.and_then(|p| p.title.as_deref());
        fold(capped(title.unwrap_or(books::stem(name))))
    };
    let group = |value: Option<&[u8]>, index: Option<f64>| {
        // U+FFFF sorts books without the property last.
        let group = capped(value.unwrap_or("\u{FFFF}".as_bytes()));
        Key::Group {
            group: group.into(),
            folded_group: fold(group),
            index,
            title: title(),
        }
    };
    match sort {
        SortBy::Name => Key::Text(fold(&text)),
        SortBy::NaturalName => Key::Natural {
            key: natural_key(&text),
            text: text.into(),
        },
        SortBy::LastRead => Key::Time(dates.accessed),
        SortBy::DateModified => Key::Time(dates.modified),
        SortBy::Size => Key::Size(dates.size),
        SortBy::Type => Key::Type {
            suffix: books::suffix(&text).into(),
            folded_suffix: fold(books::suffix(&text)),
            text: fold(&text),
        },
        SortBy::PercentUnopenedFirst | SortBy::PercentUnopenedLast => Key::Percent {
            opened: entry.opened,
            percent: rounded(entry.percent.unwrap_or(0.0)),
            text: fold(&text),
            unopened_first: sort == SortBy::PercentUnopenedFirst,
        },
        SortBy::PercentFinishedLast => Key::FinishedLast {
            percent: match entry.status {
                Some(ListedStatus::Marked(ReadingStatus::Finished)) => 1.0,
                Some(ListedStatus::Marked(ReadingStatus::SetAside)) => SET_ASIDE_PERCENT,
                _ => rounded(entry.percent.unwrap_or(-1.0)),
            },
            key: natural_key(&text),
            text: text.into(),
        },
        SortBy::Title => Key::Title(title()),
        SortBy::Authors => group(properties.and_then(|p| p.authors.as_deref()), None),
        SortBy::Series => group(
            properties.and_then(|p| p.series.as_deref()),
            properties.and_then(|p| p.series_index),
        ),
        SortBy::Keywords => group(properties.and_then(|p| p.keywords.as_deref()), None),
        SortBy::Rating => Key::Rating {
            rating: found.rating,
            title: title(),
        },
    }
}

fn capped(value: &[u8]) -> &[u8] {
    &value[..value.len().min(MAX_PROPERTY)]
}

struct Scan<'a> {
    fs: &'a dyn FileSystem,
    options: &'a Options,
    source: &'a dyn PropertiesSource,
    sidecars: Sidecars<'a>,
    folders: Vec<PathBuf>,
    subfolders: Vec<Found>,
    books: Vec<Found>,
    skipped: usize,
}

type Child = (OsString, io::Result<FileType>);

impl Scan<'_> {
    fn read_folder(&self, path: &Path) -> io::Result<Vec<Child>> {
        // An interrupted read cannot be resumed, so it starts over.
        retry(|| {
            let mut children = Vec::new();
            self.fs.read_dir(path, &mut |name, file_type| {
                children.push((name, file_type));
            })?;
            Ok(children)
        })
    }

    fn stat(&self, path: &Path) -> io::Result<Stat> {
        retry(|| self.fs.stat(path))
    }

    fn folder(&mut self, path: &Path, above: &mut Vec<PathBuf>) -> io::Result<()> {
        let children = self.read_folder(path)?;
        let mut names = Names::default();
        for (name, _) in &children {
            names.note(name.as_bytes());
        }
        let folder = self.sidecars.folder(path, names)?;
        let index = self.folders.len() as u32;
        self.folders.push(path.to_owned());

        for (name, file_type) in children {
            let bytes = name.as_bytes();
            if !self.options.show_hidden && bytes.starts_with(b".") {
                continue;
            }
            let child = path.join(&name);
            let mut stat = None;
            let mut is_link = false;
            let file_type = match file_type {
                Ok(FileType::File) => FileType::File,
                Ok(FileType::Folder) => FileType::Folder,
                Ok(FileType::Other) => continue,
                // Ask again, following links.
                Ok(FileType::Symlink) | Err(_) => match self.stat(&child) {
                    Ok(found) => {
                        is_link = matches!(file_type, Ok(FileType::Symlink));
                        stat = Some(found);
                        found.file_type
                    }
                    Err(_) => {
                        self.skipped += 1;
                        continue;
                    }
                },
            };
            match file_type {
                FileType::Folder if !books::is_excluded_folder(bytes) => {
                    if !self.options.flat {
                        self.add_folder(name, &child, index, stat);
                    } else if !(is_link && self.loops(stat, path, above)) && above.len() < MAX_DEPTH
                    {
                        above.push(path.to_owned());
                        // Like KOReader, leave out a subfolder that cannot be read.
                        if self.folder(&child, above).is_err() {
                            self.skipped += 1;
                        }
                        above.pop();
                    } else {
                        self.skipped += 1;
                    }
                }
                FileType::File if !books::is_excluded_file(bytes) => {
                    self.add_book(&folder, name, &child, index, stat);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether a linked folder leads back to one being listed.
    fn loops(&self, target: Option<Stat>, parent: &Path, above: &[PathBuf]) -> bool {
        let Some(target) = target else { return false };
        above
            .iter()
            .map(PathBuf::as_path)
            .chain([parent])
            .any(|ancestor| {
                self.stat(ancestor)
                    .is_ok_and(|a| (a.device, a.inode) == (target.device, target.inode))
            })
    }

    fn add_folder(&mut self, name: OsString, path: &Path, folder: u32, stat: Option<Stat>) {
        let mut dates = None;
        if self.options.sort.needs_stat() && self.options.sort.includes_folders() {
            match stat.map_or_else(|| self.stat(path), Ok) {
                Ok(stat) => dates = Some(dates_of(&stat)),
                Err(_) => {
                    self.skipped += 1;
                    return;
                }
            }
        }
        self.subfolders.push(Found {
            entry: FolderItem {
                name: name.into_boxed_os_str(),
                folder,
                kind: Kind::Folder,
                opened: false,
                dates,
                percent: None,
                status: None,
            },
            rating: 0.0,
            properties: None,
        });
    }

    fn add_book(
        &mut self,
        folder: &Folder,
        name: OsString,
        path: &Path,
        index: u32,
        stat: Option<Stat>,
    ) {
        let options = self.options;
        let supported =
            options.show_unsupported || books::is_book(name.as_bytes(), &options.extra_extensions);
        let sort = options.sort;
        let read = sort.needs_progress()
            || sort.needs_properties()
            || options.statuses.is_some()
            || options.with_progress;

        let wanted_stat = sort.needs_stat() || options.with_stat;
        // Hashing reads the book, which would change the access time reported.
        let stat = stat.or_else(|| {
            (wanted_stat && self.sidecars.reads_books())
                .then(|| self.stat(path).ok())
                .flatten()
        });
        let book = Book::new(path);
        let mut table = None;
        let opened = if read || !supported {
            const KEYS: &[&str] = &[
                "percent_finished",
                "summary",
                "doc_props",
                "stats",
                "provider",
            ];
            let found = self.sidecars.open(folder, &book, KEYS);
            let opened = found.is_some();
            table = found.and_then(|f| f.table);
            opened
        } else {
            self.sidecars.has_been_opened(folder, &book)
        };
        // A viewer chosen for this one file makes it a book.
        if !supported && table.as_ref().is_none_or(|t| t.get("provider").is_none()) {
            return;
        }

        let summary = table
            .as_ref()
            .and_then(|t| t.get("summary"))
            .and_then(Value::as_table);
        let status = read.then(|| status_of(opened, summary));
        if let (Some(wanted), Some(status)) = (&options.statuses, status)
            && !wanted.contains(&status)
        {
            return;
        }
        let rating = summary
            .and_then(|s| s.get("rating"))
            .and_then(Value::as_number)
            .unwrap_or(0.0);
        let percent = table
            .as_ref()
            .and_then(|t| t.get("percent_finished"))
            .and_then(Value::as_number);

        let mut dates = None;
        if wanted_stat {
            match stat.map_or_else(|| self.stat(path), Ok) {
                Ok(stat) => dates = Some(dates_of(&stat)),
                // Gone since the folder was read, or unreadable.
                Err(_) => {
                    self.skipped += 1;
                    return;
                }
            }
        }
        let properties = sort
            .needs_properties()
            .then(|| Box::new(self.properties(folder, &book, table.as_ref())));
        self.books.push(Found {
            entry: FolderItem {
                name: name.into_boxed_os_str(),
                folder: index,
                kind: Kind::Book,
                opened,
                dates,
                percent,
                status,
            },
            rating,
            properties,
        });
    }

    /// `BookInfo:getDocProps` without CoverBrowser's cache.
    fn properties(&mut self, folder: &Folder, book: &Book, table: Option<&Table>) -> Properties {
        let custom = self
            .sidecars
            .custom_metadata(folder, book, &["custom_props", "doc_props"]);
        let part = |t: Option<&Table>, key: &str| {
            t.and_then(|t| t.get(key))
                .and_then(Value::as_table)
                .cloned()
        };
        let stored = part(table, "doc_props")
            .map(|t| properties_in(&t))
            .or_else(|| {
                // Books last opened before 2017 only have statistics.
                let stats = part(table, "stats")?;
                let pages = stats.get("pages").and_then(Value::as_number);
                (pages != Some(0.0)).then(|| split_series(properties_in(&stats)))
            })
            .or_else(|| part(custom.as_ref(), "doc_props").map(|t| properties_in(&t)))
            .or_else(|| self.source.properties(book.path))
            .unwrap_or_default();
        let changed = part(custom.as_ref(), "custom_props")
            .map(|t| properties_in(&t))
            .unwrap_or_default();
        Properties {
            title: changed.title.or(stored.title),
            authors: changed.authors.or(stored.authors),
            series: changed.series.or(stored.series),
            series_index: changed.series_index.or(stored.series_index),
            keywords: changed.keywords.or(stored.keywords),
        }
    }
}

fn properties_in(table: &Table) -> Properties {
    let text = |key: &str| {
        table
            .get(key)
            .and_then(Value::as_bytes)
            .map(|v| capped(v).to_vec())
    };
    let series_index = table.get("series_index").and_then(|v| {
        v.as_number()
            .or_else(|| std::str::from_utf8(v.as_bytes()?).ok()?.trim().parse().ok())
    });
    Properties {
        title: text("title"),
        authors: text("authors"),
        series: text("series"),
        series_index,
        keywords: text("keywords"),
    }
}

/// Old statistics keep the series number in the name, as in `Name #3`.
fn split_series(mut properties: Properties) -> Properties {
    for value in [
        &mut properties.title,
        &mut properties.authors,
        &mut properties.series,
        &mut properties.keywords,
    ] {
        value.take_if(|v| v.is_empty());
    }
    if let Some(series) = &mut properties.series
        && let Some(mark) = series.windows(2).rposition(|w| w == b" #")
        && let number = &series[mark + 2..]
        && number.first().is_some_and(u8::is_ascii_digit)
        && number.iter().all(|c| c.is_ascii_digit() || *c == b'.')
        && let Some(index) = std::str::from_utf8(number)
            .ok()
            .and_then(|n| n.parse().ok())
    {
        properties.series_index = Some(index);
        series.truncate(mark);
    }
    properties
}

fn status_of(opened: bool, summary: Option<&Table>) -> ListedStatus {
    if !opened {
        return ListedStatus::New;
    }
    match summary
        .and_then(|s| s.get("status"))
        .and_then(Value::as_bytes)
    {
        Some(b"new") => ListedStatus::New,
        Some(b"all" | b"deleted") => ListedStatus::Other,
        word => ListedStatus::Marked(
            word.and_then(|w| std::str::from_utf8(w).ok())
                .and_then(ReadingStatus::from_koreader)
                .unwrap_or(ReadingStatus::Reading),
        ),
    }
}

fn dates_of(stat: &Stat) -> FileDates {
    FileDates {
        size: stat.size,
        modified: stat.modified,
        accessed: stat.accessed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_a_record_mean_what_they_did() {
        let told = |word: &str| {
            let record = format!("return {{ [\"status\"] = \"{word}\" }}");
            let summary = luadata::parse(record.as_bytes()).expect("a record").table;
            status_of(true, Some(&summary))
        };
        for (word, status) in [
            ("reading", ReadingStatus::Reading),
            ("complete", ReadingStatus::Finished),
            ("abandoned", ReadingStatus::SetAside),
            ("odd", ReadingStatus::Reading),
        ] {
            assert_eq!(told(word), ListedStatus::Marked(status), "{word}");
        }
        assert_eq!(told("new"), ListedStatus::New);
        assert_eq!(told("all"), ListedStatus::Other);
        assert_eq!(told("deleted"), ListedStatus::Other);
        assert_eq!(status_of(false, None), ListedStatus::New);
    }
}
