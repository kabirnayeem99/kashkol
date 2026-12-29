//! Replacing a book file keeps the original, which can be restored.

mod common;

use common::{file_id, names, titled, Fixture};
use kashkol_library::*;
use std::fs;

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

    let report = f.library.scan().unwrap();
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
    assert_eq!(f.library.scan().unwrap().unchanged, 1);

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
    let report = f.library.scan().unwrap();
    assert_eq!((report.changed.len(), report.adopted.len()), (1, 0));
    f.library.restore_original(file).unwrap();
    assert_eq!(contents(), "first");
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
    let report = f.library.scan().unwrap();
    assert_eq!(report.returned, ["other.pdf"]);
    assert!(report.missing.is_empty() && report.adopted.is_empty());
    assert_eq!(f.library.book(id).unwrap().files[0].name, "other.pdf");
}
