//! Making and taking away highlights in a book's reading record, in
//! KOReader's sidecar format. Fields this app does not know stay as they are.

use std::path::Path;

use kashkol_engine::Selection;
use reading_data::{Annotation, AnnotationId, HighlightStyle, NewHighlight, ReadingRecord};

use crate::reader::drawn_highlights::DrawnHighlights;
use crate::reader::notes;

/// How a new highlight looks, and when it was made.
#[derive(Clone, Copy, Debug)]
pub struct Stamp<'a> {
    pub style: HighlightStyle,
    pub color: &'a str,
    /// Local time, as [`reading_data::format_datetime`] writes it
    pub now: &'a str,
}

/// Marks the selection. One already there is left as it is, with its note.
pub fn highlight(
    book: &mut ReadingRecord,
    selection: &Selection,
    chapter: Option<&str>,
    page: Option<u32>,
    stamp: Stamp,
) -> AnnotationId {
    let drawer = match stamp.style {
        HighlightStyle::Underline => "underscore",
        HighlightStyle::Lighten => "lighten",
        HighlightStyle::Strikeout => "strikeout",
        HighlightStyle::Invert => "invert",
    };
    let new = Annotation::highlight(&NewHighlight {
        start: &selection.start,
        end: &selection.end,
        text: &selection.text,
        chapter,
        page_number: page.map(|p| p + 1),
        drawer,
        color: stamp.color,
        datetime: stamp.now,
    });
    let id = new.id();
    if !book.annotations().iter().any(|a| a.id() == id) {
        book.put_annotation(new);
    }
    id
}

/// Whether the words are one word, whose meaning is shown at once.
pub(crate) fn one_word(text: &str) -> bool {
    !text.trim().contains(char::is_whitespace)
}

/// Marks the selection in the chapter of this title, which may be unknown, and
/// writes the record.
pub(crate) fn mark(
    record: &mut ReadingRecord,
    selection: &Selection,
    chapter: &str,
    page: Option<u32>,
    stamp: Stamp,
) -> AnnotationId {
    let chapter = Some(chapter).filter(|c| !c.is_empty());
    let id = highlight(record, selection, chapter, page, stamp);
    // A save that fails is tried again when the book closes.
    let _ = record.save();
    id
}

/// [`remove`] for a highlight known by its id among those drawn.
pub(crate) fn remove_drawn(
    data: Option<&Path>,
    record: &mut ReadingRecord,
    id: &AnnotationId,
    drawn: &DrawnHighlights,
) {
    let ends = drawn.list().iter().find(|m| m.id == *id);
    let ends = ends.map(|m| (m.start.as_str(), m.end.as_str()));
    remove(data, record, id, ends);
}

/// Takes a highlight away and writes the record; `ends` are where it starts
/// and ends, to take what was typed for its note with it.
pub(crate) fn remove(
    data: Option<&Path>,
    record: &mut ReadingRecord,
    id: &AnnotationId,
    ends: Option<(&str, &str)>,
) {
    if let Some((start, end)) = ends {
        notes::forget(data, record.path(), start, end);
    }
    record.remove_annotation(id);
    // A save that fails is tried again when the book closes.
    let _ = record.save();
}

#[cfg(test)]
mod tests {
    use reading_data::RecordFolders;

    use super::*;
    use crate::reader::notes::Draft;

    #[test]
    fn a_highlight_taken_away_leaves_no_record_and_no_draft() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("made-up.epub");
        std::fs::write(&path, "made up").expect("a book");
        let folders = RecordFolders::own(folder.path());
        let name = path.to_str().expect("a name");
        let mut record = folders.open(name).expect("its record");
        let stamp = Stamp {
            style: HighlightStyle::Underline,
            color: "gray",
            now: "2026-01-02 03:04:05",
        };
        let selection = Selection {
            start: "/body/p[1]".into(),
            end: "/body/p[2]".into(),
            text: "made up words".into(),
        };
        let id = highlight(&mut record, &selection, None, None, stamp);
        record.save().expect("saved");
        let data = Some(folder.path());
        let place = (record.path(), "/body/p[1]", "/body/p[2]");
        Draft::open(data, place, String::new()).0.keep("typed");

        remove(data, &mut record, &id, Some(("/body/p[1]", "/body/p[2]")));
        let place = (name, "/body/p[1]", "/body/p[2]");
        assert_eq!(Draft::open(data, place, String::new()).1, "");
        assert!(folders.open(name).expect("again").annotations().is_empty());
    }
}
