//! A replaced file: its statistics follow it.

use kashkol_stats::{Book, Statistics};

fn book(title: &str, md5: char, language: &str) -> Book {
    Book {
        title: title.into(),
        authors: Some("A. Writer".into()),
        md5: md5.to_string().repeat(32),
        language: Some(language.into()),
        ..Book::default()
    }
}

/// Reads pages 1 to `turns` of `book`, a minute each, from `now`.
fn read(statistics: &mut Statistics, book: &Book, pages: u32, turns: u32, mut now: i64) {
    let mut session = statistics.start(book.clone(), pages, now);
    for page in 1..=turns {
        let _ = session.turn(page, now);
        now += 60;
    }
    session.close(now);
    statistics.flush(&mut session, now).unwrap();
}

#[test]
fn the_entry_moves_or_merges_and_another_book_is_left() {
    let file = std::env::temp_dir().join(format!("kashkol-adopt-{}.sqlite3", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let mut statistics = Statistics::new(&file, Default::default());
    let old = book("Old title", 'a', "en");
    let new = book("New title", 'b', "en-GB");
    let before = vec![old.md5.clone()];

    read(&mut statistics, &old, 100, 3, 1_800_000_000);
    assert!(statistics.adopt(&before, &new, 130).unwrap());
    let books = statistics.books().unwrap();
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(
        (books[0].title.as_str(), books[0].seconds),
        ("New title", 180)
    );
    // Again, nothing is left to do.
    assert!(!statistics.adopt(&before, &new, 130).unwrap());

    // The old file again is the same entry.
    read(&mut statistics, &old, 100, 2, 1_800_001_000);
    assert_eq!(statistics.books().unwrap().len(), 1);

    // Both have an entry: one is left, with the time of both.
    let early = book("Early title", 'd', "en");
    read(&mut statistics, &early, 100, 0, 1_800_002_000);
    read(&mut statistics, &early, 100, 1, 1_800_002_100);
    assert_eq!(statistics.books().unwrap().len(), 2);
    let before = vec![early.md5.clone()];
    assert!(statistics.adopt(&before, &new, 130).unwrap());
    let books = statistics.books().unwrap();
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].seconds, 360);

    // Another language, or a book far longer, under the same name.
    for (other, pages) in [
        (book("Other", 'c', "ur"), 130),
        (book("Other", 'c', "en"), 600),
    ] {
        assert!(
            !statistics
                .adopt(std::slice::from_ref(&new.md5), &other, pages)
                .unwrap()
        );
    }
    assert_eq!(statistics.books().unwrap().len(), 1);
    std::fs::remove_file(&file).unwrap();
}
