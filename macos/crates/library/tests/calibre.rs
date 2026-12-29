mod common;

use common::{epub, Fixture, JPEG};
use kashkol_library::*;
use rusqlite::Connection;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const SCHEMA: &str = "
CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT NOT NULL COLLATE NOCASE);
CREATE TABLE books (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL,
    timestamp TIMESTAMP, pubdate TIMESTAMP, series_index REAL NOT NULL DEFAULT 1.0,
    path TEXT NOT NULL DEFAULT '', uuid TEXT, has_cover BOOL DEFAULT 0);
CREATE TABLE books_authors_link (id INTEGER PRIMARY KEY, book INTEGER, author INTEGER);
CREATE TABLE books_languages_link (id INTEGER PRIMARY KEY, book INTEGER, lang_code INTEGER,
    item_order INTEGER DEFAULT 0);
CREATE TABLE books_publishers_link (id INTEGER PRIMARY KEY, book INTEGER, publisher INTEGER);
CREATE TABLE books_ratings_link (id INTEGER PRIMARY KEY, book INTEGER, rating INTEGER);
CREATE TABLE books_series_link (id INTEGER PRIMARY KEY, book INTEGER, series INTEGER);
CREATE TABLE books_tags_link (id INTEGER PRIMARY KEY, book INTEGER, tag INTEGER);
CREATE TABLE comments (id INTEGER PRIMARY KEY, book INTEGER, text TEXT);
CREATE TABLE custom_columns (id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT, name TEXT,
    datatype TEXT, mark_for_delete BOOL DEFAULT 0 NOT NULL, editable BOOL DEFAULT 1,
    display TEXT DEFAULT '{}' NOT NULL, is_multiple BOOL DEFAULT 0 NOT NULL, normalized BOOL);
CREATE TABLE data (id INTEGER PRIMARY KEY, book INTEGER, format TEXT COLLATE NOCASE, name TEXT);
CREATE TABLE identifiers (id INTEGER PRIMARY KEY, book INTEGER, type TEXT, val TEXT);
CREATE TABLE languages (id INTEGER PRIMARY KEY, lang_code TEXT);
CREATE TABLE library_id (id INTEGER PRIMARY KEY, uuid TEXT);
CREATE TABLE publishers (id INTEGER PRIMARY KEY, name TEXT);
CREATE TABLE ratings (id INTEGER PRIMARY KEY, rating INTEGER);
CREATE TABLE series (id INTEGER PRIMARY KEY, name TEXT);
CREATE TABLE tags (id INTEGER PRIMARY KEY, name TEXT);
";

const UUID_1: &str = "11111111-1111-4111-8111-111111111111";
const UUID_2: &str = "22222222-2222-4222-8222-222222222222";

fn calibre(f: &Fixture) -> PathBuf {
    let root = f.outside.join("calibre");
    let write = |path: &str, contents: &[u8]| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    };
    write("A/One (1)/One - A.epub", &epub("Embedded", "E", None));
    write("A/One (1)/One - A.original_epub", b"backup");
    write("A/One (1)/One - A.pdf", b"pdf 1");
    write("A/One (1)/cover.jpg", JPEG);
    write("A/Two (2)/Other name.PDF", b"pdf 2");
    write("A/Three (3)/Three - A.pdf", b"pdf 1");
    let db = db(&root);
    db.execute_batch(SCHEMA).unwrap();
    db.execute_batch(&format!(
        "INSERT INTO library_id VALUES (1, 'lib');
        INSERT INTO books VALUES
          (1, 'پہلی: کتاب', '2024-01-02 03:04:05.123456+00:00', '2001-02-03 00:00:00+00:00', 2.5,
            'A/One (1)', '{UUID_1}', 1),
          (2, 'Two', '2024-01-02 03:04:05+00:00', '0101-01-01 00:00:00+00:00', 1.0,
            'A/Two (2)', '{UUID_2}', 1),
          (3, 'Three', NULL, NULL, 1.0, 'A/Three (3)', 'x', 0),
          (4, 'Four', NULL, NULL, 1.0, '../..', 'y', 0),
          (5, 'Five', NULL, NULL, 1.0, 'A/Five (5)', 'z', 0);
        INSERT INTO data VALUES (1, 1, 'EPUB', 'One - A'), (2, 1, 'ORIGINAL_EPUB', 'One - A'),
          (3, 1, 'PDF', 'One - A'), (4, 2, 'PDF', 'Two - A'), (5, 3, 'PDF', 'Three - A'),
          (6, 4, 'PDF', 'Four');
        INSERT INTO authors VALUES (1, 'King| Jr.'), (2, 'B'), (3, 'Unknown');
        INSERT INTO books_authors_link VALUES (1, 1, 2), (2, 1, 1), (3, 2, 3), (4, 3, 2);
        INSERT INTO tags VALUES (1, 'z'), (2, 'a');
        INSERT INTO books_tags_link VALUES (1, 1, 1), (2, 1, 2);
        INSERT INTO series VALUES (1, 'Saga');
        INSERT INTO books_series_link VALUES (1, 1, 1);
        INSERT INTO publishers VALUES (1, 'Pub');
        INSERT INTO books_publishers_link VALUES (1, 1, 1);
        INSERT INTO ratings VALUES (1, 9), (2, 0);
        INSERT INTO books_ratings_link VALUES (1, 1, 1), (2, 2, 2);
        INSERT INTO languages VALUES (1, 'urd'), (2, 'eng');
        INSERT INTO books_languages_link VALUES (1, 1, 2, 1), (2, 1, 1, 0);
        INSERT INTO comments VALUES (1, 1, '<p>About</p>');
        INSERT INTO identifiers VALUES (1, 1, 'isbn', '978');

        INSERT INTO custom_columns (label, name, datatype, is_multiple, normalized, display) VALUES
          ('pages', 'Pages', 'int', 0, 0, '{{}}'), ('read', 'Read', 'bool', 0, 0, '{{}}'),
          ('people', 'People', 'text', 1, 1, '{{\"is_names\": true}}'),
          ('arc', 'Arc', 'series', 0, 1, '{{}}'), ('mood', 'Mood', 'enumeration', 0, 1, '{{}}'),
          ('stars', 'Stars', 'rating', 0, 1, '{{}}'), ('on', 'On', 'datetime', 0, 0, '{{}}'),
          ('price', 'Price', 'float', 0, 0, '{{}}'), ('calc', 'Calc', 'composite', 0, 0, '{{}}');
        CREATE TABLE custom_column_1 (id INTEGER PRIMARY KEY, book INTEGER, value INT);
        INSERT INTO custom_column_1 VALUES (1, 1, 321), (2, 2, 'many');
        CREATE TABLE custom_column_2 (id INTEGER PRIMARY KEY, book INTEGER, value BOOL);
        INSERT INTO custom_column_2 VALUES (1, 1, 0), (2, 2, 1);
        CREATE TABLE custom_column_7 (id INTEGER PRIMARY KEY, book INTEGER, value timestamp);
        INSERT INTO custom_column_7 VALUES (1, 1, '2020-01-02 03:04:05+00:00');
        CREATE TABLE custom_column_8 (id INTEGER PRIMARY KEY, book INTEGER, value REAL);
        INSERT INTO custom_column_8 VALUES (1, 1, 1.25);
        CREATE TABLE custom_column_3 (id INTEGER PRIMARY KEY, value TEXT);
        INSERT INTO custom_column_3 VALUES (1, 'P'), (2, 'Q| R');
        CREATE TABLE books_custom_column_3_link (id INTEGER PRIMARY KEY, book INTEGER, value INTEGER);
        INSERT INTO books_custom_column_3_link VALUES (1, 1, 2), (2, 1, 1);
        CREATE TABLE custom_column_4 (id INTEGER PRIMARY KEY, value TEXT);
        INSERT INTO custom_column_4 VALUES (1, 'Arc 1');
        CREATE TABLE books_custom_column_4_link (id INTEGER PRIMARY KEY, book INTEGER, value INTEGER, extra REAL);
        INSERT INTO books_custom_column_4_link VALUES (1, 1, 1, 3.5);
        CREATE TABLE custom_column_5 (id INTEGER PRIMARY KEY, value TEXT);
        INSERT INTO custom_column_5 VALUES (1, 'sad');
        CREATE TABLE books_custom_column_5_link (id INTEGER PRIMARY KEY, book INTEGER, value INTEGER);
        INSERT INTO books_custom_column_5_link VALUES (1, 1, 1);
        CREATE TABLE custom_column_6 (id INTEGER PRIMARY KEY, value INT);
        INSERT INTO custom_column_6 VALUES (1, 8);
        CREATE TABLE books_custom_column_6_link (id INTEGER PRIMARY KEY, book INTEGER, value INTEGER);
        INSERT INTO books_custom_column_6_link VALUES (1, 1, 1);"
    ))
    .unwrap();
    root
}

fn db(root: &Path) -> Connection {
    Connection::open(root.join("metadata.db")).unwrap()
}

fn import(f: &Fixture, root: &Path) -> ImportReport {
    import_with(f, root, ImportOptions::default())
}

fn import_with(f: &Fixture, root: &Path, options: ImportOptions) -> ImportReport {
    f.library
        .import_calibre(root.to_owned(), options, Box::new(|_| true))
        .unwrap()
}

fn kinds(report: &ImportReport) -> Vec<(i64, SkipKind)> {
    report
        .skipped
        .iter()
        .map(|s| (s.calibre_id, s.kind))
        .collect()
}

fn state(dir: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
    let mut all = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        if path.is_dir() {
            all.extend(state(&path));
            all.push((path, Vec::new(), modified));
        } else {
            all.push((path.clone(), fs::read(&path).unwrap(), modified));
        }
    }
    all.sort();
    all
}

#[test]
fn imports_everything_and_leaves_calibre_alone() {
    let f = Fixture::new();
    let root = calibre(&f);
    let before = state(&root);
    let steps = Arc::new(Mutex::new(Vec::new()));
    let seen = steps.clone();
    let report = f
        .library
        .import_calibre(
            root.clone(),
            ImportOptions::default(),
            Box::new(move |p| {
                seen.lock().unwrap().push((p.done, p.total));
                true
            }),
        )
        .unwrap();
    assert_eq!(state(&root), before);
    assert_eq!(steps.lock().unwrap().last(), Some(&(5, 5)));

    assert_eq!((report.books_found, report.books_imported), (5, 2));
    assert_eq!((report.files_copied, report.covers_copied), (3, 1));
    assert_eq!(report.custom_columns, 8);
    assert_eq!(
        kinds(&report),
        [
            (0, SkipKind::CustomColumn),
            (0, SkipKind::CustomColumn),
            (1, SkipKind::OriginalFormat),
            (2, SkipKind::Cover),
            (3, SkipKind::Duplicate),
            (3, SkipKind::NoFiles),
            (4, SkipKind::FileMissing),
            (4, SkipKind::NoFiles),
            (5, SkipKind::NoFiles),
        ]
    );

    let book = f.library.book_by_uuid(UUID_1.into()).unwrap().unwrap();
    assert_eq!(book.title, "پہلی: کتاب");
    assert_eq!(book.authors, ["B", "King, Jr."]);
    assert_eq!(book.tags, ["a", "z"]);
    assert_eq!(
        (book.series.as_deref(), book.series_index),
        (Some("Saga"), Some(2.5))
    );
    assert_eq!(
        (book.rating_half_stars, book.publisher.as_deref()),
        (Some(HalfStars(9)), Some("Pub"))
    );
    assert_eq!(book.pubdate.as_deref(), Some("2001-02-03"));
    assert_eq!(book.languages, ["urd", "eng"]);
    assert_eq!(book.description.as_deref(), Some("<p>About</p>"));
    assert_eq!(book.identifiers["isbn"], "978");
    assert_eq!(book.added_at, 1_704_164_645);
    assert_eq!(fs::read(book.cover.unwrap()).unwrap(), JPEG);
    let expected = [
        (
            "arc",
            CustomValue::Series {
                name: "Arc 1".into(),
                index: Some(3.5),
            },
        ),
        ("mood", CustomValue::Text("sad".into())),
        ("on", CustomValue::Date("2020-01-02T03:04:05+00:00".into())),
        ("pages", CustomValue::Integer(321)),
        ("people", CustomValue::List(vec!["Q, R".into(), "P".into()])),
        ("price", CustomValue::Float(1.25)),
        ("read", CustomValue::Bool(false)),
        ("stars", CustomValue::Integer(8)),
    ];
    assert_eq!(book.custom, expected.map(|(k, v)| (k.to_owned(), v)).into());

    let two = f.library.book_by_uuid(UUID_2.into()).unwrap().unwrap();
    assert_eq!(
        (two.authors.len(), two.pubdate, two.rating_half_stars),
        (0, None, None)
    );
    assert_eq!(
        f.names(),
        [
            "Two.pdf",
            "پہلی کتاب - B & King, Jr.epub",
            "پہلی کتاب - B & King, Jr.pdf"
        ]
    );
    assert_eq!(f.library.scan().unwrap().unchanged, 3);

    let pages = |value| f.library.set_custom_value(two.id, "pages".into(), value);
    assert!(pages(Some(CustomValue::Integer(5))).is_ok());
    assert!(pages(Some(CustomValue::Text("5".into()))).is_err());
    assert!(!pages(None).unwrap().custom.contains_key("pages"));
}

#[test]
fn importing_again_adds_only_what_is_new() {
    let f = Fixture::new();
    let root = calibre(&f);
    import(&f, &root);
    let id = f.library.book_by_uuid(UUID_1.into()).unwrap().unwrap().id;
    let update = DetailsChange {
        title: Some("Mine".into()),
        ..DetailsChange::default()
    };
    f.library.update(id, update).unwrap();
    fs::write(root.join("A/One (1)/One - A.mobi"), "mobi").unwrap();
    db(&root)
        .execute("INSERT INTO data VALUES (9, 1, 'MOBI', 'One - A')", [])
        .unwrap();

    let report = import(&f, &root);
    assert_eq!(
        (report.books_imported, report.books_already_imported),
        (0, 2)
    );
    assert_eq!((report.files_copied, report.covers_copied), (1, 0));
    assert_eq!(f.books().len(), 2);
    let book = f.library.book(id).unwrap();
    assert_eq!((book.title.as_str(), book.files.len()), ("Mine", 3));
    assert!(book
        .files
        .iter()
        .all(|file| file.name.starts_with("Mine - ")));

    let originals = ImportOptions {
        calibre_backup_formats: true,
        ..ImportOptions::default()
    };
    assert_eq!(import_with(&f, &root, originals).files_copied, 1);
}

#[test]
fn deleted_books_stay_deleted() {
    let f = Fixture::new();
    let root = calibre(&f);
    import(&f, &root);
    let id = f.library.book_by_uuid(UUID_2.into()).unwrap().unwrap().id;
    f.library.delete(id).unwrap();
    let report = import(&f, &root);
    assert_eq!(report.books_imported, 0);
    assert!(kinds(&report).contains(&(2, SkipKind::DeletedInKashkol)));
    let options = ImportOptions {
        include_deleted: true,
        ..ImportOptions::default()
    };
    assert_eq!(import_with(&f, &root, options).books_imported, 1);
}

#[test]
fn matches_books_that_were_there_before() {
    let f = Fixture::new();
    let root = calibre(&f);
    let id = f.add("My title.pdf", "pdf 1");
    let report = import(&f, &root);
    assert_eq!((report.books_matched, report.books_imported), (1, 1));
    let book = f.library.book(id).unwrap();
    assert_eq!((book.title.as_str(), book.files.len()), ("My title", 2));
    assert_eq!(book.custom["pages"], CustomValue::Integer(321));
    assert!(book.cover.is_some());
    assert_eq!(import(&f, &root).books_already_imported, 2);
}

#[test]
fn an_interrupted_import_continues() {
    let f = Fixture::new();
    let root = calibre(&f);
    fs::write(f.path("Two.pdf"), "pdf 2").unwrap();
    f.break_writes("INSERT", "files");
    let result =
        f.library
            .import_calibre(root.clone(), ImportOptions::default(), Box::new(|_| true));
    assert!(matches!(result, Err(Error::Database(_))));
    assert_eq!(f.names(), ["Two.pdf"]);
    assert!(f.books().is_empty());
    f.repair_writes();

    let report = f
        .library
        .import_calibre(
            root.clone(),
            ImportOptions::default(),
            Box::new(|p| p.done < 1),
        )
        .unwrap();
    assert!(report.cancelled);
    assert_eq!(report.books_imported, 1);

    assert_eq!(import(&f, &root).books_imported, 1);
    assert_eq!(f.names().len(), 3);
}

#[test]
fn reads_changes_that_are_only_in_the_wal() {
    let f = Fixture::new();
    let root = calibre(&f);
    let live = db(&root);
    live.pragma_update(None, "journal_mode", "WAL").unwrap();
    live.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    live.execute("UPDATE books SET title = 'Fresh' WHERE id = 2", [])
        .unwrap();
    assert!(root.join("metadata.db-wal").exists());
    let before = state(&root);
    import(&f, &root);
    assert_eq!(state(&root), before);
    assert_eq!(f.find("fresh"), ["Fresh"]);
}

#[test]
fn not_a_calibre_library() {
    let f = Fixture::new();
    let import = |folder: &Path| {
        f.library.import_calibre(
            folder.to_owned(),
            ImportOptions::default(),
            Box::new(|_| true),
        )
    };
    assert!(matches!(
        import(&f.outside),
        Err(Error::NotACalibreLibrary(_))
    ));
    fs::write(
        f.outside.join("metadata.db"),
        "this is not a database at all",
    )
    .unwrap();
    assert!(import(&f.outside).is_err());
}
