use super::*;
use crate::{history, note_read, statistics_file, PageNumber, Place, ReadingStatus};
use std::collections::BTreeMap;

struct Tree {
    dir: tempfile::TempDir,
}

fn lua_file(page: u32, extra: &str) -> String {
    format!(
        "return {{ [\"last_page\"] = {page}, [\"percent_finished\"] = 0.5, \
         [\"summary\"] = {{ [\"status\"] = \"complete\" }}, {extra} }}"
    )
}

impl Tree {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn put(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn book(&self, name: &str) -> String {
        self.path(&format!("books/{name}")).to_str().unwrap().into()
    }

    fn import(&self) -> Import {
        Import {
            koreader: self.path("koreader"),
            books: self.path("books"),
            data: self.path("data"),
            settings: Some(self.path("kashkol/settings")),
        }
    }

    fn run(&self) -> Report {
        self.import().run(&mut |_, _| {}).unwrap().unwrap()
    }

    fn open(&self, name: &str) -> crate::ReadingRecord {
        RecordFolders::own(&self.path("data"))
            .open(&self.book(name))
            .unwrap()
    }

    /// A KOReader with reading data in all three of its places
    fn new() -> Tree {
        let tree = Tree {
            dir: tempfile::tempdir().unwrap(),
        };
        for (name, text) in [
            ("beside.epub", "one"),
            ("বাংলা/গল্প.epub", "two"),
            ("hashed.pdf", "three"),
            ("unread.epub", "four"),
            ("broken.epub", "five"),
        ] {
            tree.put(&format!("books/{name}"), text);
        }
        tree.put(
            "books/beside.sdr/metadata.epub.lua",
            &lua_file(
                7,
                "[\"annotations\"] = { [1] = { [\"datetime\"] = \"2026-01-01 10:00:00\", \
                 [\"drawer\"] = \"lighten\", [\"page\"] = \"/body/p\", [\"pos0\"] = \"/body/p.0\", \
                 [\"pos1\"] = \"/body/p.3\", [\"text\"] = \"abc\" } }",
            ),
        );
        tree.put("books/beside.sdr/custom_metadata.lua", "return {}");
        tree.put("books/beside.sdr/cover.jpg", "picture");
        let docsettings = format!(
            "koreader/docsettings{}.sdr/metadata.epub.lua.old",
            folders::stem(&tree.book("বাংলা/গল্প.epub"))
        );
        tree.put(&docsettings, &lua_file(8, ""));
        let md5 = folders::partial_md5(Path::new(&tree.book("hashed.pdf"))).unwrap();
        tree.put(
            &format!(
                "koreader/hashdocsettings/{}/{md5}.sdr/metadata.pdf.lua",
                &md5[..2]
            ),
            &lua_file(9, ""),
        );
        tree.put("books/broken.sdr/metadata.epub.lua", "return {");
        tree.put(
            "koreader/history.lua",
            &format!(
                "return {{ [1] = {{ [\"time\"] = 200, [\"file\"] = \"{}\" }}, \
                 [2] = {{ [\"time\"] = 100, [\"file\"] = \"{}\" }} }}",
                tree.book("hashed.pdf"),
                tree.book("beside.epub")
            ),
        );
        tree.put("koreader/settings/collection.lua", "return {}");
        tree.put("koreader/settings/statistics.sqlite3", "database");
        tree.put("koreader/settings/statistics.sqlite3-wal", "log");
        tree.put(
            "koreader/settings.reader.lua",
            "return { [\"full_refresh_count\"] = 1 }",
        );
        tree
    }

    /// Every file of KOReader and the books: contents and time
    fn theirs(&self) -> BTreeMap<PathBuf, (Vec<u8>, Option<SystemTime>)> {
        fn walk(folder: &Path, into: &mut BTreeMap<PathBuf, (Vec<u8>, Option<SystemTime>)>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let meta = fs::metadata(&path).unwrap();
                let contents = if meta.is_dir() {
                    walk(&path, into);
                    Vec::new()
                } else {
                    fs::read(&path).unwrap()
                };
                into.insert(path, (contents, meta.modified().ok()));
            }
        }
        let mut all = BTreeMap::new();
        walk(&self.path("koreader"), &mut all);
        walk(&self.path("books"), &mut all);
        all
    }
}

#[test]
fn everything_is_taken_and_nothing_of_koreaders_changes() {
    let tree = Tree::new();
    let before = tree.theirs();
    let report = tree.run();
    assert_eq!(
        (report.books, report.taken, report.skipped),
        (5, 3, 1),
        "{report:?}"
    );
    for (name, page) in [("beside.epub", 7), ("বাংলা/গল্প.epub", 8), ("hashed.pdf", 9)]
    {
        let book = tree.open(name);
        assert_eq!(book.saved_place().page, Some(PageNumber(page)), "{name}");
        assert_eq!(book.status(), Some(ReadingStatus::Finished));
    }
    assert_eq!(tree.open("unread.epub").saved_place().page, None);

    let store = RecordFolders::own(&tree.path("data"));
    let folder = store.own_folder(&tree.book("beside.epub")).unwrap();
    assert_eq!(fs::read(folder.join("cover.jpg")).unwrap(), b"picture");
    assert!(folder.join("custom_metadata.lua").is_file());
    let data = tree.path("data");
    assert_eq!(history(&data)[0], (tree.book("hashed.pdf"), 200));
    assert_eq!(fs::read(statistics_file(&data)).unwrap(), b"database");
    assert!(data.join("store/statistics.sqlite3-wal").is_file());
    assert!(data.join("store/collection.lua").is_file());
    let (settings, _) = AppSettings::load(&tree.path("kashkol/settings")).unwrap();
    assert_eq!(settings.full_refresh, FullRefresh::EveryPage);

    // Reading, a new highlight, deleting one, closing
    let mut book = tree.open("beside.epub");
    book.set_place(&Place::Page(PageNumber(30)), 0.9);
    let old = book.annotations().remove(0);
    assert!(book.remove_annotation(&old.id()));
    book.save().unwrap();
    note_read(&data, &tree.book("unread.epub"), 300).unwrap();
    let mut unread = tree.open("unread.epub");
    unread.set_status(ReadingStatus::Reading, "2026-12-27");
    unread.save().unwrap();
    let again = tree.open("beside.epub");
    assert_eq!(again.saved_place().page, Some(PageNumber(30)));
    assert!(again.annotations().is_empty());

    assert_eq!(tree.import().run(&mut |_, _| {}).unwrap(), None);
    assert_eq!(
        tree.open("beside.epub").saved_place().page,
        Some(PageNumber(30))
    );
    assert_eq!(tree.theirs(), before);
}

#[test]
fn a_replaced_file_keeps_its_place_and_a_moved_one_too() {
    let tree = Tree::new();
    tree.run();
    let data = tree.path("data");

    // The same name, another file
    tree.put("books/beside.epub", "one, edited on the computer");
    let mut book = tree.open("beside.epub");
    assert_eq!(book.saved_place().page, Some(PageNumber(7)));
    assert_eq!(book.annotations().len(), 1);
    book.set_place(&Place::Page(PageNumber(11)), 0.6);
    book.save().unwrap();

    // Then renamed and moved: known by its new fingerprint
    fs::create_dir_all(tree.path("books/shelf")).unwrap();
    fs::rename(
        tree.path("books/beside.epub"),
        tree.path("books/shelf/new name.epub"),
    )
    .unwrap();
    let own = RecordFolders::own(&data);
    let new = tree.book("shelf/new name.epub");
    own.follow_moves([new.as_str()]);
    let folder = own.own_folder(&new).unwrap();
    assert!(folder.join("cover.jpg").is_file());
    assert!(folder.join("custom_metadata.lua").is_file());
    let book = tree.open("shelf/new name.epub");
    assert_eq!(book.saved_place().page, Some(PageNumber(11)));
    assert_eq!(book.annotations().len(), 1);

    // A copy starts fresh, and leaves the first alone
    fs::copy(
        tree.path("books/shelf/new name.epub"),
        tree.path("books/copy.epub"),
    )
    .unwrap();
    assert_eq!(tree.open("copy.epub").saved_place().page, None);
    assert_eq!(
        tree.open("shelf/new name.epub").saved_place().page,
        Some(PageNumber(11))
    );

    // Moved before it was ever opened here
    fs::rename(tree.path("books/hashed.pdf"), tree.path("books/h2.pdf")).unwrap();
    assert_eq!(tree.open("h2.pdf").saved_place().page, Some(PageNumber(9)));
}

#[test]
fn a_moved_book_takes_along_its_mark_and_when_it_was_read() {
    let tree = Tree::new();
    tree.run();
    let data = tree.path("data");
    let own = RecordFolders::own(&data);
    let (old, new) = (tree.book("beside.epub"), tree.book("moved.epub"));
    let mut book = tree.open("beside.epub");
    book.set_status(ReadingStatus::Finished, "2026-12-28");
    book.save().unwrap();
    note_read(&data, &old, 500).unwrap();
    let time = |path: &str| history(&data).iter().find(|e| e.0 == path).map(|e| e.1);
    let was = time(&old);

    fs::rename(&old, &new).unwrap();
    own.follow_moves([new.as_str()]);
    let moved = tree.open("moved.epub");
    assert_eq!(moved.status(), Some(ReadingStatus::Finished));
    assert_eq!(moved.annotations().len(), 1);
    assert_eq!(time(&new), was);

    // Back under its old name: what was read since comes along.
    let mut moved = tree.open("moved.epub");
    moved.set_place(&Place::Page(PageNumber(40)), 0.9);
    moved.save().unwrap();
    fs::rename(&new, &old).unwrap();
    own.follow_moves([old.as_str()]);
    assert_eq!(
        tree.open("beside.epub").saved_place().page,
        Some(PageNumber(40))
    );

    // Another book under a name one was moved from starts afresh.
    fs::rename(&old, &new).unwrap();
    own.follow_moves([new.as_str()]);
    tree.put("books/beside.epub", "quite another book");
    own.follow_moves([old.as_str(), new.as_str()]);
    assert_eq!(tree.open("beside.epub").saved_place().page, None);
    assert!(tree.open("beside.epub").annotations().is_empty());
    assert_eq!(time(&old), None);
    assert_eq!(
        tree.open("moved.epub").saved_place().page,
        Some(PageNumber(40))
    );
}

#[test]
fn a_file_replaced_and_then_moved_is_still_known() {
    let tree = Tree::new();
    tree.run();
    let data = tree.path("data");
    let own = RecordFolders::own(&data);
    // New metadata written into it, and seen by a check without opening it.
    tree.put(
        "books/beside.epub",
        "one, with another cover written into it",
    );
    let old = tree.book("beside.epub");
    own.follow_moves([old.as_str()]);
    assert_eq!(
        tree.open("beside.epub").saved_place().page,
        Some(PageNumber(7))
    );
    let new = tree.book("renamed.epub");
    fs::rename(&old, &new).unwrap();
    own.follow_moves([new.as_str()]);
    assert_eq!(
        tree.open("renamed.epub").saved_place().page,
        Some(PageNumber(7))
    );
    assert_eq!(tree.open("renamed.epub").annotations().len(), 1);
}

#[test]
fn cut_off_at_any_write_it_starts_again() {
    let tree = Tree::new();
    let before = tree.theirs();
    let mut cuts = 0;
    loop {
        CUT.set(Some(cuts));
        let result = tree.import().run(&mut |_, _| {});
        CUT.set(None);
        if result.is_ok() {
            break;
        }
        assert!(!is_done(&tree.path("data")), "{cuts}");
        cuts += 1;
    }
    assert!(cuts > 10, "{cuts}");
    assert!(is_done(&tree.path("data")));
    assert!(!tree.path("data/store.new").exists());
    assert_eq!(
        tree.open("beside.epub").saved_place().page,
        Some(PageNumber(7))
    );
    assert_eq!(tree.theirs(), before);
}

#[test]
fn without_koreader_it_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    let import = Import {
        koreader: dir.path().join("none"),
        books: dir.path().join("no books yet"),
        data: dir.path().join("data"),
        settings: None,
    };
    assert_eq!(import.run(&mut |_, _| {}).unwrap(), Some(Report::default()));
    assert!(is_done(&import.data));
    assert_eq!(import.run(&mut |_, _| {}).unwrap(), None);
}

#[test]
fn a_books_folder_that_is_away_is_waited_for() {
    let tree = Tree::new();
    let mut import = tree.import();
    import.books = tree.path("unmounted");
    assert!(import.run(&mut |_, _| {}).is_err());
    assert!(!is_done(&import.data));
}

#[test]
fn five_thousand_books() {
    let tree = Tree {
        dir: tempfile::tempdir().unwrap(),
    };
    fs::create_dir_all(tree.path("koreader")).unwrap();
    for i in 0..5000 {
        tree.put(&format!("books/বই {i}.epub"), &i.to_string());
        if i % 2 == 0 {
            tree.put(
                &format!("books/বই {i}.sdr/metadata.epub.lua"),
                &lua_file(i, ""),
            );
        }
    }
    let started = std::time::Instant::now();
    let mut calls = 0;
    let report = tree
        .import()
        .run(&mut |done, total| {
            assert!(done <= total && total == 5000);
            calls += 1;
        })
        .unwrap()
        .unwrap();
    println!("5000 books taken over in {:?}", started.elapsed());
    assert_eq!((report.books, report.taken, calls), (5000, 2500, 5001));
    assert_eq!(
        tree.open("বই 4998.epub").saved_place().page,
        Some(PageNumber(4998))
    );
}

#[test]
fn both_names_of_the_books_folder_are_one() {
    let tree = Tree::new();
    let alias = tree.path("base-us");
    spelling::TEST.set(Some((alias.clone(), tree.dir.path().to_owned())));
    let theirs = |name: &str| format!("{}/books/{name}", alias.display());
    // A newer place for the same book, filed under the other name
    let sdr = format!(
        "koreader/docsettings{}.sdr/metadata.epub.lua",
        folders::stem(&theirs("beside.epub"))
    );
    let newer = tree.put(&sdr, &lua_file(21, ""));
    File::open(&newer)
        .unwrap()
        .set_modified(SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    tree.put(
        "koreader/history.lua",
        &format!(
            "return {{ [1] = {{ [\"time\"] = 300, [\"file\"] = \"{}\" }}, \
             [2] = {{ [\"time\"] = 200, [\"file\"] = \"{}\" }}, \
             [3] = {{ [\"time\"] = 100, [\"file\"] = \"{}\" }} }}",
            theirs("beside.epub"),
            tree.book("hashed.pdf"),
            tree.book("beside.epub"),
        ),
    );
    tree.put(
        "koreader/settings/collection.lua",
        &format!(
            "return {{ [\"favorites\"] = {{ [1] = {{ [\"file\"] = \"{}\", [\"order\"] = 1 }}, \
             [2] = {{ [\"file\"] = \"{}\", [\"order\"] = 2 }}, \
             [\"settings\"] = {{ [\"order\"] = 1 }} }} }}",
            theirs("beside.epub"),
            tree.book("beside.epub"),
        ),
    );
    let report = tree.run();
    assert_eq!(report.books, 5, "no book twice: {report:?}");

    assert_eq!(
        tree.open("beside.epub").saved_place().page,
        Some(PageNumber(21))
    );
    let data = tree.path("data");
    let read = history(&data);
    assert_eq!(
        read,
        [
            (tree.book("beside.epub"), 300),
            (tree.book("hashed.pdf"), 200)
        ]
    );
    let collections = fs::read_to_string(data.join("store/collection.lua")).unwrap();
    assert!(!collections.contains("base-us"), "{collections}");
    assert_eq!(collections.matches("beside.epub").count(), 1);
    assert!(collections.contains("settings"));
    for path in [theirs("beside.epub"), tree.book("beside.epub")] {
        assert_eq!(crate::collections(&data, &path), ["Favorites"]);
    }
    assert!(crate::collections(&data, &tree.book("hashed.pdf")).is_empty());
    // What is beside the book was found too.
    let own = RecordFolders::own(&data);
    let folder = own.own_folder(&theirs("beside.epub")).unwrap();
    assert_eq!(
        Some(&folder),
        own.own_folder(&tree.book("beside.epub")).as_ref()
    );
    assert!(folder.join("cover.jpg").is_file());

    note_read(&data, &theirs("hashed.pdf"), 400).unwrap();
    assert_eq!(history(&data).len(), 2);
    assert_eq!(history(&data)[0], (tree.book("hashed.pdf"), 400));
    spelling::TEST.set(None);
}

#[test]
fn a_sidecar_beside_the_book_is_found_when_history_has_the_other_name() {
    let tree = Tree::new();
    let alias = tree.path("base-us");
    spelling::TEST.set(Some((alias.clone(), tree.dir.path().to_owned())));
    tree.put(
        "koreader/history.lua",
        &format!(
            "return {{ [1] = {{ [\"time\"] = 1, [\"file\"] = \"{}/books/beside.epub\" }} }}",
            alias.display()
        ),
    );
    tree.run();
    assert_eq!(
        tree.open("beside.epub").saved_place().page,
        Some(PageNumber(7))
    );
    spelling::TEST.set(None);
}

#[test]
fn a_book_is_found_by_its_fingerprint() {
    let tree = Tree::new();
    tree.run();
    let data = tree.path("data");
    let md5 = |name| folders::partial_md5(Path::new(&tree.book(name))).unwrap();
    // From the import, and from being opened.
    let beside = md5("beside.epub");
    assert_eq!(
        crate::book_of_fingerprint(&data, &beside),
        Some(tree.book("beside.epub").into())
    );
    let unread = md5("unread.epub");
    assert_eq!(crate::book_of_fingerprint(&data, &unread), None);
    note_read(&data, &tree.book("unread.epub"), 1).unwrap();
    assert!(crate::book_of_fingerprint(&data, &unread).is_some());
    fs::remove_file(tree.book("unread.epub")).unwrap();
    assert_eq!(crate::book_of_fingerprint(&data, &unread), None);
    assert_eq!(crate::book_of_fingerprint(&data, "../history.lua"), None);
}

#[test]
fn a_replaced_file_is_still_found_by_what_it_was() {
    let tree = Tree::new();
    let data = tree.path("data");
    // Replaced before Kashkol's first start: KOReader's record still has the
    // checksum of the old file.
    let old = "0123456789abcdef0123456789abcdef";
    tree.put(
        "books/beside.sdr/metadata.epub.lua",
        &lua_file(7, &format!("[\"partial_md5_checksum\"] = \"{old}\"")),
    );
    tree.run();
    let book = PathBuf::from(tree.book("beside.epub"));
    assert_eq!(crate::book_of_fingerprint(&data, old), Some(book.clone()));
    let mut record = tree.open("beside.epub");
    assert_eq!(record.renew_fingerprint().unwrap(), [old]);
    record.save().unwrap();
    let first = folders::partial_md5(&book).unwrap();

    // Replaced again, after it.
    fs::write(&book, "one, with a new cover").unwrap();
    let mut record = tree.open("beside.epub");
    assert_eq!(record.renew_fingerprint().unwrap(), [old, first.as_str()]);
    record.save().unwrap();
    for md5 in [old, &first, &folders::partial_md5(&book).unwrap()] {
        assert_eq!(crate::book_of_fingerprint(&data, md5), Some(book.clone()));
    }
}
