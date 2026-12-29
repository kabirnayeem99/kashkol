#![allow(dead_code)]

use kashkol_library::{Book, DetailsChange, Library, SearchQuery};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;

pub const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];

pub struct Fixture {
    pub library: Library,
    pub outside: PathBuf,
    _dir: TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        Self {
            library: Library::create(dir.path().join("library")).unwrap(),
            outside,
            _dir: dir,
        }
    }

    pub fn file(&self, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.outside.join(name);
        fs::write(&path, contents).unwrap();
        path
    }

    pub fn add(&self, name: &str, contents: &str) -> i64 {
        let path = self.file(name, contents);
        self.library.add(path).unwrap().book_id
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.library.folder().join(name)
    }

    pub fn names(&self) -> Vec<String> {
        names(&self.library.folder())
    }

    pub fn books(&self) -> Vec<Book> {
        self.library.search(SearchQuery::default()).unwrap().books
    }

    pub fn find(&self, text: &str) -> Vec<String> {
        let query = SearchQuery {
            text: text.to_owned(),
            ..SearchQuery::default()
        };
        let books = self.library.search(query).unwrap().books;
        books.into_iter().map(|b| b.title).collect()
    }

    pub fn break_writes(&self, event: &str, table: &str) {
        self.sql(&format!(
            "CREATE TRIGGER broken BEFORE {event} ON {table}
             BEGIN SELECT RAISE(ABORT, 'injected'); END"
        ));
    }

    pub fn repair_writes(&self) {
        self.sql("DROP TRIGGER broken");
    }

    pub fn sql(&self, sql: &str) {
        let db = self.path(".library/library.db");
        rusqlite::Connection::open(db)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }
}

pub fn titled(title: &str) -> DetailsChange {
    DetailsChange {
        title: Some(title.to_owned()),
        ..DetailsChange::default()
    }
}

pub fn file_id(f: &Fixture, book: i64) -> i64 {
    f.library.book(book).unwrap().files[0].id
}

pub fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    names
}

pub fn epub(title: &str, author: &str, cover: Option<&[u8]>) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let mut entry = |name: &str, contents: &[u8]| {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(contents).unwrap();
    };
    entry(
        "META-INF/container.xml",
        br#"<container><rootfiles><rootfile full-path="OEBPS/c.opf"/></rootfiles></container>"#,
    );
    let opf = format!(
        r#"<package><metadata><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator>
        <dc:language>ur</dc:language><dc:subject>Novel</dc:subject></metadata><manifest>
        <item id="i" href="img/cover.jpg" media-type="image/jpeg" properties="cover-image"/>
        </manifest></package>"#
    );
    entry("OEBPS/c.opf", opf.as_bytes());
    if let Some(image) = cover {
        entry("OEBPS/img/cover.jpg", image);
    }
    zip.finish().unwrap().into_inner()
}
