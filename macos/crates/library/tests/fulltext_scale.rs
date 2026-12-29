//! How large the index gets and how long it takes, with 500 books of 100,000
//! words: cargo test --release -p kashkol-library --test fulltext_scale -- --ignored --nocapture

mod common;

use common::Fixture;
use kashkol_library::TextSection;
use std::time::Instant;

/// Words as they are met in books: the second about half as often as the first
struct Words {
    state: u64,
    all: Vec<String>,
}

impl Words {
    fn next(&mut self) -> usize {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        let uniform = (self.state >> 11) as f64 / (1_u64 << 53) as f64;
        (self.all.len() as f64).powf(uniform) as usize - 1
    }

    fn chapter(&mut self, words: usize) -> String {
        let mut text = String::new();
        for i in 0..words {
            let word = self.next();
            text.push_str(&self.all[word]);
            text.push_str(match i % 97 {
                96 => ".\n",
                i if i % 13 == 12 => ". ",
                _ => " ",
            });
        }
        text
    }
}

#[test]
#[ignore = "takes minutes and half a gigabyte of disk"]
fn five_hundred_books() {
    let books: usize = std::env::var("BOOKS").map_or(500, |n| n.parse().unwrap());
    let fx = Fixture::new();
    for i in 0..books {
        fx.add(&format!("Book {i} - Someone.fb2"), &i.to_string());
    }
    let unindexed = fx.library.books_to_index().unwrap();
    assert_eq!(unindexed.len(), books);
    let syllables = [
        "ka", "lo", "mi", "ren", "su", "ta", "vel", "nor", "pi", "da",
    ];
    let mut words = Words {
        state: 0x2545_f491_4f6c_dd1d,
        all: (0..60_000)
            .map(|n: usize| {
                let digits = n.to_string();
                digits
                    .bytes()
                    .map(|d| syllables[usize::from(d - b'0')])
                    .collect()
            })
            .collect(),
    };
    let mut indexing = 0.0;
    for (i, book) in unindexed.iter().enumerate() {
        let sections = (0..20)
            .map(|chapter| {
                let mut text = words.chapter(5000);
                if i % 100 == 7 && chapter == 11 {
                    text.push_str("the nightingale sings");
                }
                TextSection {
                    chapter: format!("Chapter {chapter}"),
                    page: None,
                    text,
                }
            })
            .collect();
        let start = Instant::now();
        fx.library.index_text(&book.sha256, sections).unwrap();
        indexing += start.elapsed().as_secs_f64();
    }
    let data = fx.path(".library");
    let size: u64 = ["search.db", "search.db-wal"]
        .iter()
        .filter_map(|name| data.join(name).metadata().ok())
        .map(|m| m.len())
        .sum();
    println!(
        "{books} books: index {} MB, {indexing:.0} s to index, {:.2} s a book",
        size / 1_000_000,
        indexing / books as f64
    );
    let (common, second) = (words.all[0].clone(), words.all[1].clone());
    for (what, query) in [
        ("rare word", "nightingale".to_owned()),
        ("very common word", common.clone()),
        ("two common words", format!("{common} {second}")),
        ("phrase of common words", format!("\"{common} {second}\"")),
        (
            "phrase with a rare word",
            "\"nightingale sings\"".to_owned(),
        ),
        ("prefix", "nightin".to_owned()),
        ("prefix of many words", words.all[55_000][..6].to_owned()),
    ] {
        let start = Instant::now();
        let found = fx.library.search_inside(&query, None, 50, 3).unwrap();
        let passages: u32 = found.iter().map(|b| b.count).sum();
        println!(
            "{what} ({query}): {:.3} s, {} books, {passages} passages in those",
            start.elapsed().as_secs_f64(),
            found.len()
        );
    }
    let start = Instant::now();
    assert_eq!(fx.library.books_to_index().unwrap(), []);
    println!(
        "asking what is left: {:.3} s",
        start.elapsed().as_secs_f64()
    );
    let start = Instant::now();
    let one = fx
        .library
        .search_inside(&common, Some(unindexed[books / 2].book_id), 1, 500)
        .unwrap();
    println!(
        "all of one book: {:.3} s, {} hits",
        start.elapsed().as_secs_f64(),
        one[0].hits.len()
    );
}
