//! The links on a page and what they lead to, footnotes among them.

use crate::engine::{self, c, entries, take};
use crate::{Document, Rect};

/// A link is its target, its own place and its boxes
const LINK_FIELDS: usize = 3;

/// A link on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Starts with `#` for a place in the book
    pub href: String,
    /// The place of the link itself
    pub place: String,
    /// One box a line
    pub boxes: Vec<Rect>,
}

/// What a link in the book leads to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Found {
        page: u32,
        place: String,
        /// The text, if it is a note
        note: Option<String>,
    },
    /// Nothing by that name is here; the mark may look like a note's
    Missing { likely_note: bool },
}

fn rect(text: &str) -> Option<Rect> {
    let mut n = text.split(',').map(|n| n.parse::<i32>().ok());
    let (left, top) = (n.next()??, n.next()??);
    let (right, bottom) = (n.next()??, n.next()??);
    Some(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

impl Document {
    /// The links on a page, in reading order
    pub fn links(&self, page: u32) -> Vec<Link> {
        // SAFETY: see set_style in relayout.rs
        let found = self.at(page, |raw, _| take(unsafe { engine::kk_links(raw) }));
        let Ok(Some(found)) = found else {
            return Vec::new();
        };
        entries::<LINK_FIELDS>(&found)
            .into_iter()
            .map(|[href, place, boxes]| Link {
                href: href.to_owned(),
                place: place.to_owned(),
                boxes: boxes.split(';').filter_map(rect).collect(),
            })
            .collect()
    }

    /// Where a link of `links` leads. None for one that leaves the book. A
    /// note is one by the rules KOReader goes by.
    pub fn follow(&self, link: &Link) -> Option<Target> {
        if !link.href.starts_with('#') {
            return None;
        }
        let (source, href) = (c(&link.place), c(&link.href));
        // SAFETY: see set_style in relayout.rs
        let found = self
            .run(|raw, _| take(unsafe { engine::kk_follow(raw, source.as_ptr(), href.as_ptr()) }))
            .ok()??;
        let [kind, page, place, text] = entries(&found).pop()?;
        Some(match kind {
            "note" | "jump" => Target::Found {
                page: page.parse().ok()?,
                place: place.to_owned(),
                note: (kind == "note").then(|| text.trim().to_owned()),
            },
            _ => Target::Missing {
                likely_note: kind == "missing-note",
            },
        })
    }
}
