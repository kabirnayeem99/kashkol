mod common;

use common::{epub, names, Fixture, JPEG};
use kashkol_library::*;
use std::collections::BTreeMap;
use std::fs;

fn titled(title: &str) -> BookUpdate {
    BookUpdate {
        title: Some(title.to_owned()),
        ..BookUpdate::default()
    }
}

#[test]
fn library_is_send_and_sync() {
    fn check<T: Send + Sync + Clone + 'static>() {}
    check::<Library>();
}

#[test]
fn create_and_open() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("new");
    assert!(matches!(
        Library::open(folder.clone()),
        Err(Error::NotALibrary(_))
    ));
    let uuid = Library::create(folder.clone()).unwrap().uuid().unwrap();
    assert!(matches!(
        Library::create(folder.clone()),
        Err(Error::AlreadyALibrary(_))
    ));
    assert_eq!(Library::open(folder.clone()).unwrap().uuid().unwrap(), uuid);

    let db = rusqlite::Connection::open(folder.join(".library/library.db")).unwrap();
    db.pragma_update(None, "user_version", 99).unwrap();
    assert!(matches!(
        Library::open(folder),
        Err(Error::NewerLibrary { found: 99, .. })
    ));
}

#[test]
fn never_inside_a_calibre_library() {
    let dir = tempfile::tempdir().unwrap();
    let calibre = dir.path().join("calibre");
    fs::create_dir(&calibre).unwrap();
    fs::write(calibre.join("metadata.db"), "").unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&calibre, &link).unwrap();
    for folder in [
        calibre.clone(),
        calibre.join("a/b"),
        link.clone(),
        link.join("a"),
    ] {
        let result = Library::create(folder);
        assert!(matches!(result, Err(Error::InsideCalibreLibrary(_))));
    }
    assert_eq!(names(&calibre), ["metadata.db"]);
}

#[test]
fn epub_metadata_and_cover() {
    let f = Fixture::new();
    let file = f.file("x.epub", epub("آنگن", "خدیجہ مستور", Some(JPEG)));
    let added = f.library.add(file.clone()).unwrap();
    assert_eq!((added.kind, added.warning), (AddKind::NewBook, None));
    let book = f.library.book(added.book_id).unwrap();
    assert_eq!(book.title, "آنگن");
    assert_eq!(book.authors, ["خدیجہ مستور"]);
    assert_eq!(book.languages, ["urd"]);
    assert_eq!(book.tags, ["Novel"]);
    assert_eq!(fs::read(book.cover.unwrap()).unwrap(), JPEG);
    assert_eq!(f.names(), ["آنگن - خدیجہ مستور.epub"]);
    assert!(file.exists());

    let again = f.library.add(file).unwrap();
    assert_eq!((again.kind, again.book_id), (AddKind::Duplicate, book.id));
    assert_eq!(f.names().len(), 1);
}

#[test]
fn broken_epub_is_added_with_a_warning() {
    let f = Fixture::new();
    let outcome = f
        .library
        .add(f.file("Title - Some One.epub", "junk"))
        .unwrap();
    assert!(outcome.warning.is_some());
    assert_eq!(
        f.library.book(outcome.book_id).unwrap().authors,
        ["Some One"]
    );
    let no_cover = f.file("y.epub", epub("T", "A", None));
    assert!(f
        .library
        .add(no_cover)
        .unwrap()
        .warning
        .unwrap()
        .contains("cover"));
    let odd = f.file("a.exe", "x");
    assert!(matches!(
        f.library.add(odd),
        Err(Error::UnsupportedFormat(_))
    ));
}

#[test]
fn formats_share_a_book_and_collisions_get_numbers() {
    let f = Fixture::new();
    let first = f.add("Dune - Frank Herbert.pdf", "1");
    assert_eq!(f.add("DUNE - Frank Herbert.mobi", "2"), first);
    let other = f.add("dune - frank herbert.pdf", "3");
    assert_ne!(other, first);
    let third = f.add("Dune - Frank Herbert.PDF", "4");
    assert_ne!(third, first);
    assert_eq!(
        f.names(),
        [
            "Dune - Frank Herbert (3).pdf",
            "Dune - Frank Herbert.mobi",
            "Dune - Frank Herbert.pdf",
            "dune - frank herbert (2).pdf",
        ]
    );
    assert_eq!(f.library.book(first).unwrap().files.len(), 2);
}

#[test]
fn adopting_leaves_the_file_where_it_is() {
    let f = Fixture::new();
    fs::write(f.path("odd_name.pdf"), "1").unwrap();
    let outcome = f.library.add(f.path("odd_name.pdf")).unwrap();
    assert_eq!(outcome.kind, AddKind::NewBook);
    assert_eq!(f.names(), ["odd_name.pdf"]);
    let again = f.library.add(f.path("odd_name.pdf")).unwrap();
    assert_eq!(again.kind, AddKind::Duplicate);
}

#[test]
fn rescan_follows_renames() {
    let f = Fixture::new();
    let a = f.add("A - X.pdf", "a");
    let b = f.add("B - X.pdf", "b");
    let c = f.add("C - X.pdf", "c");
    let d = f.add("D - X.pdf", "d");
    fs::rename(f.path("A - X.pdf"), f.path("tmp")).unwrap();
    fs::rename(f.path("B - X.pdf"), f.path("A - X.pdf")).unwrap();
    fs::rename(f.path("tmp"), f.path("B - X.pdf")).unwrap();
    fs::rename(f.path("C - X.pdf"), f.path("نیا نام.pdf")).unwrap();
    fs::rename(f.path("D - X.pdf"), f.outside.join("d")).unwrap();
    fs::write(f.path("E - X.pdf"), "e").unwrap();
    fs::write(f.path("E - X.mobi"), "e2").unwrap();
    fs::write(f.path("copy.pdf"), "a").unwrap();
    for other in ["notes.md", "photo.png", "plain.txt"] {
        fs::write(f.path(other), other).unwrap();
    }

    let report = f.library.rescan().unwrap();
    assert_eq!(report.renamed.len(), 3, "{report:?}");
    assert_eq!(report.missing, ["D - X.pdf"]);
    assert_eq!(report.adopted.len(), 2);
    assert_eq!(report.adopted[0].book_id, report.adopted[1].book_id);
    assert_eq!(report.duplicates.len(), 1);
    assert_eq!(report.ignored, ["notes.md", "photo.png", "plain.txt"]);
    let name = |id| f.library.book(id).unwrap().files[0].name.clone();
    assert_eq!(name(a), "B - X.pdf");
    assert_eq!(name(b), "A - X.pdf");
    assert_eq!(name(c), "نیا نام.pdf");
    assert!(f.library.book(d).unwrap().files[0].missing);

    let second = f.library.rescan().unwrap();
    assert_eq!((second.unchanged, second.missing.len()), (5, 1));
    assert!(second.renamed.is_empty() && second.adopted.is_empty());

    fs::rename(f.outside.join("d"), f.path("D back.pdf")).unwrap();
    f.library.rescan().unwrap();
    let back = &f.library.book(d).unwrap().files[0];
    assert_eq!((back.missing, back.name.as_str()), (false, "D back.pdf"));
}

#[test]
fn rescan_sees_changed_contents() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "a");
    fs::write(f.path("A - X.pdf"), "changed").unwrap();
    assert_eq!(f.library.rescan().unwrap().changed, ["A - X.pdf"]);
    assert_eq!(f.library.book(id).unwrap().files[0].size, 7);
    assert_eq!(f.library.rescan().unwrap().unchanged, 1);
}

#[test]
fn adding_a_missing_file_restores_it() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "a");
    fs::remove_file(f.path("A - X.pdf")).unwrap();
    f.library.rescan().unwrap();
    let outcome = f.library.add(f.outside.join("A - X.pdf")).unwrap();
    assert_eq!((outcome.kind, outcome.book_id), (AddKind::Restored, id));
    assert!(!f.library.book(id).unwrap().files[0].missing);
}

#[test]
fn editing_renames_all_formats() {
    let f = Fixture::new();
    let id = f.add("Old - X.pdf", "1");
    f.add("Old - X.mobi", "2");
    f.add("New - X.pdf", "3");
    let book = f.library.update(id, titled("New")).unwrap();
    assert_eq!(book.title, "New");
    assert_eq!(
        f.names(),
        ["New - X (2).mobi", "New - X (2).pdf", "New - X.pdf"]
    );
    f.library.update(id, titled("new")).unwrap();
    f.library.update(id, titled("NEW")).unwrap();
    assert_eq!(
        f.names(),
        ["NEW - X (2).mobi", "NEW - X (2).pdf", "New - X.pdf"]
    );
    assert_eq!(f.library.rescan().unwrap().unchanged, 3);

    let update = BookUpdate {
        tags: Some(vec!["t".into(), "T".into(), " ".into()]),
        rating: Some(7),
        series: Some("S".into()),
        series_index: Some(1.5),
        ..BookUpdate::default()
    };
    let book = f.library.update(id, update).unwrap();
    assert_eq!(book.tags, ["t"]);
    assert_eq!((book.rating, book.series_index), (Some(7), Some(1.5)));
    let update = BookUpdate {
        rating: Some(0),
        series: Some(String::new()),
        ..BookUpdate::default()
    };
    let book = f.library.update(id, update).unwrap();
    assert_eq!(
        (book.rating, book.series, book.series_index),
        (None, None, None)
    );
    assert!(f.library.update(id, titled("  ")).is_err());
    assert!(matches!(
        f.library.update(999, titled("x")),
        Err(Error::BookNotFound(999))
    ));
}

#[test]
fn case_only_rename() {
    let f = Fixture::new();
    let id = f.add("dune - x.pdf", "1");
    f.library.update(id, titled("Dune")).unwrap();
    assert_eq!(f.names(), ["Dune - x.pdf"]);
}

#[test]
fn a_failed_database_write_undoes_the_files() {
    let f = Fixture::new();
    let id = f
        .library
        .add(f.file("a.epub", epub("Old", "X", Some(JPEG))))
        .unwrap()
        .book_id;
    let covers = || names(&f.path(".library/covers")).len();

    f.break_writes("UPDATE", "files");
    assert!(f.library.update(id, titled("New")).is_err());
    assert_eq!(f.names(), ["Old - X.epub"]);
    assert_eq!(f.library.book(id).unwrap().title, "Old");
    f.repair_writes();

    f.break_writes("DELETE", "books");
    assert!(f.library.delete(id).is_err());
    assert_eq!(f.names(), ["Old - X.epub"]);
    assert_eq!(covers(), 1);
    f.repair_writes();

    f.break_writes("INSERT", "files");
    let other = f.file("b.epub", epub("Other", "X", Some(b"\xFF\xD8\xFF other")));
    assert!(f.library.add(other).is_err());
    assert_eq!(f.names(), ["Old - X.epub"]);
    assert_eq!(covers(), 1);
    assert_eq!(f.books().len(), 1);
    assert!(names(&f.path(".library/tmp")).is_empty());
    f.repair_writes();
    assert_eq!(f.library.rescan().unwrap().unchanged, 1);
}

#[test]
fn a_crash_between_file_and_database_heals() {
    let f = Fixture::new();
    // Copied, but never recorded: adding again takes the file that is there
    fs::write(f.path("A - X.pdf"), "a").unwrap();
    f.add("A - X.pdf", "a");
    assert_eq!(f.names(), ["A - X.pdf"]);
    fs::write(f.path("B - X.pdf"), "not b").unwrap();
    f.add("B - X.pdf", "b");
    assert_eq!(f.names(), ["A - X.pdf", "B - X (2).pdf", "B - X.pdf"]);
    assert_eq!(fs::read(f.path("B - X.pdf")).unwrap(), b"not b");

    fs::write(f.path(".library/tmp/half"), "h").unwrap();
    let again = Library::open(f.library.folder()).unwrap();
    assert!(names(&f.path(".library/tmp")).is_empty());
    assert_eq!(again.rescan().unwrap().unchanged, 2);
}

#[test]
fn delete_goes_to_the_trash() {
    let f = Fixture::new();
    let id = f
        .library
        .add(f.file("a.epub", epub("T", "X", Some(JPEG))))
        .unwrap()
        .book_id;
    f.add("T - X.pdf", "p");
    let deleted = f.library.delete(id).unwrap();
    let trash = names(&deleted.trash_folder);
    assert_eq!(trash.len(), 4, "{trash:?}");
    assert!(trash.contains(&"T - X.epub".into()) && trash.contains(&"book.json".into()));
    assert!(f.names().is_empty());
    assert!(matches!(f.library.book(id), Err(Error::BookNotFound(_))));
    let back = f
        .library
        .add(deleted.trash_folder.join("T - X.epub"))
        .unwrap();
    assert_eq!(back.kind, AddKind::NewBook);
}

#[test]
fn covers() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "a");
    let first = f
        .library
        .set_cover(id, Some(JPEG.to_vec()))
        .unwrap()
        .cover
        .unwrap();
    let png = b"\x89PNG\r\n".to_vec();
    let second = f.library.set_cover(id, Some(png)).unwrap().cover.unwrap();
    assert!(!first.exists() && second.exists());
    assert!(f.library.set_cover(id, Some(b"text".to_vec())).is_err());
    assert!(second.exists());
    assert_eq!(f.library.set_cover(id, None).unwrap().cover, None);
}

#[test]
fn reading_state_and_highlights() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "a");
    assert_eq!(f.library.book(id).unwrap().reading, ReadingState::default());
    let state = ReadingState {
        percent: Some(42.5),
        status: ReadingStatus::Reading,
        rating: Some(4),
        review: Some("اچھی".into()),
        last_read: Some("2026-12-01".into()),
    };
    let book = f.library.set_reading_state(id, state.clone()).unwrap();
    assert_eq!(book.reading, state);
    let highlight = Highlight {
        text: "متن".into(),
        page: Some(3),
        ..Highlight::default()
    };
    f.library
        .set_highlights(id, vec![highlight.clone(); 2])
        .unwrap();
    f.library
        .set_highlights(id, vec![highlight.clone()])
        .unwrap();
    let stored = f.library.highlights(id).unwrap();
    let expected = Highlight {
        id: stored[0].id,
        ..highlight
    };
    assert_eq!(stored, [expected]);
    assert_eq!(f.library.book(id).unwrap().highlight_count, 1);
    let bad = ReadingState {
        percent: Some(f64::NAN),
        ..ReadingState::default()
    };
    assert!(f.library.set_reading_state(id, bad).is_err());
}

fn place_at(place: &str, percent: f64) -> Place {
    Place {
        place: Some(place.into()),
        percent,
        dom_version: Some(20240114),
        ..Place::default()
    }
}

#[test]
fn places_of_mac_and_device() {
    let f = Fixture::new();
    let id = f.add("A - X.epub", "a");
    let places = |format: &str| f.library.places(id, format.into()).unwrap();
    assert_eq!(places("epub"), Places::default());
    assert!(!f.library.was_read_on_mac(id).unwrap());

    let device = place_at("/body/p[1]/text().0", 10.0);
    let save = |p: &Place| f.library.save_device_place(id, "EPUB".into(), p.clone());
    assert!(save(&device).unwrap());
    assert_eq!(f.library.book(id).unwrap().reading, ReadingState::default());
    f.sql("UPDATE places SET updated_at = 5");
    // Another font size moves the percentage, but not the place
    let resized = Place {
        percent: 11.0,
        ..device
    };
    assert!(!save(&resized).unwrap());
    let stored = places("epub").device.unwrap();
    assert_eq!((stored.percent, stored.updated_at), (11.0, 5));
    assert!(save(&place_at("/body/p[2]/text().0", 11.0)).unwrap());
    assert!(places("epub").device.unwrap().updated_at > 5);

    let mac = place_at("/body/p[3]/text().0", 30.0);
    let book = f
        .library
        .save_place(id, "epub".into(), mac.clone())
        .unwrap();
    assert_eq!(book.reading.percent, Some(30.0));
    assert_eq!(book.reading.status, ReadingStatus::Reading);
    assert_eq!(book.reading.last_read.unwrap().len(), 10);
    let both = places("epub");
    let stored = both.mac.unwrap();
    assert_eq!(
        Place {
            updated_at: 0,
            ..stored.clone()
        },
        mac
    );
    assert!(stored.updated_at > 5);
    assert_eq!(both.device.unwrap().percent, 11.0);
    assert_eq!(places("pdf"), Places::default());
    assert!(f.library.was_read_on_mac(id).unwrap());

    for status in [ReadingStatus::Finished, ReadingStatus::OnHold] {
        let state = ReadingState {
            status,
            ..ReadingState::default()
        };
        f.library.set_reading_state(id, state).unwrap();
        let page = Place {
            page: Some(7),
            percent: 50.0,
            ..Place::default()
        };
        let book = f.library.save_place(id, "pdf".into(), page).unwrap();
        assert_eq!(
            (book.reading.status, book.reading.percent),
            (status, Some(50.0))
        );
    }
    assert_eq!(places("pdf").mac.unwrap().page, Some(7));

    for bad in [
        Place::default(),
        place_at("/a", 100.5),
        place_at("/a", f64::NAN),
        Place {
            page: Some(0),
            ..Place::default()
        },
    ] {
        assert!(f.library.save_place(id, "epub".into(), bad).is_err());
    }
    let missing = f
        .library
        .save_place(id + 1, "epub".into(), place_at("/a", 1.0));
    assert!(matches!(missing, Err(Error::BookNotFound(_))));

    let trash = f.library.delete(id).unwrap().trash_folder;
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(trash.join("book.json")).unwrap()).unwrap();
    assert_eq!(json["places"]["pdf"]["mac"]["page"], 7);
}

#[test]
fn highlights_of_mac_and_device() {
    let f = Fixture::new();
    let id = f.add("A - X.epub", "a");
    let on_device = |text: &str, start: &str| Highlight {
        text: text.into(),
        start: Some(start.into()),
        end: Some(format!("{start}9")),
        ..Highlight::default()
    };
    let new = |text: &str, start: &str| NewHighlight {
        text: text.into(),
        start: Some(start.into()),
        end: Some(format!("{start}9")),
        color: Some("yellow".into()),
        ..NewHighlight::default()
    };
    let texts = || -> Vec<String> {
        let all = f.library.highlights(id).unwrap();
        all.into_iter().map(|h| h.text).collect()
    };
    let mine = f.library.add_highlight(id, new("mine", "/a.")).unwrap();
    assert_eq!(
        (mine.source, mine.created.as_ref().unwrap().len()),
        (Source::Mac, 19)
    );
    assert_eq!(
        f.library.highlights(id).unwrap(),
        std::slice::from_ref(&mine)
    );

    let synced = vec![on_device("mine too", "/a."), on_device("one", "/b.")];
    assert!(f.library.set_highlights(id, synced.clone()).unwrap());
    assert!(!f.library.set_highlights(id, synced.clone()).unwrap());
    assert_eq!(texts(), ["one", "mine"]);

    let theirs = f.library.highlights(id).unwrap()[0].clone();
    assert_eq!(theirs.source, Source::Device);
    let same = f.library.update_highlight(theirs.id, None, None).unwrap();
    assert_eq!(same, theirs);
    let noted = f
        .library
        .update_highlight(theirs.id, Some("note".into()), None)
        .unwrap();
    assert_eq!(
        (noted.id, noted.source, noted.note.as_deref()),
        (theirs.id, Source::Mac, Some("note"))
    );
    assert!(!f.library.set_highlights(id, synced).unwrap());
    assert_eq!(texts(), ["mine", "one"]);
    let cleared = f
        .library
        .update_highlight(theirs.id, Some(String::new()), Some("red".into()))
        .unwrap();
    assert_eq!(
        (cleared.note, cleared.color.as_deref()),
        (None, Some("red"))
    );

    f.library
        .set_highlights(id, vec![on_device("two", "/c.")])
        .unwrap();
    f.library.set_highlights(id, vec![]).unwrap();
    assert_eq!(texts(), ["mine", "one"]);
    f.library.delete_highlight(mine.id).unwrap();
    assert_eq!(texts(), ["one"]);
    assert!(matches!(
        f.library.delete_highlight(mine.id),
        Err(Error::HighlightNotFound(_))
    ));
    assert!(f.library.update_highlight(mine.id, None, None).is_err());

    let pdf = f.add("B - X.pdf", "b");
    let area = NewHighlight {
        text: "two  words".into(),
        page: Some(3),
        rects: Some(r#"[{"page":3,"x":1,"y":2,"w":3,"h":4}]"#.into()),
        ..NewHighlight::default()
    };
    f.library.add_highlight(pdf, area.clone()).unwrap();
    let same = Highlight {
        text: "two words".into(),
        page: Some(3),
        ..Highlight::default()
    };
    let other = Highlight {
        page: Some(4),
        ..same.clone()
    };
    f.library.set_highlights(pdf, vec![same, other]).unwrap();
    let pages: Vec<_> = f.library.highlights(pdf).unwrap();
    let pages: Vec<_> = pages.iter().map(|h| (h.source, h.page)).collect();
    assert_eq!(pages, [(Source::Device, Some(4)), (Source::Mac, Some(3))]);

    for bad in [
        NewHighlight {
            end: None,
            ..new("x", "/x.")
        },
        NewHighlight {
            page: None,
            ..area.clone()
        },
        NewHighlight {
            rects: Some("nonsense".into()),
            ..area
        },
    ] {
        assert!(f.library.add_highlight(id, bad).is_err());
    }
    assert!(f.library.add_highlight(99, new("x", "/x.")).is_err());
}

#[test]
fn search_sort_and_page() {
    let f = Fixture::new();
    let urdu = f.add("كتابِ عِشق - علي احمد.pdf", "1");
    let dune = f.add("The Dune - Frank Herbert.pdf", "2");
    f.add("Éclair - Zoë Ant.pdf", "3");
    let update = BookUpdate {
        tags: Some(vec!["Science Fiction".into(), "Art".into()]),
        series: Some("Dune Saga".into()),
        ..BookUpdate::default()
    };
    f.library.update(dune, update).unwrap();
    let update = BookUpdate {
        tags: Some(vec!["Party".into()]),
        identifiers: Some(BTreeMap::from([("isbn".into(), "1".into())])),
        ..BookUpdate::default()
    };
    f.library.update(urdu, update).unwrap();

    let urdu_title = "كتابِ عِشق";
    assert_eq!(f.find("کتاب"), [urdu_title]);
    assert_eq!(f.find("author:علی عشق"), [urdu_title]);
    assert_eq!(f.find("eclair ZOE"), ["Éclair"]);
    assert_eq!(f.find(r#"tag:"science fiction""#), ["The Dune"]);
    assert_eq!(f.find("series:saga"), ["The Dune"]);
    assert_eq!(f.find("tag:art").len(), 2);
    assert_eq!(f.find("tag:=art"), ["The Dune"]);
    assert!(f.find("title:herbert").is_empty());
    assert!(f.find("100% ' OR").is_empty());

    assert_eq!(f.find(""), ["The Dune", "Éclair", urdu_title]);
    let query = SearchQuery {
        sort: SortField::Series,
        descending: true,
        offset: 1,
        limit: Some(1),
        ..SearchQuery::default()
    };
    let page = f.library.search(query).unwrap();
    assert_eq!((page.total, page.books.len()), (3, 1));
    assert_eq!(page.books[0].title, "Éclair");

    let tags = f.library.facet(Facet::Tag).unwrap();
    assert_eq!(tags.len(), 3);
    assert_eq!((tags[0].value.as_str(), tags[0].books), ("Art", 1));
}

#[test]
fn several_threads_and_handles() {
    let f = Fixture::new();
    let files: Vec<_> = (0..8)
        .map(|i| f.file(&format!("Same - Name.{i}.pdf"), format!("{i}")))
        .collect();
    std::thread::scope(|scope| {
        for (i, file) in files.into_iter().enumerate() {
            let library = if i % 2 == 0 {
                f.library.clone()
            } else {
                Library::open(f.library.folder()).unwrap()
            };
            scope.spawn(move || {
                let id = library.add(file).unwrap().book_id;
                let update = BookUpdate {
                    title: Some("Same".into()),
                    authors: Some(vec!["Name".into()]),
                    ..BookUpdate::default()
                };
                library.update(id, update).unwrap();
            });
        }
    });
    assert_eq!(f.names().len(), 8);
    assert_eq!(f.library.rescan().unwrap().unchanged, 8);
}

fn file_id(f: &Fixture, book: i64) -> i64 {
    f.library.book(book).unwrap().files[0].id
}

#[test]
fn replacing_keeps_the_first_original() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "first");
    let file = file_id(&f, id);
    let originals = || names(&f.path(".library/originals"));
    assert!(matches!(
        f.library.restore_original(file),
        Err(Error::NoOriginal(_))
    ));

    f.library
        .replace_file(file, f.file("same.pdf", "first"))
        .unwrap();
    assert!(originals().is_empty());

    let source = f.file("clean.PDF", "second");
    let book = f.library.replace_file(file, source.clone()).unwrap();
    assert!(source.exists());
    assert_eq!((book.files[0].size, book.files[0].has_original), (6, true));
    assert_eq!(book.files[0].name, "A - X.pdf");
    let once = book.files[0].sha256.clone();
    let book = f
        .library
        .replace_file(file, f.file("c.pdf", "third!!"))
        .unwrap();
    assert_ne!(book.files[0].sha256, once);
    assert_eq!(fs::read(f.path("A - X.pdf")).unwrap(), b"third!!");
    assert_eq!(originals().len(), 1);

    let report = f.library.rescan().unwrap();
    assert_eq!(
        (report.unchanged, report.adopted.len(), report.changed.len()),
        (1, 0, 0)
    );
    let again = f.library.add(f.outside.join("A - X.pdf")).unwrap();
    assert_eq!((again.kind, again.book_id), (AddKind::Duplicate, id));
    f.library.update(id, titled("New")).unwrap();

    let book = f.library.restore_original(file).unwrap();
    assert!(!book.files[0].has_original);
    assert_eq!(fs::read(f.path("New - X.pdf")).unwrap(), b"first");
    assert!(originals().is_empty());
    assert_eq!(f.library.rescan().unwrap().unchanged, 1);

    let wrong = f.library.replace_file(file, f.file("c.epub", "x"));
    assert!(matches!(wrong, Err(Error::WrongFormat { .. })));
    let unknown = f.library.replace_file(999, f.file("d.pdf", "x"));
    assert!(matches!(unknown, Err(Error::FileNotFound(999))));
}

#[test]
fn failed_replacements_change_nothing() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "first");
    let file = file_id(&f, id);
    let second = f.file("c.pdf", "second");
    let contents = || fs::read_to_string(f.path("A - X.pdf")).unwrap();

    f.break_writes("UPDATE OF sha256", "files");
    assert!(f.library.replace_file(file, second.clone()).is_err());
    assert_eq!(contents(), "first");
    assert!(!f.library.book(id).unwrap().files[0].has_original);
    assert!(names(&f.path(".library/originals")).is_empty());
    f.repair_writes();

    f.library.replace_file(file, second).unwrap();
    f.break_writes("UPDATE OF sha256", "files");
    assert!(f.library.restore_original(file).is_err());
    assert_eq!(contents(), "second");
    assert!(f.library.book(id).unwrap().files[0].has_original);
    f.repair_writes();
    assert!(names(&f.path(".library/tmp")).is_empty());

    // A crash after the swap: the file is new, the hash is not
    fs::write(f.path("A - X.pdf"), "third...").unwrap();
    let report = f.library.rescan().unwrap();
    assert_eq!((report.changed.len(), report.adopted.len()), (1, 0));
    f.library.restore_original(file).unwrap();
    assert_eq!(contents(), "first");
}

#[test]
fn originals_follow_a_deleted_book() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "first");
    f.library
        .replace_file(file_id(&f, id), f.file("c.pdf", "second"))
        .unwrap();
    let trash = f.library.delete(id).unwrap().trash_folder;
    assert_eq!(fs::read(trash.join("A - X.pdf")).unwrap(), b"second");
    assert_eq!(
        fs::read(trash.join("originals/A - X.pdf")).unwrap(),
        b"first"
    );
    assert!(names(&f.path(".library/originals")).is_empty());
}

#[test]
fn the_original_in_place_of_a_missing_replaced_file() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "first");
    f.library
        .replace_file(file_id(&f, id), f.file("c.pdf", "second"))
        .unwrap();
    fs::remove_file(f.path("A - X.pdf")).unwrap();
    fs::write(f.path("other.pdf"), "first").unwrap();
    let report = f.library.rescan().unwrap();
    assert_eq!(report.returned, ["other.pdf"]);
    assert!(report.missing.is_empty() && report.adopted.is_empty());
    assert_eq!(f.library.book(id).unwrap().files[0].name, "other.pdf");
}

#[test]
fn adding_a_format_to_a_certain_book() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "1");
    let other = f.add("B - Y.pdf", "2");
    let epub_file = f.file("z.epub", epub("Different", "Z", None));
    let outcome = f.library.add_format(id, epub_file).unwrap();
    assert_eq!((outcome.kind, outcome.book_id), (AddKind::NewFormat, id));
    assert_eq!(outcome.file_name, "A - X.epub");
    assert_eq!(f.library.book(id).unwrap().title, "A");

    let taken = f.library.add_format(id, f.file("new.pdf", "3"));
    assert!(matches!(taken, Err(Error::FormatExists { .. })));
    let known = f.file("b.mobi", "2");
    let outcome = f.library.add_format(id, known).unwrap();
    assert_eq!((outcome.kind, outcome.book_id), (AddKind::Duplicate, other));
    assert!(matches!(
        f.library.add_format(99, f.file("n.pdf", "4")),
        Err(Error::BookNotFound(99))
    ));

    fs::write(f.path("loose.fb2"), "5").unwrap();
    let outcome = f.library.add_format(id, f.path("loose.fb2")).unwrap();
    assert_eq!((outcome.kind, outcome.book_id), (AddKind::NewFormat, id));
    assert!(f.path("loose.fb2").exists());

    fs::remove_file(f.path("A - X.pdf")).unwrap();
    f.library.rescan().unwrap();
    assert!(f.library.add_format(id, f.outside.join("new.pdf")).is_err());
    let back = f
        .library
        .add_format(id, f.outside.join("A - X.pdf"))
        .unwrap();
    assert_eq!((back.kind, back.book_id), (AddKind::Restored, id));
}

#[test]
fn statistics() {
    let f = Fixture::new();
    let a = f.add("A - X.pdf", "1");
    let b = f.add("B - X.pdf", "2");
    let c = f.add("C - X.pdf", "3");
    let book = f
        .library
        .set_statistics(a, Some(100), Some(5_000_000_000))
        .unwrap();
    assert_eq!((book.pages, book.words), (Some(100), Some(5_000_000_000)));
    f.library.set_statistics(b, Some(300), None).unwrap();
    let query = SearchQuery {
        sort: SortField::Pages,
        descending: true,
        ..SearchQuery::default()
    };
    let page = f.library.search(query).unwrap();
    let ids: Vec<i64> = page.books.iter().map(|b| b.id).collect();
    assert_eq!(ids, [b, a, c]);
    assert_eq!(f.library.set_statistics(a, None, None).unwrap().pages, None);
    assert!(f.library.set_statistics(99, None, None).is_err());
}

#[test]
fn duplicate_books() {
    let f = Fixture::new();
    let mut next = 0;
    let mut add = |title: &str, authors: &[&str]| {
        next += 1;
        let id = f.add(&format!("{next}.pdf"), &next.to_string());
        let update = BookUpdate {
            title: Some(title.into()),
            authors: Some(authors.iter().map(|a| a.to_string()).collect()),
            ..BookUpdate::default()
        };
        f.library.update(id, update).unwrap();
        id
    };
    let a = add("Gulistan!", &["Saadi Shirazi"]);
    let k = add("کتاب", &["علی"]);
    let b = add("The Rest", &["Saadi Shirazi"]);
    let c = add("gulistān", &["Shirazi, Saadi", "Translator"]);
    let d = add("Gulistan", &["Translator"]);
    add("Gulistan", &["Someone Else"]);
    add("Gulistan", &[]);
    add("Gulistan", &[]);
    let l = add("كتاب", &["علي"]);
    assert_eq!(f.library.duplicates().unwrap(), [vec![a, c, d], vec![k, l]]);
    f.library.delete(c).unwrap();
    f.library.delete(l).unwrap();
    assert!(f.library.duplicates().unwrap().is_empty());
    assert!(f.library.book(b).is_ok());
}

#[test]
fn rescanning_often_is_quiet() {
    let f = Fixture::new();
    f.add("A - X.pdf", "a");
    fs::write(f.path("copy.pdf"), "a").unwrap();
    f.library.rescan().unwrap();
    let state = || {
        ["library.db", "library.db-wal", "lock"].map(|name| {
            let meta = fs::metadata(f.path(".library").join(name)).unwrap();
            (meta.len(), meta.modified().unwrap())
        })
    };
    let before = state();
    for _ in 0..3 {
        assert_eq!(f.library.rescan().unwrap().duplicates.len(), 1);
    }
    assert_eq!(state(), before);

    let whole = epub("Whole", "Z", None);
    fs::write(f.path("w.epub"), &whole[..whole.len() / 2]).unwrap();
    let report = f.library.rescan().unwrap();
    assert_eq!((report.problems.len(), report.adopted.len()), (1, 0));
    fs::write(f.path("w.epub"), &whole).unwrap();
    assert_eq!(f.library.rescan().unwrap().adopted.len(), 1);
    assert_eq!(f.find("whole"), ["Whole"]);
}

fn shelf() -> Fixture {
    let f = Fixture::new();
    let dracula = f.add("Dracula - Bram Stoker.epub", "1");
    let diwan = f.add("دیوان - غالب.pdf", "2");
    let peace = f.add("War and Peace - Leo Tolstoy.mobi", "3");
    let alive = f.add("Dead or Alive - Why Not.pdf", "4");
    let tags = |t: &[&str]| Some(t.iter().map(|s| s.to_string()).collect());
    let update = |id, update| {
        f.library.update(id, update).unwrap();
    };
    update(
        dracula,
        BookUpdate {
            tags: tags(&["Horror"]),
            rating: Some(7),
            publisher: Some("Archibald Constable".into()),
            pubdate: Some("1897-05-26".into()),
            languages: tags(&["eng"]),
            description: Some(
                "<p class=\"div\">A <b>count</b> from Transylvania &amp; after</p>".into(),
            ),
            identifiers: Some(BTreeMap::from([(
                "isbn".into(),
                "978-0-14-143984-6".into(),
            )])),
            series: Some("Gothic".into()),
            series_index: Some(2.0),
            ..BookUpdate::default()
        },
    );
    update(
        diwan,
        BookUpdate {
            tags: tags(&["Poetry"]),
            rating: Some(10),
            publisher: Some("مطبع نظامی".into()),
            pubdate: Some("1957".into()),
            languages: tags(&["urd"]),
            ..BookUpdate::default()
        },
    );
    update(
        peace,
        BookUpdate {
            tags: tags(&["Drama"]),
            rating: Some(6),
            pubdate: Some("1869-03".into()),
            languages: tags(&["ben", "eng"]),
            ..BookUpdate::default()
        },
    );
    let _ = alive;
    let state = |status, percent, last_read: &str| ReadingState {
        status,
        percent: Some(percent),
        last_read: Some(last_read.into()),
        ..ReadingState::default()
    };
    let reading = state(ReadingStatus::Reading, 41.6, "2026-03-05 10:00:00");
    f.library.set_reading_state(dracula, reading).unwrap();
    let finished = state(ReadingStatus::Finished, 100.0, "2025-12-31");
    f.library.set_reading_state(diwan, finished).unwrap();
    let held = state(ReadingStatus::OnHold, 10.0, "2024-01-01");
    f.library.set_reading_state(peace, held).unwrap();
    f.library
        .set_statistics(dracula, Some(400), Some(160_000))
        .unwrap();
    f.library.set_statistics(diwan, Some(90), None).unwrap();
    f.library.set_cover(diwan, Some(JPEG.to_vec())).unwrap();
    let mark = NewHighlight {
        text: "blood is the life".into(),
        note: Some("Renfield".into()),
        start: Some("/a.".into()),
        end: Some("/b.".into()),
        ..NewHighlight::default()
    };
    f.library.add_highlight(dracula, mark).unwrap();
    // 2020-06-15 12:00 UTC, the same day everywhere
    f.sql(&format!(
        "UPDATE books SET added_at = 1592222400, modified_at = 1592222400 WHERE id = {diwan}"
    ));
    f
}

fn found(f: &Fixture, query: &str) -> String {
    let mut titles: Vec<&str> = f
        .find(query)
        .iter()
        .map(|t| match t.as_str() {
            "Dracula" => "D",
            "دیوان" => "G",
            "War and Peace" => "W",
            "Dead or Alive" => "A",
            other => panic!("{other}"),
        })
        .collect();
    titles.sort_unstable();
    titles.concat()
}

#[track_caller]
fn finds(f: &Fixture, cases: &[(&str, &str)]) {
    for (query, expected) in cases {
        assert_eq!(found(f, query), *expected, "{query}");
    }
}

#[test]
fn search_operators_and_brackets() {
    let f = shelf();
    finds(
        &f,
        &[
            ("war and peace", "W"),
            ("why not", "A"),
            ("dead or alive", "A"),
            ("war AND peace", "W"),
            ("dracula OR dead", "AD"),
            ("NOT dracula", "AGW"),
            ("tag:horror and not author:stoker", ""),
            ("tag:horror or tag:poetry", "DG"),
            ("not tag:horror", "AGW"),
            ("not not tag:horror", "D"),
            ("(tag:poetry or tag:drama) rating:>=4", "G"),
            ("tag:poetry or tag:drama rating:>=4", "G"),
            ("tag:drama or tag:poetry rating:>=4", "GW"),
            ("not (tag:poetry or tag:drama)", "AD"),
            ("not(tag:poetry)", ""),
            (r#"tag:horror "or" tag:poetry"#, ""),
            ("Tag:horror OR title:peace", "DW"),
        ],
    );
}

#[test]
fn search_the_other_fields() {
    let f = shelf();
    finds(
        &f,
        &[
            ("publisher:constable", "D"),
            ("publisher:نظامی", "G"),
            (r#"publisher:"=archibald constable""#, "D"),
            ("publisher:=constable", ""),
            ("language:urd", "G"),
            ("language:ur", "G"),
            ("languages:Urdu", "G"),
            ("language:اردو", "G"),
            ("language:en", "DW"),
            ("language:Bengali", "W"),
            ("format:pdf", "AG"),
            ("formats:EPUB", "D"),
            ("format:azw", ""),
            ("identifier:isbn", "D"),
            ("identifier:isbn:978", "D"),
            ("isbn:9780141439846", "D"),
            ("isbn:14-3984", "D"),
            ("identifier:doi", ""),
            ("description:transylvania", "D"),
            ("comments:\"count from\"", "D"),
            ("description:div", ""),
            ("status:reading", "D"),
            ("status:unread", "A"),
            ("status:finished", "G"),
            (r#"status:"on hold""#, "W"),
            ("status:onhold", "W"),
            ("cover:true", "G"),
            ("cover:false", "ADW"),
            ("highlights:true", "D"),
            ("highlights:false", "AGW"),
            ("highlights:1", "D"),
            ("highlights:>1", ""),
            ("highlights:renfield", "D"),
        ],
    );
}

#[test]
fn search_numbers_and_dates() {
    let f = shelf();
    finds(
        &f,
        &[
            ("rating:3.5", "D"),
            ("rating:>=3.5", "DG"),
            ("rating:>3.5", "G"),
            ("rating:<4", "DW"),
            ("rating:!=5", "ADW"),
            ("not rating:>3", "AW"),
            ("rating:true", "DGW"),
            ("rating:false", "A"),
            ("rating:>=۴", "G"),
            ("rating:٥", "G"),
            ("progress:42", "D"),
            ("percent:>50", "G"),
            ("progress:<=41.6", "DW"),
            ("progress:false", "A"),
            ("pages:>100", "D"),
            ("pages:<=90", "G"),
            ("words:>1000", "D"),
            ("words:false", "AGW"),
            ("series_index:2", "D"),
            ("series_index:<2", ""),
            ("series:true", "D"),
            ("author:false", ""),
            ("tag:false", "A"),
            ("publisher:false", "AW"),
            ("pubdate:1957", "G"),
            ("pubdate:۱۹۵۷", "G"),
            ("pubdate:<1900", "DW"),
            ("pubdate:>=1897", "DG"),
            ("pubdate:1897-5", "D"),
            ("pubdate:1897-05-26", "D"),
            ("pubdate:>1897-05-25", "DG"),
            ("pubdate:1957-03", ""),
            ("pubdate:!=1957", "ADW"),
            ("pubdate:false", "A"),
            ("added:2020-06", "G"),
            ("date:<2021", "G"),
            ("added:>2021-01-01", "ADW"),
            ("added:today", "ADW"),
            ("added:>=yesterday", "ADW"),
            ("added:>7daysago", "ADW"),
            ("added:<7daysago", "G"),
            ("modified:>=1daysago", "ADW"),
            ("added:>99999999daysago", "ADGW"),
            ("added:<4000000daysago", ""),
            ("last_read:2026", "D"),
            ("last_read:<2026", "GW"),
            ("last_read:2025-12-31", "G"),
            ("last_read:false", "A"),
        ],
    );
}

#[test]
fn search_custom_columns() {
    let f = shelf();
    f.sql(
        r##"INSERT INTO custom_columns (id, label, name, datatype, is_multiple, display) VALUES
            (1, 'shelf', 'Shelf', 'text', 0, '{}'), (2, 'moods', 'Moods', 'text', 1, '{}'),
            (3, 'count', 'Count', 'int', 0, '{}'), (4, 'weight', 'Weight', 'float', 0, '{}'),
            (5, 'stars', 'Stars', 'rating', 0, '{}'), (6, 'owned', 'Owned', 'bool', 0, '{}'),
            (7, 'bought', 'Bought', 'datetime', 0, '{}'), (8, 'cycle', 'Cycle', 'series', 0, '{}'),
            (9, 'notes', 'Notes', 'comments', 0, '{}');"##,
    );
    let id = |title: &str| f.books().iter().find(|b| b.title == title).unwrap().id;
    let set = |title, label: &str, value| {
        f.library
            .set_custom_value(id(title), label.into(), Some(value))
            .unwrap();
    };
    set("Dracula", "shelf", CustomValue::Text("Top left".into()));
    let moods = vec!["Dark".to_owned(), "اداس".to_owned()];
    set("Dracula", "moods", CustomValue::List(moods));
    set("دیوان", "moods", CustomValue::List(Vec::new()));
    set("Dracula", "count", CustomValue::Integer(3));
    set("دیوان", "count", CustomValue::Integer(12));
    set("Dracula", "weight", CustomValue::Float(1.5));
    set("Dracula", "stars", CustomValue::Integer(9));
    set("Dracula", "owned", CustomValue::Bool(true));
    set("دیوان", "owned", CustomValue::Bool(false));
    set(
        "Dracula",
        "bought",
        CustomValue::Date("2020-01-02T12:00:00+00:00".into()),
    );
    set("دیوان", "bought", CustomValue::Date("2021-07".into()));
    let cycle = CustomValue::Series {
        name: "Carpathians".into(),
        index: Some(1.0),
    };
    set("Dracula", "cycle", cycle);
    set(
        "Dracula",
        "notes",
        CustomValue::Text("<i>lent</i> to Mina".into()),
    );
    finds(
        &f,
        &[
            ("#shelf:left", "D"),
            ("#SHELF:\"=top left\"", "D"),
            ("#moods:اداس", "D"),
            ("#moods:=dark", "D"),
            ("#moods:true", "D"),
            ("#moods:false", "AGW"),
            ("#count:>3", "G"),
            ("#count:3", "D"),
            ("#count:!=3", "AGW"),
            ("#count:false", "AW"),
            ("#weight:<=1.5", "D"),
            ("#stars:4.5", "D"),
            ("#stars:>=4", "D"),
            ("#owned:true", "D"),
            ("#owned:yes", "D"),
            ("#owned:no", "G"),
            ("#owned:false", "AGW"),
            ("#bought:2020", "D"),
            ("#bought:>2020-12-31", "G"),
            ("#bought:2020-01-02", "D"),
            ("#cycle:carpath", "D"),
            ("#notes:\"lent to\"", "D"),
            ("#shelf:left or #count:12", "DG"),
            // No such column: words like any others
            ("#nothing:left", ""),
        ],
    );
}

#[test]
fn search_is_never_an_error() {
    let f = shelf();
    finds(
        &f,
        &[
            ("", "ADGW"),
            ("(", "ADGW"),
            (")", "ADGW"),
            (")) dracula ((", "D"),
            ("()", "ADGW"),
            ("tag:", "ADGW"),
            ("rating:>", "ADGW"),
            ("rating:>=", "ADGW"),
            ("pubdate:<", "ADGW"),
            ("pubdate:19", "ADGW"),
            ("pubdate:1957-", "ADGW"),
            ("added:7days", "ADGW"),
            ("added:tod", "ADGW"),
            ("status:rea", "ADGW"),
            ("cover:tr", "ADGW"),
            ("tag:horror and", "D"),
            ("tag:horror or", "D"),
            ("tag:horror not", "D"),
            ("tag:horror and (", "D"),
            ("(tag:horror or", "D"),
            ("AND dracula", "D"),
            ("not and or", ""),
            ("NOT AND OR", "ADGW"),
            // What makes no sense is searched for as words, as before
            ("rating:high", ""),
            ("cover:story", ""),
            ("status:quo", ""),
            ("foo:dracula", ""),
            ("language:foobar", ""),
            ("%' OR 1=1 --", ""),
            ("publisher:'); DROP TABLE books; --", ""),
            ("identifier:' OR 1=1 --", ""),
        ],
    );
}

#[test]
fn long_and_deep_searches() {
    let f = shelf();
    let deep =
        |open: &str, close: &str| format!("{}tag:horror{}", open.repeat(5000), close.repeat(5000));
    assert_eq!(found(&f, &deep("(", ")")), "D");
    assert_eq!(found(&f, &deep("not ", "")), "D");
    assert_eq!(found(&f, &deep("(not ", ")")).len() % 2, 1);
    found(&f, &deep("(tag:x or (", "))"));
    found(&f, &deep("(a OR b c ", ")"));
    assert_eq!(found(&f, &"dracula ".repeat(50_000)), "D");
    assert_eq!(found(&f, &"tag:horror or ".repeat(3000)), "D");
    let many: String = (0..40_000).map(|i| format!("w{i} OR ")).collect();
    assert_eq!(found(&f, &format!("dracula OR {many}")), "D");
    let fields: String = (0..3000).map(|i| format!("publisher:p{i} or ")).collect();
    assert_eq!(found(&f, &format!("{fields} publisher:constable")), "D");
    let custom = "description:count ".repeat(3000);
    assert_eq!(found(&f, &custom), "D");
}

#[test]
fn books_of_one_facet_value() {
    let fx = Fixture::new();
    let id = fx.add("Dune - Frank Herbert.pdf", "%PDF one");
    fx.add("Emma - Jane Austen.pdf", "%PDF two");
    let update = BookUpdate {
        tags: Some(vec!["Sci-Fi".into()]),
        series: Some("Dune".into()),
        ..BookUpdate::default()
    };
    fx.library.update(id, update).unwrap();
    let of = |facet, value: &str| {
        let page = fx
            .library
            .books_with(facet, value, SearchQuery::default())
            .unwrap();
        page.books.into_iter().map(|b| b.id).collect::<Vec<_>>()
    };
    assert_eq!(of(Facet::Author, "Frank Herbert"), [id]);
    assert_eq!(of(Facet::Tag, "Sci-Fi"), [id]);
    assert_eq!(of(Facet::Series, "Dune"), [id]);
    // Exactly that value, not what a search would also find
    assert!(of(Facet::Tag, "sci fi").is_empty());
    assert!(of(Facet::Author, "Herbert").is_empty());
}
