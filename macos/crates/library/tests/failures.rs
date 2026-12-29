//! A write that fails or a crash leaves the books whole.

mod common;

use common::{epub, names, titled, Fixture, JPEG};
use kashkol_library::*;
use std::fs;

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
    assert_eq!(f.library.scan().unwrap().unchanged, 1);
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
    assert_eq!(again.scan().unwrap().unchanged, 2);
}
