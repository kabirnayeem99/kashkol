//! A book's page bookmarks, kept in Kashkol's own record of the book. A
//! bookmark is a place in the text, not a page number, so it holds when the
//! book is laid out again.

use std::time::UNIX_EPOCH;

use kashkol_engine::Document;
use reading_data::lua::Value;
use reading_data::{Annotation, AnnotationId};

/// How much of the page a bookmark keeps to be known by.
const WORDS: usize = 80;

pub(super) struct Bookmark {
    pub(super) id: AnnotationId,
    /// Where in the text, as an xpointer
    pub(super) place: String,
    pub(super) chapter: String,
    /// The first words of the page
    pub(super) words: String,
}

/// How the book's places are told: by the text, or by the page number.
#[derive(Clone, Copy)]
pub(super) enum PlaceFinder<'a> {
    Laid(&'a Document),
    /// The place of a fixed page is its number from 1, as KOReader keeps it.
    Fixed,
}

impl PlaceFinder<'_> {
    fn place(self, page: u32) -> Option<String> {
        match self {
            PlaceFinder::Laid(document) => document.place(page).ok().filter(|p| !p.is_empty()),
            PlaceFinder::Fixed => Some((page + 1).to_string()),
        }
    }

    pub(super) fn page_of(self, place: &str) -> Option<u32> {
        match self {
            PlaceFinder::Laid(document) => document.page_of_place(place),
            PlaceFinder::Fixed => place.parse::<u32>().ok()?.checked_sub(1),
        }
    }

    fn is_whole(self) -> bool {
        match self {
            PlaceFinder::Laid(document) => document.is_whole(),
            PlaceFinder::Fixed => true,
        }
    }
}

fn text(bookmark: &Annotation, name: &str) -> String {
    match bookmark.0.get(name) {
        Some(Value::Number(v)) => v.to_string(),
        Some(Value::String(v)) => String::from_utf8_lossy(v).into_owned(),
        _ => String::new(),
    }
}

/// The bookmarks, in the order of the book.
pub(super) fn all(record: &reading_data::ReadingRecord) -> Vec<Bookmark> {
    record
        .annotations()
        .iter()
        .filter(|a| !a.is_highlight())
        .filter_map(|a| {
            let place = text(a, "page");
            (!place.is_empty()).then(|| Bookmark {
                id: a.id(),
                place,
                chapter: text(a, "chapter"),
                words: text(a, "text"),
            })
        })
        .collect()
}

/// The number of the file of the book that a place is in.
fn section_of(place: &str) -> Option<&str> {
    place.split_once("DocFragment[")?.1.split(']').next()
}

fn on_page(
    record: &reading_data::ReadingRecord,
    finder: PlaceFinder<'_>,
    page: u32,
) -> Vec<AnnotationId> {
    let at = (!finder.is_whole()).then(|| finder.place(page)).flatten();
    let here = at.as_deref().and_then(section_of);
    all(record)
        .into_iter()
        .filter(|m| finder.page_of(&m.place) == Some(page))
        // With one chapter laid out, places in earlier ones fall on its first
        // page too.
        .filter(|m| here.is_none_or(|n| section_of(&m.place) == Some(n)))
        .map(|m| m.id)
        .collect()
}

pub(super) fn is_bookmarked(
    record: &reading_data::ReadingRecord,
    finder: PlaceFinder<'_>,
    page: u32,
) -> bool {
    !on_page(record, finder, page).is_empty()
}

/// The first whole words of a page.
fn start_of(finder: PlaceFinder<'_>, page: u32) -> String {
    let PlaceFinder::Laid(document) = finder else {
        return String::new();
    };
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
    record: &mut reading_data::ReadingRecord,
    finder: PlaceFinder<'_>,
    page: u32,
    chapter: &str,
    utc_offset_minutes: i32,
) {
    let there = on_page(record, finder, page);
    if there.is_empty() {
        let Some(place) = finder.place(page) else {
            return;
        };
        let unix = UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64);
        let now = reading_data::format_datetime(unix, utc_offset_minutes);
        // A page number of a part of the book would be taken for the book's.
        let number = finder.is_whole().then_some(page + 1);
        let mut bookmark = Annotation::bookmark(&place, &start_of(finder, page), number, &now);
        if matches!(finder, PlaceFinder::Fixed) {
            bookmark.0.set("page", Some(f64::from(page + 1).into()));
        }
        if !chapter.is_empty() {
            bookmark.0.set("chapter", Some(chapter.into()));
        }
        record.put_annotation(bookmark);
    }
    for id in there {
        record.remove_annotation(&id);
    }
    // A save that fails is tried again when the book closes.
    let _ = record.save();
}
