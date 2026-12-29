//! The contents of a book, as its chapters.

use crate::engine::{self, entries, take};
use crate::{Document, Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    pub depth: u32,
    pub page: u32,
    pub title: String,
    pub place: String,
}

impl Document {
    pub fn contents(&self) -> Result<Vec<Chapter>> {
        if !self.is_whole() {
            return Err(Error::NotWhole);
        }
        // SAFETY: see set_style in relayout.rs
        let list = self.run(|raw, _| take(unsafe { engine::kk_contents(raw) }))?;
        Ok(entries(&list.unwrap_or_default())
            .into_iter()
            .map(|[depth, page, title, place]| Chapter {
                depth: depth.parse().unwrap_or(1),
                page: page.parse().unwrap_or(0),
                title: title.trim().to_owned(),
                place: place.to_owned(),
            })
            .collect())
    }
}
