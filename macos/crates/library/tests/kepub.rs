//! `name.kepub.epub` is a KEPUB, and libraries that noted such files as EPUB
//! before that was known keep working

mod common;

use common::Fixture;
use kashkol_library::DetailsChange;

fn renamed(title: &str) -> DetailsChange {
    DetailsChange {
        title: Some(title.to_owned()),
        ..DetailsChange::default()
    }
}

fn formats(fixture: &Fixture, id: i64) -> Vec<(String, String)> {
    let book = fixture.library.book(id).unwrap();
    book.files.into_iter().map(|f| (f.name, f.format)).collect()
}

fn pair(name: &str, format: &str) -> (String, String) {
    (name.to_owned(), format.to_owned())
}

#[test]
fn a_double_ending_is_kept() {
    let fixture = Fixture::new();
    let id = fixture.add("Dune - Herbert.kepub.epub", "kepub");
    assert_eq!(
        formats(&fixture, id),
        [pair("Dune - Herbert.kepub.epub", "kepub")]
    );
    // Its files belong together, as they share the name before the ending
    let path = fixture.file("Dune - Herbert.pdf", "pdf");
    assert_eq!(fixture.library.add(path).unwrap().book_id, id);
    fixture.library.update(id, renamed("Messiah")).unwrap();
    assert_eq!(
        fixture.names(),
        ["Messiah - Herbert.kepub.epub", "Messiah - Herbert.pdf"]
    );
}

#[test]
fn a_kepub_noted_as_epub_stays_so() {
    let fixture = Fixture::new();
    let id = fixture.add("Old.kepub.epub", "kepub");
    // As such a file was noted before
    fixture.sql("UPDATE files SET format = 'epub', stem_key = 'old.kepub'");
    fixture.library.scan().unwrap();
    std::fs::write(fixture.path("Old.kepub.epub"), "read further").unwrap();
    fixture.library.scan().unwrap();
    assert_eq!(formats(&fixture, id), [pair("Old.kepub.epub", "epub")]);

    let file = fixture.library.book(id).unwrap().files[0].id;
    let newer = fixture.file("Old.kepub.epub", "a new copy");
    fixture.library.replace_file(file, newer).unwrap();
    fixture.library.update(id, renamed("New")).unwrap();
    assert_eq!(formats(&fixture, id), [pair("New.kepub.epub", "epub")]);

    // A file of the same name that turns up in the folder belongs to it
    fixture.sql("UPDATE files SET stem_key = 'new.kepub'");
    std::fs::write(fixture.path("New.pdf"), "pdf").unwrap();
    fixture.library.scan().unwrap();
    assert_eq!(fixture.library.book(id).unwrap().files.len(), 2);
}
