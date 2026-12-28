//! Licence: AGPL-3.0-only.
//!
//! Turns the raw tags of books into a short list of categories for filtering.
//! Books are never changed.
//!
//! ```
//! let mut shelf = kashkol_categories::Categories::default();
//! for book in 1..=3 {
//!     shelf.set_book(book, "Fiction / Thrillers\nGeneral".as_bytes());
//! }
//! assert_eq!(shelf.categories()[0].name, "Thriller");
//! ```

mod table;
mod tag;
mod text;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use tag::Meaning;

/// A category is shown from this many books on
pub const MIN_BOOKS: usize = 3;
const MAX_OVERRIDE_CHARS: usize = 60;

pub type BookId = u64;

/// What the user wants one raw tag to be
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Override {
    /// Put the books in the category of this name
    Category(String),
    Hidden,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    pub name: String,
    /// In rising order
    pub books: Vec<BookId>,
}

#[derive(Debug, Default)]
struct Group {
    /// How many books write it which way; the most usual is shown
    spellings: BTreeMap<String, u32>,
    books: BTreeSet<BookId>,
}

impl Group {
    fn name(&self) -> &str {
        self.spellings
            .iter()
            // The first of the most used, in the order of the names
            .min_by_key(|(name, count)| (std::cmp::Reverse(**count), name.as_str()))
            .map_or("", |(name, _)| name)
    }
}

/// The categories of a set of books, updated book by book
#[derive(Debug, Default)]
pub struct Categories {
    overrides: BTreeMap<String, Override>,
    groups: BTreeMap<String, Group>,
    /// For each book, its groups and how it wrote them
    books: BTreeMap<BookId, Vec<(String, String)>>,
}

impl Categories {
    /// `overrides` maps raw tags, however they are spelled. To change them,
    /// make a new one and add the books again.
    pub fn new(overrides: impl IntoIterator<Item = (String, Override)>) -> Self {
        Self {
            overrides: overrides
                .into_iter()
                .map(|(tag, to)| (tag::tag_key(&tag), to))
                .collect(),
            ..Self::default()
        }
    }

    /// Adds a book, or replaces its tags. Bytes that are not UTF-8 spoil only
    /// the tag they are in.
    pub fn set_book(&mut self, id: BookId, raw_tags: &[u8]) {
        self.remove_book(id);
        let text: Cow<str> = String::from_utf8_lossy(raw_tags);
        let text = text.replace("&amp;", "&");
        let mut found: BTreeMap<String, String> = BTreeMap::new();
        for tag in tag::split(&text) {
            for (key, name) in self.resolve(&tag) {
                found.entry(key).or_insert(name);
            }
        }
        for (key, name) in &found {
            let group = self.groups.entry(key.clone()).or_default();
            *group.spellings.entry(name.clone()).or_default() += 1;
            group.books.insert(id);
        }
        self.books.insert(id, found.into_iter().collect());
    }

    pub fn remove_book(&mut self, id: BookId) {
        for (key, name) in self.books.remove(&id).unwrap_or_default() {
            let Some(group) = self.groups.get_mut(&key) else {
                continue;
            };
            group.books.remove(&id);
            if let Some(count) = group.spellings.get_mut(&name) {
                *count -= 1;
                if *count == 0 {
                    group.spellings.remove(&name);
                }
            }
            if group.books.is_empty() {
                self.groups.remove(&key);
            }
        }
    }

    /// The group keys and names of one cleaned tag
    fn resolve(&self, tag: &str) -> Vec<(String, String)> {
        let chosen = (!self.overrides.is_empty())
            .then(|| self.overrides.get(&tag::tag_key(tag)))
            .flatten();
        let meanings = match chosen {
            Some(Override::Hidden) => Vec::new(),
            Some(Override::Category(name)) => {
                let name: String = name.chars().take(MAX_OVERRIDE_CHARS).collect();
                // "thrillers" chosen by the user still joins "Thriller"
                match tag::meanings(&name).first() {
                    Some(known @ Meaning::Known(_)) => vec![known.clone()],
                    _ => vec![Meaning::Other {
                        key: tag::tag_key(&name),
                        name: text::clean(&name),
                    }],
                }
            }
            None => tag::meanings(tag),
        };
        meanings
            .into_iter()
            .map(|meaning| match meaning {
                Meaning::Known(name) => (text::key(name), name.to_owned()),
                Meaning::Other { key, name } => (key, name),
            })
            .filter(|(key, _)| !key.is_empty())
            .collect()
    }

    /// Those with at least [`MIN_BOOKS`] books, the largest first, then by name
    pub fn categories(&self) -> Vec<Category> {
        let mut shown: Vec<Category> = self
            .groups
            .values()
            .filter(|g| g.books.len() >= MIN_BOOKS)
            .map(|g| Category {
                name: g.name().to_owned(),
                books: g.books.iter().copied().collect(),
            })
            .collect();
        shown.sort_by(|a, b| {
            b.books
                .len()
                .cmp(&a.books.len())
                .then_with(|| a.name.cmp(&b.name))
        });
        shown
    }

    /// The books that are in none of [`Categories::categories`]
    pub fn without_category(&self) -> Vec<BookId> {
        let shown = |key: &String| {
            self.groups
                .get(key)
                .is_some_and(|g| g.books.len() >= MIN_BOOKS)
        };
        self.books
            .iter()
            .filter(|(_, groups)| !groups.iter().any(|(key, _)| shown(key)))
            .map(|(id, _)| *id)
            .collect()
    }
}

#[cfg(test)]
mod tests;
