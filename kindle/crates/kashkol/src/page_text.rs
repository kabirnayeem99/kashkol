//! The words of a laid-out page: what is selected and where it lies.

use kashkol_engine::{Document, Selection};

use crate::canvas::Rect;

/// What selecting and marking need of an open book.
pub trait PageText {
    /// The whole words from the one at `from` to the one at `to`.
    fn select(&self, page: u32, from: (i32, i32), to: (i32, i32)) -> Option<Selection>;
    /// One box for each line of the range that is on `page`.
    fn boxes(&self, page: u32, start: &str, end: &str) -> Vec<Rect>;
    fn page_of_place(&self, place: &str) -> Option<u32>;
}

impl PageText for Document {
    fn select(&self, page: u32, from: (i32, i32), to: (i32, i32)) -> Option<Selection> {
        Document::select(self, page, from, to, true)
    }

    fn boxes(&self, page: u32, start: &str, end: &str) -> Vec<Rect> {
        Document::boxes(self, page, start, end)
            .into_iter()
            .map(|b| Rect::new(b.x, b.y, b.width, b.height))
            .collect()
    }

    fn page_of_place(&self, place: &str) -> Option<u32> {
        Document::page_of_place(self, place)
    }
}
