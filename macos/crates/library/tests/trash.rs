//! Deleting a book keeps its files in the trash.

mod common;

use common::{epub, file_id, names, Fixture, JPEG};
use kashkol_library::*;
use std::fs;

#[test]
fn a_deleted_book_goes_to_the_trash_and_can_be_added_again() {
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
