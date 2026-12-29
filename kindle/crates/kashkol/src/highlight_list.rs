//! The highlights as they are listed: of the open book, of one that is not
//! open, or of all books.

use std::path::{Path, PathBuf};

use reading_data::{AnnotationId, ReadingRecord, RecordFolders};

use crate::catalogue::Book;
use crate::reader::drawn_highlights::{DrawnHighlight, DrawnHighlights};
use crate::reader::highlighting;
use crate::reader::notes;

pub(crate) struct Shown {
    /// The book, if it is not the open one.
    pub(crate) book: Option<PathBuf>,
    pub(crate) id: AnnotationId,
    pub(crate) words: String,
    pub(crate) note: Option<String>,
    pub(crate) chapter: Option<String>,
    pub(crate) title: Option<String>,
    pub(crate) start: String,
    pub(crate) end: String,
    pub(crate) text: String,
}

fn shown(highlight: &DrawnHighlight, book: Option<PathBuf>, title: Option<String>) -> Shown {
    Shown {
        book,
        id: highlight.id.clone(),
        words: notes::quoted(&highlight.text),
        note: highlight.note.clone(),
        chapter: highlight.chapter.clone(),
        title,
        start: highlight.start.clone(),
        end: highlight.end.clone(),
        text: highlight.text.clone(),
    }
}

/// The highlights of the open book, from its record.
pub(crate) fn of_record(record: &ReadingRecord) -> Vec<Shown> {
    let highlights = DrawnHighlights::read(record);
    let each = |m| shown(m, None, None);
    highlights.list().iter().map(each).collect()
}

/// The line under the words of a row: what is known of the highlight.
pub(crate) fn detail(highlight: &Shown, page: Option<u32>) -> String {
    let parts: Vec<String> = [
        highlight.title.clone(),
        highlight.chapter.clone(),
        page.map(|p| format!("page {}", p + 1)),
        highlight.note.as_ref().map(|n| format!("Note: {n}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    parts.join(" · ")
}

/// The first row of the screenful after or before the one that starts at `top`.
pub(crate) fn turned(top: usize, len: usize, per: usize, on: bool) -> Option<usize> {
    if on {
        Some(top + per).filter(|&t| t < len)
    } else {
        (top > 0).then(|| top.saturating_sub(per))
    }
}

/// The start of the screenful that holds `top`, of a list of `len` rows.
pub(crate) fn screenful_start(top: usize, len: usize, per: usize) -> usize {
    let top = top.min(len.saturating_sub(1));
    top - top % per
}

/// What a book's kept data has, for one that is not open.
pub(crate) fn kept_of(data: Option<&Path>, path: &Path, title: Option<String>) -> Vec<Shown> {
    data.zip(path.to_str())
        .and_then(|(data, path)| RecordFolders::own(data).open(path).ok())
        .map_or_else(Vec::new, |kept| {
            let highlights = DrawnHighlights::read(&kept);
            let each = |m| shown(m, Some(path.to_path_buf()), title.clone());
            highlights.list().iter().map(each).collect()
        })
}

/// The books with something kept of them, the latest read first.
fn latest_first(books: &[Book]) -> Vec<usize> {
    let mut kept: Vec<usize> = (0..books.len()).filter(|&i| books[i].record != 0).collect();
    kept.sort_by_key(|&i| std::cmp::Reverse(books[i].read));
    kept
}

/// The highlights of all books; `paths` are the books' files, in their order.
pub(crate) fn of_all(data: Option<&Path>, books: &[Book], paths: &[PathBuf]) -> Vec<Shown> {
    let mut all = Vec::new();
    for index in latest_first(books) {
        if let Some(path) = paths.get(index) {
            let title = books[index].title.to_string();
            all.extend(kept_of(data, path, Some(title)));
        }
    }
    all
}

/// Takes a highlight of the open book away, with what was typed for its note.
pub(crate) fn delete(data: Option<&Path>, record: &mut ReadingRecord, highlight: &Shown) {
    let ends = Some((highlight.start.as_str(), highlight.end.as_str()));
    highlighting::remove(data, record, &highlight.id, ends);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(read: i64, record: i64) -> Book {
        Book {
            read,
            record,
            ..Book::default()
        }
    }

    #[test]
    fn only_books_with_something_kept_the_latest_read_first() {
        let books = [book(1, 1), book(9, 0), book(3, 1), book(2, 1)];
        assert_eq!(latest_first(&books), [2, 3, 0]);
    }

    #[test]
    fn a_list_turns_by_screenfuls() {
        assert_eq!(turned(0, 9, 4, true), Some(4));
        assert_eq!(turned(8, 9, 4, true), None);
        assert_eq!(turned(4, 9, 4, false), Some(0));
        assert_eq!(turned(0, 9, 4, false), None);
        assert_eq!(screenful_start(9, 9, 4), 8);
        assert_eq!(screenful_start(5, 0, 4), 0);
    }

    #[test]
    fn a_deleted_highlight_is_gone_from_the_record() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("made-up.epub");
        std::fs::write(&path, "made up").expect("a book");
        let folders = RecordFolders::own(folder.path());
        let mut record = folders.open(path.to_str().expect("a name")).expect("open");
        let stamp = highlighting::Stamp {
            style: reading_data::HighlightStyle::Underline,
            color: "gray",
            now: "2026-01-02 03:04:05",
        };
        let selection = kashkol_engine::Selection {
            start: "/body/p[1]".into(),
            end: "/body/p[2]".into(),
            text: "made  up words".into(),
        };
        highlighting::highlight(&mut record, &selection, Some("One"), Some(0), stamp);
        record.save().expect("saved");

        let listed = kept_of(Some(folder.path()), &path, Some("A title".into()));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].words, "“made up words”");
        assert_eq!(detail(&listed[0], None), "A title · One");
        assert_eq!(detail(&listed[0], Some(0)), "A title · One · page 1");
        delete(Some(folder.path()), &mut record, &listed[0]);
        assert!(kept_of(Some(folder.path()), &path, None).is_empty());
    }
}
