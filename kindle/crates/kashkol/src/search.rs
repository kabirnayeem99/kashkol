//! Finding books by title, author or series, in Latin, Bangla and Urdu
//! letters. Both sides are folded, so that spellings that look alike match.

use std::path::PathBuf;

use languages::search::fold;
use ui::data::{Data, Key, Value};

use crate::catalogue::{Book, authors_line};
use crate::library::Library;
use crate::screens::settings_data::KeyboardLanguages;

/// The folded text of every book, made when the search opens and dropped with
/// it.
#[derive(Default)]
pub struct Index {
    texts: Vec<Box<str>>,
}

impl Index {
    pub fn new(books: &[Book]) -> Index {
        Index {
            texts: books
                .iter()
                .map(|b| fold(&format!("{}\n{}\n{}", b.title, b.authors, b.series)).into())
                .collect(),
        }
    }

    /// The books that have every word of `query`; those whose title begins with
    /// it first, otherwise in the books' order. Nothing for an empty query.
    pub fn find(&self, query: &str) -> Vec<u32> {
        let query = fold(query.trim());
        let words: Vec<&str> = query.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for (i, text) in self.texts.iter().enumerate() {
            if words.iter().all(|w| text.contains(w)) {
                if text.starts_with(&query) {
                    first.push(i as u32);
                } else {
                    rest.push(i as u32);
                }
            }
        }
        first.append(&mut rest);
        first
    }
}

/// A book as a row shows it.
pub(crate) struct SearchRow {
    title: Box<str>,
    /// The author and the series.
    note: Box<str>,
    pub(crate) path: PathBuf,
}

/// The books of the library as the search shows them, and those that match
/// what is typed.
#[derive(Default)]
pub(crate) struct Found {
    pub(crate) typed: String,
    /// The keyboard's language, as [`Key::KeyboardLanguage`] numbers it.
    pub(crate) language: i64,
    /// Those the language key goes through.
    pub(crate) languages: KeyboardLanguages,
    pub(crate) books: Vec<SearchRow>,
    pub(crate) index: Index,
    pub(crate) results: Vec<u32>,
    /// More has been typed than the results are for.
    pub(crate) stale: bool,
    /// The library's list these were taken from.
    pub(crate) version: u64,
    pub(crate) clock: String,
    pub(crate) battery: Option<(u32, bool)>,
    pub(crate) past: Vec<String>,
}

impl Found {
    /// Takes the books anew if the library's list has changed.
    pub(crate) fn load(&mut self, library: &Library, paths: &[PathBuf]) {
        if self.version == library.version {
            return;
        }
        self.version = library.version;
        self.index = Index::new(&library.catalogue.books);
        self.books = library
            .catalogue
            .books
            .iter()
            .zip(paths)
            .map(|(book, path)| {
                let authors = authors_line(&book.authors);
                let note = [&*authors, &*book.series]
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                SearchRow {
                    title: book.title.clone(),
                    note: note.into(),
                    path: path.clone(),
                }
            })
            .collect();
        self.find();
    }

    /// Makes the results those of what is typed. True if they are others.
    pub(crate) fn find(&mut self) -> bool {
        self.stale = false;
        let results = self.index.find(&self.typed);
        let others = results != self.results;
        self.results = results;
        others
    }

    /// Whether something is typed and no book matches it.
    pub(crate) fn none(&self) -> bool {
        !self.typed.trim().is_empty() && self.results.is_empty()
    }

    pub(crate) fn found(&self, row: usize) -> Option<&SearchRow> {
        self.books.get(*self.results.get(row)? as usize)
    }
}

impl Data for Found {
    fn get(&self, key: Key) -> Value<'_> {
        match key {
            Key::Entry => Value::Text(&self.typed),
            Key::PastSearch(i) => self.past.get(i).map_or(Value::None, |s| Value::Text(s)),
            Key::KeyboardLanguage => Value::Int(self.language),
            Key::KeyboardLanguageOn(i) => self.languages.on(i),
            Key::Clock => Value::Text(&self.clock),
            Key::Battery => self.battery.map_or(Value::None, |b| Value::Int(b.0.into())),
            Key::Charging => Value::Bool(self.battery.is_some_and(|b| b.1)),
            Key::FoundCount => Value::Int(self.results.len() as i64),
            Key::FoundTitle(i) => self.found(i).map_or(Value::None, |b| Value::Text(&b.title)),
            Key::FoundNote(i) => self.found(i).map_or(Value::None, |b| Value::Text(&b.note)),
            _ => Value::None,
        }
    }

    fn set(&mut self, key: Key, value: Value<'_>) {
        match key {
            Key::Entry => {
                value.text().clone_into(&mut self.typed);
                // An emptied field takes its results with it at once.
                self.stale = !self.typed.is_empty();
                if !self.stale {
                    self.results.clear();
                }
            }
            Key::KeyboardLanguage => self.language = value.int(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn spellings_that_look_alike_are_found() {
        let book = |title: &str, authors: &str, series: &str| Book {
            title: title.into(),
            authors: authors.into(),
            series: series.into(),
            ..Book::default()
        };
        let index = Index::new(&[
            book("Émile and the Lamp", "A. Writer", "Night Lamps"),
            book("নদীর গল্প", "লেখক এক", ""),
            book("دریا کی کہانی", "مصنف", ""),
            book("The River", "Emile Other", ""),
        ]);
        assert_eq!(index.find("emile"), [0, 3]);
        assert_eq!(index.find("LAMPS writer"), [0]);
        assert_eq!(index.find("নদীর"), [1]);
        assert_eq!(index.find("গল্প লেখক"), [1]);
        // Arabic letters for Urdu ones, and vowel marks.
        assert_eq!(index.find("درِيا كی"), [2]);
        assert_eq!(index.find("river"), [3]);
        assert!(index.find("  ").is_empty());
        assert!(index.find("absent").is_empty());
    }

    /// Results follow each key, so a key has to stay quick in a large library.
    #[test]
    fn typing_stays_quick_with_5000_books() {
        let books: Vec<Book> = (0..5000)
            .map(|i| Book {
                title: format!("The {i} lanterns of the নদীর শহر").into(),
                authors: format!("Writer {}", i % 300).into(),
                ..Book::default()
            })
            .collect();
        let mut found = Found {
            index: Index::new(&books),
            ..Found::default()
        };
        let mut slowest = 0;
        for typed in ["l", "la", "lan", "lantern writer 7", "নদী", "absent"] {
            let start = Instant::now();
            found.set(Key::Entry, Value::Text(typed));
            slowest = slowest.max(start.elapsed().as_micros());
        }
        println!("slowest key: {slowest} us");
        assert!(slowest < 100_000);
        assert_eq!(found.get(Key::FoundCount), Value::Int(0));
    }
}
