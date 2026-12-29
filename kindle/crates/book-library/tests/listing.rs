//! Kindle edge cases and disk requests, on a file system held in memory.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, Cursor, ErrorKind};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use book_library::{
    FileSystem, FileType, ListedStatus, Listing, MetadataFolder, Options, Properties,
    PropertiesSource, ReadSeek, ReadingStatus, SortBy, Stat, list_with,
};

#[derive(Clone)]
enum Node {
    Folder(Vec<OsString>),
    File(Vec<u8>, i64),
    Special,
    /// A type the folder read does not report.
    Untyped,
}

#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
struct Requests {
    read_dir: usize,
    stat: usize,
    open: usize,
}

/// Ignores case like FAT.
#[derive(Default)]
struct Memory {
    nodes: HashMap<PathBuf, Node>,
    /// Errors to return, in order, for one operation on one path.
    faults: RefCell<HashMap<(&'static str, PathBuf), Vec<ErrorKind>>>,
    requests: RefCell<Requests>,
}

fn key(path: &Path) -> PathBuf {
    let lower = path.as_os_str().as_bytes().to_ascii_lowercase();
    OsString::from_vec(lower).into()
}

impl Memory {
    fn new() -> Self {
        let mut memory = Memory::default();
        memory.nodes.insert("/".into(), Node::Folder(Vec::new()));
        memory
    }

    fn add(&mut self, path: impl AsRef<Path>, node: Node) {
        let path = path.as_ref();
        let parent = path.parent().unwrap();
        if !self.nodes.contains_key(&key(parent)) {
            self.add(parent, Node::Folder(Vec::new()));
        }
        if let Some(Node::Folder(names)) = self.nodes.get_mut(&key(parent)) {
            names.push(path.file_name().unwrap().to_owned());
        }
        self.nodes.insert(key(path), node);
    }

    fn file(&mut self, path: impl AsRef<Path>, contents: &[u8]) {
        self.add(path, Node::File(contents.to_vec(), 1000));
    }

    fn fail(&self, operation: &'static str, path: &str, errors: &[ErrorKind]) {
        self.faults
            .borrow_mut()
            .insert((operation, path.into()), errors.to_vec());
    }

    fn check(&self, operation: &'static str, path: &Path) -> io::Result<&Node> {
        if let Some(errors) = self.faults.borrow_mut().get_mut(&(operation, path.into()))
            && !errors.is_empty()
        {
            return Err(errors.remove(0).into());
        }
        self.nodes
            .get(&key(path))
            .ok_or_else(|| ErrorKind::NotFound.into())
    }

    fn requests(&self) -> Requests {
        std::mem::take(&mut self.requests.borrow_mut())
    }
}

impl FileSystem for Memory {
    fn read_dir(
        &self,
        path: &Path,
        visit: &mut dyn FnMut(OsString, io::Result<FileType>),
    ) -> io::Result<()> {
        self.requests.borrow_mut().read_dir += 1;
        let Node::Folder(names) = self.check("read_dir", path)? else {
            return Err(ErrorKind::NotADirectory.into());
        };
        for name in names {
            let kind = match &self.nodes[&key(&path.join(name))] {
                Node::Folder(_) => Ok(FileType::Folder),
                Node::File(..) => Ok(FileType::File),
                Node::Special => Ok(FileType::Other),
                Node::Untyped => Err(ErrorKind::Other.into()),
            };
            visit(name.clone(), kind);
        }
        Ok(())
    }

    fn stat(&self, path: &Path) -> io::Result<Stat> {
        self.requests.borrow_mut().stat += 1;
        let (file_type, size, time) = match self.check("stat", path)? {
            Node::Folder(_) => (FileType::Folder, 0, 1000),
            Node::File(contents, time) => (FileType::File, contents.len() as u64, *time),
            Node::Special => (FileType::Other, 0, 0),
            Node::Untyped => (FileType::File, 1, 0),
        };
        Ok(Stat {
            file_type,
            size,
            modified: time,
            accessed: time,
            device: 1,
            inode: 1,
        })
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadSeek>> {
        self.requests.borrow_mut().open += 1;
        match self.check("open", path)? {
            Node::File(contents, _) => Ok(Box::new(Cursor::new(contents.clone()))),
            _ => Err(ErrorKind::IsADirectory.into()),
        }
    }
}

fn run(memory: &Memory, options: &Options) -> Listing {
    list_with(memory, Path::new("/books"), options, &()).unwrap()
}

fn names(listing: &Listing) -> Vec<&[u8]> {
    listing.items.iter().map(|e| e.name.as_bytes()).collect()
}

fn by(sort: SortBy) -> Options {
    Options {
        sort,
        ..Options::default()
    }
}

const DONE: &[u8] =
    b"return {[\"percent_finished\"] = 1, [\"summary\"] = {[\"status\"] = \"complete\"}}";
const HALF: &[u8] = b"return {[\"percent_finished\"] = 0.5}";

#[test]
fn skips_clutter_and_unknown_types() {
    let mut memory = Memory::new();
    for name in [
        "a.epub",
        "._a.epub",
        ".DS_Store",
        ".hidden.epub",
        "notes.sqlite",
    ] {
        memory.file(format!("/books/{name}"), b"x");
    }
    memory.add("/books/pipe.epub", Node::Special);
    memory.add("/books/mystery.epub", Node::Untyped);
    memory.add("/books/orphan.sdr", Node::Folder(Vec::new()));
    memory.add("/books/empty", Node::Folder(Vec::new()));
    let listing = run(&memory, &by(SortBy::Name));
    assert_eq!(names(&listing), [&b"empty"[..], b"a.epub", b"mystery.epub"]);
    assert!(listing.items.iter().all(|e| !e.opened));

    let hidden = Options {
        show_hidden: true,
        ..Options::default()
    };
    assert_eq!(names(&run(&memory, &hidden))[1], b".hidden.epub");
}

#[test]
fn leaves_out_what_vanishes_or_fails() {
    let mut memory = Memory::new();
    for name in ["a.epub", "gone.epub", "bad.epub", "busy.epub"] {
        memory.file(format!("/books/{name}"), b"x");
    }
    memory.fail("stat", "/books/gone.epub", &[ErrorKind::NotFound]);
    memory.fail("stat", "/books/bad.epub", &[ErrorKind::Other]);
    memory.fail("stat", "/books/busy.epub", &[ErrorKind::Interrupted; 3]);
    memory.fail("read_dir", "/books", &[ErrorKind::Interrupted]);
    let listing = run(&memory, &by(SortBy::Size));
    assert_eq!(names(&listing), [&b"a.epub"[..], b"busy.epub"]);
    assert_eq!(listing.skipped, 2);
}

#[test]
fn reports_a_folder_that_cannot_be_read() {
    let mut memory = Memory::new();
    memory.file("/books/sub/a.epub", b"x");
    memory.file("/books/b.epub", b"x");
    for error in [ErrorKind::PermissionDenied, ErrorKind::Interrupted] {
        memory.fail("read_dir", "/books", &[error; 20]);
        let result = list_with(&memory, Path::new("/books"), &Options::default(), &());
        assert_eq!(result.unwrap_err().kind(), error);
    }
    memory.faults.borrow_mut().clear();
    memory.fail("read_dir", "/books/sub", &[ErrorKind::PermissionDenied]);
    let flat = Options {
        flat: true,
        ..Options::default()
    };
    let listing = run(&memory, &flat);
    assert_eq!(names(&listing), [b"b.epub"]);
    assert_eq!(listing.skipped, 1);
}

#[test]
fn falls_back_to_the_backup_of_a_damaged_progress_file() {
    let mut memory = Memory::new();
    let damaged: &[(&str, &[u8])] = &[
        ("empty", b""),
        ("zeroed", &[0; 4096]),
        ("cut", &HALF[..20]),
        ("hollow", b"return {}"),
    ];
    for (name, contents) in damaged {
        memory.file(format!("/books/{name}.epub"), b"x");
        memory.file(format!("/books/{name}.sdr/metadata.epub.lua"), contents);
        memory.file(format!("/books/{name}.sdr/metadata.epub.lua.old"), HALF);
    }
    memory.file("/books/lost.epub", b"x");
    memory.file("/books/lost.sdr/metadata.epub.lua", b"");
    // Without the current file KOReader does not count the book as opened.
    memory.file("/books/backup.epub", b"x");
    memory.file("/books/backup.sdr/metadata.epub.lua.old", HALF);
    memory.fail(
        "open",
        "/books/zeroed.sdr/metadata.epub.lua",
        &[ErrorKind::Interrupted],
    );
    let listing = run(&memory, &by(SortBy::PercentUnopenedLast));
    for entry in &listing.items {
        let name = entry.name.to_str().unwrap();
        match name {
            "backup.epub" => assert_eq!((entry.opened, entry.percent), (false, None)),
            "lost.epub" => assert_eq!((entry.opened, entry.percent), (true, None)),
            _ => assert_eq!((entry.opened, entry.percent), (true, Some(0.5)), "{name}"),
        }
    }
}

#[test]
fn finds_progress_whatever_the_case_of_the_names() {
    let mut memory = Memory::new();
    memory.file("/books/Book.EPUB", b"x");
    memory.file("/books/BOOK.sdr/metadata.epub.lua", DONE);
    let listing = run(&memory, &by(SortBy::Name));
    assert!(listing.items[0].opened);
}

#[test]
fn filters_by_status() {
    let mut memory = Memory::new();
    for name in ["done", "half", "new"] {
        memory.file(format!("/books/{name}.epub"), b"x");
    }
    memory.file("/books/done.sdr/metadata.epub.lua", DONE);
    memory.file("/books/half.sdr/metadata.epub.lua", HALF);
    let options = Options {
        statuses: Some(vec![
            ListedStatus::New,
            ListedStatus::Marked(ReadingStatus::Reading),
        ]),
        ..Options::default()
    };
    assert_eq!(
        names(&run(&memory, &options)),
        [&b"half.epub"[..], b"new.epub"]
    );
}

#[test]
fn orders_odd_dates_and_names_by_value_and_bytes() {
    let mut memory = Memory::new();
    for (name, time) in [
        ("zero", 0),
        ("future", 4_102_444_800),
        ("a", 1000),
        ("b", 1002),
    ] {
        memory.add(format!("/books/{name}.epub"), Node::File(Vec::new(), time));
    }
    let listing = run(&memory, &by(SortBy::DateModified));
    assert_eq!(
        names(&listing),
        [&b"future.epub"[..], b"b.epub", b"a.epub", b"zero.epub"]
    );

    let mut memory = Memory::new();
    let long = "l".repeat(250) + ".epub";
    // Precomposed U+09DF, its decomposition, NFC and NFD, and bytes that are not text.
    let expected: [&[u8]; 8] = [
        long.as_bytes(),
        "ne\u{301}.epub".as_bytes(),
        "né.epub".as_bytes(),
        "پ.epub".as_bytes(),
        "\u{9AF}\u{9BC}.epub".as_bytes(),
        "\u{9B9}.epub".as_bytes(),
        "\u{9DF}.epub".as_bytes(),
        b"\xff\xfe.epub",
    ];
    for name in expected.iter().rev() {
        memory.file(Path::new("/books").join(OsStr::from_bytes(name)), b"x");
    }
    assert_eq!(names(&run(&memory, &by(SortBy::Name))), expected);
}

#[test]
fn takes_properties_from_the_caller_for_unopened_books() {
    struct Titles;
    impl PropertiesSource for Titles {
        fn properties(&self, book: &Path) -> Option<Properties> {
            book.ends_with("z.epub").then(|| Properties {
                title: Some(b"a title".to_vec()),
                ..Properties::default()
            })
        }
    }
    let mut memory = Memory::new();
    memory.file("/books/b.epub", b"x");
    memory.file("/books/z.epub", b"x");
    let listing = list_with(&memory, Path::new("/books"), &by(SortBy::Title), &Titles).unwrap();
    assert_eq!(names(&listing), [b"z.epub", b"b.epub"]);
}

#[test]
fn finds_progress_kept_away_from_the_book() {
    let data = Path::new("/data");
    let sample = b"x".repeat(5000);
    let mut samples = sample[..1024].to_vec();
    samples.extend_from_slice(&sample[1024..2048]);
    samples.extend_from_slice(&sample[4096..]);
    let mut memory = Memory::new();
    for name in ["mirrored", "historic", "none"] {
        memory.file(format!("/books/{name}.epub"), b"x");
    }
    memory.file("/books/hashed.epub", &sample);
    memory.file(
        "/data/docsettings/books/mirrored.sdr/metadata.epub.lua",
        HALF,
    );
    memory.file("/data/history/[#books#] historic.epub.lua", HALF);
    // md5 of the samples above.
    let hash = "73856015ddb9cc1c5c5bc22d57c6a257";
    memory.file(
        format!(
            "/data/hashdocsettings/{}/{hash}.sdr/metadata.epub.lua",
            &hash[..2]
        ),
        HALF,
    );
    for metadata_folder in [
        MetadataFolder::BesideBook,
        MetadataFolder::DataFolder,
        MetadataFolder::ContentHash,
    ] {
        let options = Options {
            metadata_folder,
            data_folder: Some(data.into()),
            ..by(SortBy::PercentUnopenedLast)
        };
        let listing = run(&memory, &options);
        let mut opened: Vec<_> = listing
            .items
            .iter()
            .filter(|e| e.percent == Some(0.5))
            .map(|e| e.name.to_str().unwrap())
            .collect();
        // Equal percentages tie, so only the set is meaningful.
        opened.sort_unstable();
        assert_eq!(opened, ["hashed.epub", "historic.epub", "mirrored.epub"]);
    }
}

/// The numbers quoted for the library. 200 books, 150 of them opened.
#[test]
fn makes_few_requests() {
    let mut memory = Memory::new();
    for i in 0..200 {
        memory.file(format!("/books/{i:03}.epub"), b"x");
        if i < 150 {
            memory.file(format!("/books/{i:03}.sdr/metadata.epub.lua"), HALF);
        }
    }
    let count = |sort| {
        assert_eq!(run(&memory, &by(sort)).items.len(), 200);
        memory.requests()
    };
    let requests = |stat, open| Requests {
        read_dir: 1,
        stat,
        open,
    };
    assert_eq!(count(SortBy::Name), requests(150, 0));
    assert_eq!(count(SortBy::LastRead), requests(350, 0));
    // One look for a pre-2015 file, then one read.
    assert_eq!(count(SortBy::PercentUnopenedLast), requests(150, 150));
}

#[test]
fn handles_thousands_of_entries() {
    let mut memory = Memory::new();
    for i in 0..5000 {
        memory.file(format!("/books/{}.epub", i * 7919 % 5000), b"x");
    }
    for sort in [SortBy::Name, SortBy::NaturalName, SortBy::Size] {
        assert_eq!(run(&memory, &by(sort)).items.len(), 5000);
    }
}
