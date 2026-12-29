use crate::{LibraryCore, Result};
use kashkol_core::library as lib;
use std::path::Path;

#[derive(uniffi::Record)]
pub struct BookToIndex {
    pub book_id: i64,
    pub sha256: String,
    pub format: String,
    pub path: String,
}

#[derive(uniffi::Record)]
pub struct TextSection {
    pub chapter: String,
    pub page: Option<u32>,
    pub text: String,
}

#[derive(uniffi::Record)]
pub struct InsideMatch {
    pub chapter: String,
    pub page: Option<u32>,
    pub progress: f64,
    pub before: String,
    pub matched: String,
    pub after: String,
}

#[derive(uniffi::Record)]
pub struct BookMatches {
    pub book_id: i64,
    pub count: u32,
    pub hits: Vec<InsideMatch>,
}

#[uniffi::export]
impl LibraryCore {
    pub fn books_to_index(&self) -> Result<Vec<BookToIndex>> {
        let unindexed = self.library.books_to_index()?.into_iter();
        Ok(unindexed
            .map(|j| BookToIndex {
                book_id: j.book_id,
                sha256: j.sha256,
                format: j.format,
                path: crate::types::path_string(&j.path),
            })
            .collect())
    }

    pub fn index_epub(&self, sha256: String, path: String) -> Result<()> {
        Ok(kashkol_core::index_epub(
            &self.library,
            &sha256,
            Path::new(&path),
        )?)
    }

    /// For the formats the app reads itself. No sections: a book without text.
    pub fn index_text(&self, sha256: String, sections: Vec<TextSection>) -> Result<()> {
        let sections = sections
            .into_iter()
            .map(|s| lib::TextSection {
                chapter: s.chapter,
                page: s.page,
                text: s.text,
            })
            .collect();
        Ok(self.library.index_text(&sha256, sections)?)
    }

    pub fn search_inside(
        &self,
        text: String,
        book_id: Option<i64>,
        max_books: u32,
        per_book: u32,
    ) -> Result<Vec<BookMatches>> {
        let books = self
            .library
            .search_inside(&text, book_id, max_books, per_book)?;
        Ok(books
            .into_iter()
            .map(|b| BookMatches {
                book_id: b.book_id,
                count: b.count,
                hits: b
                    .hits
                    .into_iter()
                    .map(|h| InsideMatch {
                        chapter: h.chapter,
                        page: h.page,
                        progress: h.progress.0,
                        before: h.before,
                        matched: h.matched,
                        after: h.after,
                    })
                    .collect(),
            })
            .collect())
    }
}
