//! Changing what a book shows: its details, file names, cover and page count.

mod common;

use common::{titled, Fixture, JPEG};
use kashkol_library::*;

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
    assert_eq!(f.library.scan().unwrap().unchanged, 3);

    let update = DetailsChange {
        tags: Some(vec!["t".into(), "T".into(), " ".into()]),
        rating_half_stars: Some(HalfStars(7)),
        series: Some("S".into()),
        series_index: Some(1.5),
        ..DetailsChange::default()
    };
    let book = f.library.update(id, update).unwrap();
    assert_eq!(book.tags, ["t"]);
    assert_eq!(
        (book.rating_half_stars, book.series_index),
        (Some(HalfStars(7)), Some(1.5))
    );
    let update = DetailsChange {
        rating_half_stars: Some(HalfStars(0)),
        series: Some(String::new()),
        ..DetailsChange::default()
    };
    let book = f.library.update(id, update).unwrap();
    assert_eq!(
        (book.rating_half_stars, book.series, book.series_index),
        (None, None, None)
    );
    assert!(f.library.update(id, titled("  ")).is_err());
    assert!(matches!(
        f.library.update(999, titled("x")),
        Err(Error::BookNotFound(999))
    ));
}

#[test]
fn a_change_of_case_alone_renames_the_file() {
    let f = Fixture::new();
    let id = f.add("dune - x.pdf", "1");
    f.library.update(id, titled("Dune")).unwrap();
    assert_eq!(f.names(), ["Dune - x.pdf"]);
}

#[test]
fn a_cover_can_be_set_changed_and_removed() {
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
fn page_and_word_counts_are_kept_and_sorted_by() {
    let f = Fixture::new();
    let a = f.add("A - X.pdf", "1");
    let b = f.add("B - X.pdf", "2");
    let c = f.add("C - X.pdf", "3");
    let book = f
        .library
        .set_page_and_word_count(a, Some(100), Some(5_000_000_000))
        .unwrap();
    assert_eq!((book.pages, book.words), (Some(100), Some(5_000_000_000)));
    f.library
        .set_page_and_word_count(b, Some(300), None)
        .unwrap();
    let query = SearchQuery {
        sort: SortBy::Pages,
        descending: true,
        ..SearchQuery::default()
    };
    let page = f.library.search(query).unwrap();
    let ids: Vec<i64> = page.books.iter().map(|b| b.id).collect();
    assert_eq!(ids, [b, a, c]);
    assert_eq!(
        f.library
            .set_page_and_word_count(a, None, None)
            .unwrap()
            .pages,
        None
    );
    assert!(f.library.set_page_and_word_count(99, None, None).is_err());
}
