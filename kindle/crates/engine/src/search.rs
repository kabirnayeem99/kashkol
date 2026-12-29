//! Book search.

use crate::engine::{self, c, entries, take};
use crate::{Document, Error, Result};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub page: u32,
    pub start: String,
    pub end: String,
    pub before: String,
    pub text: String,
    pub after: String,
}

impl Document {
    pub fn search(&self, text: &str, max: u32) -> Result<Vec<Match>> {
        self.search_pages(text, max, 0..u32::MAX)
    }

    /// The same on some pages only, for a book too long to search in one go.
    /// A match is given by the part it starts in, also when it runs on past it.
    pub fn search_pages(&self, text: &str, max: u32, pages: Range<u32>) -> Result<Vec<Match>> {
        if !self.is_whole() {
            return Err(Error::NotWhole);
        }
        let text = c(text);
        let page = |n: u32| n.min(i32::MAX as u32) as i32;
        let (max, from, to) = (page(max), page(pages.start), page(pages.end));
        // SAFETY: see set_style in relayout.rs
        let list = self
            .run(|raw, _| take(unsafe { engine::kk_search(raw, text.as_ptr(), max, from, to) }))?
            .unwrap_or_default();
        Ok(entries(&list)
            .into_iter()
            .map(|[page, start, end, before, text, after]| Match {
                page: page.parse().unwrap_or(0),
                start: start.to_owned(),
                end: end.to_owned(),
                before: before.to_owned(),
                text: text.to_owned(),
                after: after.to_owned(),
            })
            .collect())
    }
}
