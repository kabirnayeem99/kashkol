//! A Kindle that is a disk, with KOReader and no Kashkol

use kashkol_core::{list_usb_books, read_progress_from_usb, ProgressReport};
use kashkol_library::{Library, ReadingStatus};
use std::fs;
use std::path::{Path, PathBuf};

struct Kindle {
    dir: tempfile::TempDir,
    library: Library,
}

impl Kindle {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("Books")).unwrap();
        Self { dir, library }
    }

    fn disk(&self) -> PathBuf {
        self.dir.path().join("Kindle")
    }

    fn put(&self, place: &str, contents: &str) {
        let path = self.disk().join(place);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// A book in the library, under the name it has on the Kindle too
    fn book(&self, name: &str, contents: &str) -> i64 {
        let file = self.dir.path().join(name);
        fs::write(&file, contents).unwrap();
        self.library.add(file).unwrap().book_id
    }

    fn progress_of(&self, id: i64) -> Option<f64> {
        self.library.book(id).unwrap().reading.progress.map(|p| p.0)
    }
}

fn record(progress: u32) -> String {
    format!(
        r#"return {{ ["percent_finished"] = 0.{progress}, ["summary"] = {{ ["status"] = "complete" }},
        ["annotations"] = {{ {{ ["drawer"] = "lighten", ["text"] = "words", ["pos0"] = "/a.0", ["pos1"] = "/a.5" }} }} }}"#
    )
}

fn all_of(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(all_of(&path));
        } else {
            found.push((path.clone(), fs::read(&path).unwrap()));
        }
    }
    found.sort();
    found
}

#[test]
fn koreader_records_are_read_from_all_three_places() {
    let kindle = Kindle::new();
    let beside = kindle.book("A - X.epub", "x");
    let by_path = kindle.book("B - Y.epub", "y");
    let by_hash = kindle.book("C - Z.epub", "z");
    let unopened = kindle.book("D - W.epub", "w");
    kindle.put("books/A - X.epub", "x");
    kindle.put("documents/B - Y.epub", "y");
    kindle.put("books/Urdu/C - Z.epub", "z");
    kindle.put("books/D - W.epub", "w");
    kindle.put("books/A - X.sdr/metadata.epub.lua", &record(20));
    kindle.put(
        "koreader/docsettings/mnt/us/documents/B - Y.sdr/metadata.epub.lua",
        &record(30),
    );
    // By the file's partial MD5, which for so small a file is that of "z"
    kindle.put(
        "koreader/hashdocsettings/fb/fbade9e36a3f36d3d676c1b808451dd7.sdr/metadata.epub.lua",
        &record(40),
    );
    let before = all_of(&kindle.disk());

    let report = read_progress_from_usb(&kindle.library, &kindle.disk()).unwrap();

    assert_eq!(report.updated.len(), 3, "{report:?}");
    assert_eq!(
        [beside, by_path, by_hash, unopened].map(|id| kindle.progress_of(id)),
        [Some(20.0), Some(30.0), Some(40.0), None]
    );
    let book = kindle.library.book(by_hash).unwrap();
    assert_eq!(book.reading.status, ReadingStatus::Finished);
    assert_eq!(book.highlight_count, 1);
    assert_eq!(all_of(&kindle.disk()), before);
}

#[test]
fn a_disk_without_koreader_is_left_alone() {
    let kindle = Kindle::new();
    let id = kindle.book("A - X.epub", "x");
    kindle.put("documents/A - X.epub", "x");
    kindle.put("documents/A - X.sdr/metadata.epub.lua", &record(20));
    let report = read_progress_from_usb(&kindle.library, &kindle.disk()).unwrap();
    assert_eq!(report, ProgressReport::default());
    assert_eq!(kindle.progress_of(id), None);
}

#[test]
fn calibres_list_names_a_book_and_its_path_stays_whole() {
    let kindle = Kindle::new();
    kindle.put("books/inbox/1.epub", "x");
    kindle.put("books/inbox/1.sdr/metadata.epub.lua", &record(20));
    kindle.put("koreader/settings.reader.lua", "return {}");
    kindle.put(
        "books/metadata.calibre",
        r#"[{"lpath": "inbox/1.epub", "uuid": "u", "title": "A Name", "authors": ["Writer"]}]"#,
    );
    let found = kashkol_koreader::read_kindle_disk(&kindle.disk());
    let [book] = found.as_slice() else {
        panic!("{found:?}")
    };
    assert_eq!(book.book.path, "books/inbox/1.epub");
    assert_eq!(book.book.title, "A Name");
}

/// 5000 bytes that differ from the others only at `at`
fn long_book(at: usize, byte: char) -> String {
    let mut text = "a".repeat(5000);
    text.replace_range(at..=at, &byte.to_string());
    text
}

#[test]
fn a_renamed_book_is_known_by_its_contents() {
    let kindle = Kindle::new();
    let id = kindle.book("A - X.epub", &long_book(10, 'b'));
    kindle.put("koreader/settings.reader.lua", "return {}");
    kindle.put("books/from a catalogue.epub", &long_book(10, 'b'));
    kindle.put("books/from a catalogue.sdr/metadata.epub.lua", &record(20));
    let report = read_progress_from_usb(&kindle.library, &kindle.disk()).unwrap();
    assert_eq!((report.updated.len(), report.unknown), (1, 0), "{report:?}");
    assert_eq!(kindle.progress_of(id), Some(20.0));
}

#[test]
fn contents_that_two_books_share_tell_nothing() {
    let kindle = Kindle::new();
    // KOReader's partial MD5 does not read byte 3000, so both have the same
    let ids = [
        kindle.book("A - X.epub", &long_book(3000, 'b')),
        kindle.book("B - Y.epub", &long_book(3000, 'c')),
    ];
    kindle.put("koreader/settings.reader.lua", "return {}");
    kindle.put("books/copy.epub", &long_book(3000, 'd'));
    kindle.put("books/copy.sdr/metadata.epub.lua", &record(20));
    let report = read_progress_from_usb(&kindle.library, &kindle.disk()).unwrap();
    assert_eq!((report.updated.len(), report.unknown), (0, 1), "{report:?}");
    assert_eq!(ids.map(|id| kindle.progress_of(id)), [None, None]);
}

#[test]
fn books_on_the_disk_are_known_by_name_or_contents() {
    let kindle = Kindle::new();
    let by_name = kindle.book("A - X.epub", "x");
    let by_contents = kindle.book("B - Y.pdf", "the same words");
    kindle.put("books/A - X.epub", "changed since");
    kindle.put("documents/renamed.pdf", "the same words");
    kindle.put("books/New - Someone.pdf", "not in the library");
    let before = all_of(&kindle.disk());
    let paths = [
        "books/A - X.epub",
        "documents/renamed.pdf",
        "books/New - Someone.pdf",
        "books/Unreadable - Z.epub",
    ];
    let found = list_usb_books(
        &kindle.library,
        &kindle.disk(),
        paths.map(str::to_owned).into(),
    )
    .unwrap();
    let ids: Vec<_> = found.iter().map(|b| b.book_id).collect();
    assert_eq!(ids, [Some(by_name), Some(by_contents), None, None]);
    let titles: Vec<_> = found.iter().map(|b| b.title.as_str()).collect();
    assert_eq!(titles, ["A", "B", "New", "Unreadable"]);
    assert_eq!(found[2].authors, ["Someone"]);
    assert_eq!(
        (found[3].size, found[3].authors.as_slice()),
        (None, &["Z".to_owned()][..])
    );
    assert_eq!(
        all_of(&kindle.disk()),
        before,
        "nothing on the disk is changed"
    );
}
