mod common;

use common::Fixture;
use kashkol_library::{BookMatches, Progress, TextSection};
use std::fs;

fn section(chapter: &str, text: &str) -> TextSection {
    TextSection {
        chapter: chapter.to_owned(),
        page: None,
        text: text.to_owned(),
    }
}

fn index(fx: &Fixture, sections: &[(i64, Vec<TextSection>)]) {
    for book in fx.library.books_to_index().unwrap() {
        let text = sections.iter().find(|(id, _)| *id == book.book_id);
        let text = text.map(|(_, text)| text.clone()).unwrap_or_default();
        fx.library.index_text(&book.sha256, text).unwrap();
    }
}

fn counts(found: &[BookMatches]) -> Vec<(i64, u32)> {
    found.iter().map(|b| (b.book_id, b.count)).collect()
}

fn find(fx: &Fixture, text: &str) -> Vec<(i64, u32)> {
    counts(&fx.library.search_inside(text, None, 10, 3).unwrap())
}

/// Paragraphs long enough to stay apart
fn long(sentences: &[&str]) -> String {
    let filler = "and so it went on. ".repeat(30);
    let paragraphs: Vec<String> = sentences.iter().map(|s| format!("{s} {filler}")).collect();
    paragraphs.join("\n")
}

#[test]
fn inside_all_books() {
    let fx = Fixture::new();
    let sea = fx.add("Sea - A.fb2", "1");
    let urdu = fx.add("اردو - B.fb2", "2");
    let bengali = fx.add("বই - C.fb2", "3");
    assert_eq!(fx.library.books_to_index().unwrap().len(), 3);
    assert_eq!(fx.library.books_not_indexed().unwrap(), 3);
    assert_eq!(find(&fx, "whale"), []);
    let text = [
        (
            sea,
            vec![
                section(
                    "Loomings",
                    &long(&["The white whale.", "A white sail, no whale."]),
                ),
                section("The Chase", &long(&["Whales! The WHITE WHALE again."])),
            ],
        ),
        (
            urdu,
            vec![section(
                "پہلا",
                "اُس نے كتاب پڑھی اور می\u{200C}خواہم کہا۔ white",
            )],
        ),
        (bengali, vec![section("", "আমি বাংলা বই পড়ি।")]),
    ];
    index(&fx, &text);
    assert_eq!(fx.library.books_to_index().unwrap(), []);
    assert_eq!(fx.library.books_not_indexed().unwrap(), 0);

    assert_eq!(find(&fx, "white"), [(sea, 3), (urdu, 1)]);
    assert_eq!(find(&fx, "\"white whale\""), [(sea, 2)]);
    assert_eq!(find(&fx, "white whale"), [(sea, 3)]);
    assert_eq!(find(&fx, "sail whale"), [(sea, 1)]);
    assert_eq!(find(&fx, "whal"), [(sea, 3)]);
    assert_eq!(find(&fx, "wh"), []);
    assert_eq!(find(&fx, "\"whal\""), []);
    assert_eq!(find(&fx, "کتاب میخواہم"), [(urdu, 1)]);
    assert_eq!(find(&fx, "বাংলা"), [(bengali, 1)]);
    // The vowel sign belongs to the word
    assert_eq!(find(&fx, "বাংল"), [(bengali, 1)]);
    assert_eq!(find(&fx, "\"বাংল\""), []);
    for odd in ["", "\"", "?!", "white )(", "NEAR(a b)", "a* OR -b", "col:x"] {
        fx.library.search_inside(odd, None, 10, 3).unwrap();
    }

    let found = fx
        .library
        .search_inside("white whale", Some(sea), 1, 2)
        .unwrap();
    assert_eq!(found[0].count, 3);
    assert_eq!(found[0].hits.len(), 2);
    let hit = &found[0].hits[0];
    assert_eq!(
        (hit.chapter.as_str(), hit.progress, hit.page),
        ("Loomings", Progress::NONE, None)
    );
    assert_eq!(
        (hit.before.as_str(), hit.matched.as_str()),
        ("The ", "white whale")
    );
    assert!(hit.after.starts_with(". and so") && hit.after.ends_with('…'));
    assert_eq!(
        counts(
            &fx.library
                .search_inside("white", Some(urdu), 10, 3)
                .unwrap()
        ),
        [(urdu, 1)]
    );
    assert_eq!(
        counts(&fx.library.search_inside("white", None, 1, 3).unwrap()),
        [(sea, 3)]
    );
    let found = fx.library.search_inside("کتاب", None, 10, 3).unwrap();
    assert_eq!(found[0].hits[0].matched, "كتاب");
}

#[test]
fn follows_the_files() {
    let fx = Fixture::new();
    let first = fx.add("One - A.fb2", "1");
    let second = fx.add("Two - B.fb2", "2");
    index(
        &fx,
        &[
            (first, vec![section("", "apples and pears")]),
            (second, vec![section("", "pears")]),
        ],
    );
    assert_eq!(find(&fx, "pears"), [(first, 1), (second, 1)]);

    // A format the reader prefers is what counts from then on
    let epub = fx.file("one.epub", "not really one");
    fx.library.add_format(first, epub).unwrap();
    let unindexed = fx.library.books_to_index().unwrap();
    assert_eq!((unindexed.len(), unindexed[0].format.as_str()), (1, "epub"));
    assert!(unindexed[0].path.is_file());
    assert_eq!(find(&fx, "pears"), [(second, 1)]);
    fx.library
        .index_text(&unindexed[0].sha256, vec![section("", "plums")])
        .unwrap();
    assert_eq!(find(&fx, "plums"), [(first, 1)]);
    // Again, which replaces what was there
    fx.library
        .index_text(&unindexed[0].sha256, vec![section("", "figs")])
        .unwrap();
    assert_eq!(
        (find(&fx, "plums"), find(&fx, "figs")),
        (vec![], vec![(first, 1)])
    );

    fx.library.delete(second).unwrap();
    assert_eq!(find(&fx, "pears"), []);
    assert_eq!(fx.library.books_to_index().unwrap(), []);
    let db = rusqlite::Connection::open(fx.path(".library/search.db")).unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM files", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 2);
}

#[test]
fn a_bad_index_is_thrown_away() {
    let fx = Fixture::new();
    let id = fx.add("One - A.fb2", "1");
    let folder = fx.library.folder();
    let path = fx.path(".library/search.db");
    let reopen = || kashkol_library::Library::open(folder.clone()).unwrap();
    let text = || vec![section("", "apples")];

    fs::write(
        &path,
        "this is no database, though it is long enough to look at",
    )
    .unwrap();
    let library = reopen();
    assert!(library
        .search_inside("apples", None, 10, 3)
        .unwrap()
        .is_empty());
    let jobs = library.books_to_index().unwrap();
    assert_eq!(jobs.len(), 1);
    library.index_text(&jobs[0].sha256, text()).unwrap();
    assert_eq!(
        counts(&library.search_inside("apples", None, 10, 3).unwrap()),
        [(id, 1)]
    );
    drop(library);

    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA user_version = 7").unwrap();
    drop(db);
    let library = reopen();
    // Reading leaves it alone
    assert!(library
        .search_inside("apples", None, 10, 3)
        .unwrap()
        .is_empty());
    assert_eq!(library.books_not_indexed().unwrap(), 1);
    let db = rusqlite::Connection::open(&path).unwrap();
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 7);
    drop(db);
    // Writing makes a new one
    library.index_text(&jobs[0].sha256, text()).unwrap();
    assert_eq!(library.books_not_indexed().unwrap(), 0);
}
