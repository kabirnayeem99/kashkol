//! Selections: the words held on a page, their text and the boxes around them.

use crate::engine::{self, c, entries, take, KkRect};
use crate::{Document, Result};

/// No more boxes of one selection are asked for
const MOST_BOXES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub start: String,
    pub end: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Document {
    pub fn page_text(&self, page: u32) -> Result<String> {
        // SAFETY: see set_style in relayout.rs
        self.at(page, |raw, _| {
            take(unsafe { engine::kk_page_text(raw) }).unwrap_or_default()
        })
    }

    pub fn select(
        &self,
        page: u32,
        from: (i32, i32),
        to: (i32, i32),
        whole_words: bool,
    ) -> Option<Selection> {
        // SAFETY: see set_style in relayout.rs
        let found = self
            .at(page, |raw, _| {
                take(unsafe {
                    engine::kk_select(raw, from.0, from.1, to.0, to.1, whole_words.into())
                })
            })
            .ok()??;
        let [start, end, text] = entries(&found).pop()?;
        (!text.trim().is_empty()).then(|| Selection {
            start: start.to_owned(),
            end: end.to_owned(),
            text: text.to_owned(),
        })
    }

    /// The word at a point of a page
    pub fn text_at(&self, page: u32, x: i32, y: i32) -> Option<Selection> {
        self.select(page, (x, y), (x, y), true)
    }

    pub fn text(&self, start: &str, end: &str) -> Option<String> {
        let (start, end) = (c(start), c(end));
        // SAFETY: see set_style in relayout.rs
        self.run(|raw, _| take(unsafe { engine::kk_text(raw, start.as_ptr(), end.as_ptr()) }))
            .ok()?
    }

    pub fn boxes(&self, page: u32, start: &str, end: &str) -> Vec<Rect> {
        let (start, end) = (c(start), c(end));
        let mut boxes = [KkRect::default(); MOST_BOXES];
        // SAFETY: see set_style in relayout.rs, and no more than boxes.len() are written
        let count = self.at(page, |raw, _| unsafe {
            engine::kk_boxes(
                raw,
                start.as_ptr(),
                end.as_ptr(),
                boxes.as_mut_ptr(),
                boxes.len() as i32,
            )
        });
        boxes
            .iter()
            .take(count.unwrap_or(0).max(0) as usize)
            .map(|b| Rect {
                x: b.left,
                y: b.top,
                width: b.right - b.left,
                height: b.bottom - b.top,
            })
            .collect()
    }
}
