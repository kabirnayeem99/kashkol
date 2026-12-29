//! A highlight deleted on the Mac stays deleted when the e-reader is read

use kashkol_library::{Highlight, Library, MadeBy, NewHighlight};
use tempfile::TempDir;

fn setup() -> (TempDir, Library, i64) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(dir.path().join("Books")).unwrap();
    let file = dir.path().join("Book - Writer.epub");
    std::fs::write(&file, "a book").unwrap();
    let id = library.add(file).unwrap().book_id;
    (dir, library, id)
}

fn marked(created: &str) -> Highlight {
    Highlight {
        source: MadeBy::Koreader,
        text: "words".into(),
        start: Some("/a.0".into()),
        end: Some("/a.5".into()),
        created: Some(created.into()),
        ..Highlight::default()
    }
}

fn delete_all(library: &Library, book: i64) {
    for highlight in library.highlights(book).unwrap() {
        library.delete_highlight(highlight.id).unwrap();
    }
}

#[test]
fn a_deleted_highlight_does_not_come_back() {
    let (_dir, library, id) = setup();
    let from_koreader = vec![marked("2020-01-01 10:00:00")];
    library.set_highlights(id, from_koreader.clone()).unwrap();
    delete_all(&library, id);
    assert!(!library.set_highlights(id, from_koreader).unwrap());
    assert_eq!(library.highlights(id).unwrap(), []);

    let from_kashkol = vec![Highlight {
        source: MadeBy::Kashkol,
        ..marked("2020-01-01 10:00:00")
    }];
    library
        .take_ereader_highlights(id, None, Some(from_kashkol), None)
        .unwrap();
    assert_eq!(library.highlights(id).unwrap(), []);
}

#[test]
fn one_made_anew_on_the_ereader_comes() {
    let (_dir, library, id) = setup();
    library
        .set_highlights(id, vec![marked("2020-01-01 10:00:00")])
        .unwrap();
    delete_all(&library, id);
    // After it was deleted, by any clock
    let again = marked("2999-01-02 09:00:00");
    assert!(library.set_highlights(id, vec![again.clone()]).unwrap());
    assert_eq!(library.highlights(id).unwrap().len(), 1);
    // Deleted again, neither that one nor the first comes back
    delete_all(&library, id);
    for old in [again, marked("2020-01-01 10:00:00")] {
        library.set_highlights(id, vec![old]).unwrap();
        assert_eq!(library.highlights(id).unwrap(), []);
    }
}

#[test]
fn adding_it_again_on_the_mac_clears_the_memory() {
    let (_dir, library, id) = setup();
    let from_koreader = vec![marked("2999-01-01 10:00:00")];
    library.set_highlights(id, from_koreader).unwrap();
    delete_all(&library, id);
    let undone = NewHighlight {
        text: "words".into(),
        start: Some("/a.0".into()),
        end: Some("/a.5".into()),
        ..NewHighlight::default()
    };
    library.add_highlight(id, undone).unwrap();
    delete_all(&library, id);
    // Remembered from the new one, made now, and not from the one before it,
    // whose date is far ahead
    library
        .set_highlights(id, vec![marked("2998-01-01 10:00:00")])
        .unwrap();
    assert_eq!(library.highlights(id).unwrap().len(), 1);
}
