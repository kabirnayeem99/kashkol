//! The books of one author, tag or series

mod common;

use common::Fixture;
use kashkol_library::*;

#[test]
fn books_of_one_group() {
    let fx = Fixture::new();
    let id = fx.add("Dune - Frank Herbert.pdf", "%PDF one");
    fx.add("Emma - Jane Austen.pdf", "%PDF two");
    let update = DetailsChange {
        tags: Some(vec!["Sci-Fi".into()]),
        series: Some("Dune".into()),
        ..DetailsChange::default()
    };
    fx.library.update(id, update).unwrap();
    let of = |kind, value: &str| {
        let page = fx
            .library
            .books_in_group(kind, value, SearchQuery::default())
            .unwrap();
        page.books.into_iter().map(|b| b.id).collect::<Vec<_>>()
    };
    assert_eq!(of(BookGroup::Author, "Frank Herbert"), [id]);
    assert_eq!(of(BookGroup::Tag, "Sci-Fi"), [id]);
    assert_eq!(of(BookGroup::Series, "Dune"), [id]);
    // Exactly that value, not what a search would also find
    assert!(of(BookGroup::Tag, "sci fi").is_empty());
    assert!(of(BookGroup::Author, "Herbert").is_empty());
}
