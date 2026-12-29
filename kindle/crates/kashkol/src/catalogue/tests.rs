use super::*;
use std::time::Instant;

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
        (&*a.title, a.status, a.progress),
        ("A", ReadingStatus::Reading, Progress(250))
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
    assert_eq!((&*x.title, &*x.authors), ("Real Title", "One\nTwo"));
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
    assert_eq!(&*mine.catalogue.books[0].authors, "One\nTwo");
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
        progress: Progress::FULL,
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

/// The list's file as it has been written so far: none of the types of a
/// book's values may change a byte of it.
#[test]
fn the_saved_list_keeps_its_bytes() {
    let book = Book {
        path: "a.epub".into(),
        title: "T".into(),
        authors: "A".into(),
        series: "S".into(),
        series_index: 2.0,
        language: "ur-PK".into(),
        tags: "g".into(),
        chapter: "c".into(),
        size: 5,
        modified: 7,
        read: 9,
        status: ReadingStatus::SetAside,
        progress: Progress(250),
        custom: 11,
        record: 13,
        listed: true,
        description: "d".into(),
        pages: 3,
        ..Book::default()
    };
    let bytes: &[u8] = b"KKI5\x01\0\0\0\
        \x06\0a.epub\x01\0T\x01\0A\x01\0S\0\0\0\x40\x05\0ur-PK\x01\0g\x01\0c\
        \x05\0\0\0\0\0\0\0\x07\0\0\0\0\0\0\0\x09\0\0\0\0\0\0\0\
        \x03\xfa\0\x0b\0\0\0\0\0\0\0\x0d\0\0\0\0\0\0\0\x01\0\x01\0d\x03\0\0\0";
    let mut catalogue = Catalogue { books: vec![book] };
    assert_eq!(catalogue.encode(), bytes);
    assert_eq!(Catalogue::parse(bytes), Some(catalogue.clone()));
    let mut earlier = bytes.to_vec();
    earlier[3] = b'3';
    let looked_into_again = Catalogue::parse(&earlier).unwrap();
    assert!(looked_into_again.books[0].retry);
    let at = bytes.iter().rposition(|&b| b == 0xfa).unwrap() - 1;
    for (status, code) in [
        (ReadingStatus::Unread, 0),
        (ReadingStatus::Reading, 1),
        (ReadingStatus::Finished, 2),
        (ReadingStatus::SetAside, 3),
    ] {
        catalogue.books[0].status = status;
        assert_eq!(catalogue.encode()[at], code, "{status:?}");
    }
}

#[test]
fn a_book_is_named_from_its_folder_alone() {
    let folder = Path::new("/made/up");
    let book = BookPath::below(folder, Path::new("/made/up/d/a.epub")).expect("inside");
    assert_eq!(book.as_path(), Path::new("d/a.epub"));
    assert_eq!(book.full(folder), Path::new("/made/up/d/a.epub"));
    assert_eq!(
        BookPath::below(folder, Path::new("/elsewhere/a.epub")),
        None
    );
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

#[test]
fn every_kind_calibre_sends_is_listed() {
    let dir = folder("kinds");
    for name in ["a.kepub", "b.fbz", "c.kepub.epub", "d.epub"] {
        fs::write(dir.join(name), "x").unwrap();
    }
    let listed = run(&dir, &Catalogue::default(), false).catalogue.books;
    assert_eq!(listed.len(), 4);
}

#[test]
fn a_series_and_authors_set_by_hand_count() {
    let dir = folder("by-hand");
    let file = dir.join("own.lua");
    fs::write(
        &file,
        r#"return { ["custom_props"] = { ["authors"] = "Tolkien, J. R. R.\nAnother",
            ["series"] = "The Ring", ["series_index"] = 2 } }"#,
    )
    .unwrap();
    let mut book = Book::default();
    read_details(&dir.join("Two Towers.pdf"), Some(&file), None, &mut book);
    assert_eq!((&*book.title, &*book.series), ("Two Towers", "The Ring"));
    assert!((book.series_index - 2.0).abs() < f32::EPSILON);
    assert_eq!(&*book.authors, "Tolkien, J. R. R.\nAnother");
    assert_eq!(authors_line(&book.authors), "Tolkien, J. R. R., Another");
}
