//! Adding files: new books, further formats, and files that are already known.

mod common;

use common::{epub, Fixture, JPEG};
use kashkol_library::*;
use std::fs;

#[test]
fn an_added_epub_shows_its_details_and_cover() {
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
fn a_found_file_stays_where_it_is() {
    let f = Fixture::new();
    fs::write(f.path("odd_name.pdf"), "1").unwrap();
    let outcome = f.library.add(f.path("odd_name.pdf")).unwrap();
    assert_eq!(outcome.kind, AddKind::NewBook);
    assert_eq!(f.names(), ["odd_name.pdf"]);
    let again = f.library.add(f.path("odd_name.pdf")).unwrap();
    assert_eq!(again.kind, AddKind::Duplicate);
}

#[test]
fn adding_a_missing_file_restores_it() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "a");
    fs::remove_file(f.path("A - X.pdf")).unwrap();
    f.library.scan().unwrap();
    let outcome = f.library.add(f.outside.join("A - X.pdf")).unwrap();
    assert_eq!((outcome.kind, outcome.book_id), (AddKind::Restored, id));
    assert!(!f.library.book(id).unwrap().files[0].missing);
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
    f.library.scan().unwrap();
    assert!(f.library.add_format(id, f.outside.join("new.pdf")).is_err());
    let back = f
        .library
        .add_format(id, f.outside.join("A - X.pdf"))
        .unwrap();
    assert_eq!((back.kind, back.book_id), (AddKind::Restored, id));
}
