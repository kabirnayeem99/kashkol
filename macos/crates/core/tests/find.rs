//! Which book of the library a book on the e-reader is

use kashkol_core::library_book_for;
use kashkol_koreader::EReaderBook;
use kashkol_library::Library;

fn on_ereader(uuid: &str) -> EReaderBook {
    EReaderBook {
        path: "inbox/as calibre named it.epub".into(),
        uuid: Some(uuid.into()),
        title: "Another Title".into(),
        authors: vec!["Somebody Else".into()],
        size: None,
    }
}

#[test]
fn a_book_is_known_by_its_calibre_uuid() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(dir.path().join("Books")).unwrap();
    let file = dir.path().join("Book - Writer.epub");
    std::fs::write(&file, "a book").unwrap();
    let id = library.add(file).unwrap().book_id;
    // As the import from calibre notes it
    let db = rusqlite::Connection::open(library.folder().join(".library/library.db")).unwrap();
    db.execute("UPDATE books SET calibre_uuid = 'from-calibre'", [])
        .unwrap();

    let found = library_book_for(&library, &on_ereader("from-calibre")).unwrap();
    assert_eq!(found.map(|b| b.id), Some(id));
    assert_eq!(
        library_book_for(&library, &on_ereader("unknown")).unwrap(),
        None
    );
}
