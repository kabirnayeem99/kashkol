//! A book's page bookmarks, kept in Kashkol's own record of the book. A
//! bookmark is a place in the text, not a page number, so it holds when the
//! book is laid out again.

use std::time::UNIX_EPOCH;

use kashkol_engine::Document;
use reading_data::lua::Value;
use reading_data::{Annotation, AnnotationId};

/// How much of the page a bookmark keeps to be known by.
const WORDS: usize = 80;

pub(super) struct Mark {
    pub(super) id: AnnotationId,
    /// Where in the text, as an xpointer
    pub(super) place: String,
    pub(super) chapter: String,
    /// The first words of the page
    pub(super) words: String,
}

fn text(mark: &Annotation, name: &str) -> String {
    match mark.0.get(name) {
        Some(Value::String(v)) => String::from_utf8_lossy(v).into_owned(),
        _ => String::new(),
    }
}

/// The bookmarks, in the order of the book.
pub(super) fn all(record: &reading_data::Book) -> Vec<Mark> {
    record
        .annotations()
        .iter()
        .filter(|a| !a.is_highlight())
        .filter_map(|a| {
            let place = text(a, "page");
            (!place.is_empty()).then(|| Mark {
                id: a.id(),
                place,
                chapter: text(a, "chapter"),
                words: text(a, "text"),
            })
        })
        .collect()
}

/// The number of the file of the book that a place is in.
fn chapter_of(place: &str) -> Option<&str> {
    place.split_once("DocFragment[")?.1.split(']').next()
}

fn on_page(record: &reading_data::Book, document: &Document, page: u32) -> Vec<AnnotationId> {
    let at = (!document.is_whole())
        .then(|| document.place(page).ok())
        .flatten();
    let here = at.as_deref().and_then(chapter_of);
    all(record)
        .into_iter()
        .filter(|m| document.page_of_place(&m.place) == Some(page))
        // With one chapter laid out, places in earlier ones fall on its first
        // page too.
        .filter(|m| here.is_none_or(|n| chapter_of(&m.place) == Some(n)))
        .map(|m| m.id)
        .collect()
}

pub(super) fn is_marked(record: &reading_data::Book, document: &Document, page: u32) -> bool {
    !on_page(record, document, page).is_empty()
}

/// The first whole words of a page.
fn start_of(document: &Document, page: u32) -> String {
    let text = document.page_text(page).unwrap_or_default();
    let mut start = String::new();
    for word in text.split_whitespace() {
        if start.chars().count() + word.chars().count() >= WORDS {
            start.push('…');
            break;
        }
        if !start.is_empty() {
            start.push(' ');
        }
        start.push_str(word);
    }
    start
}

/// Marks the page, or takes its bookmarks away, and writes the record.
pub(super) fn toggle(
    record: &mut reading_data::Book,
    document: &Document,
    page: u32,
    chapter: &str,
    utc_offset_minutes: i32,
) {
    let there = on_page(record, document, page);
    if there.is_empty() {
        let Ok(place) = document.place(page) else {
            return;
        };
        if place.is_empty() {
            return;
        }
        let unix = UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64);
        let now = reading_data::format_datetime(unix, utc_offset_minutes);
        // A page number of a part of the book would be taken for the book's.
        let number = document.is_whole().then_some(page + 1);
        let mut mark = Annotation::bookmark(&place, &start_of(document, page), number, &now);
        if !chapter.is_empty() {
            mark.0.set("chapter", Some(chapter.into()));
        }
        record.put_annotation(mark);
    }
    for id in there {
        record.remove_annotation(&id);
    }
    // A save that fails is tried again when the book closes.
    let _ = record.save();
}
