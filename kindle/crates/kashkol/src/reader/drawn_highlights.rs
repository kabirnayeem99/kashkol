//! The book's highlights and notes, in KOReader's sidecar format, and
//! their drawing over a laid out page. Drawing changes pixels only, never the
//! layout. Fields this app does not know stay as they are.

use kashkol_engine::Selection;
use reading_data::{Annotation, AnnotationId, ReadingRecord};

use crate::canvas::{BLACK, Canvas, Rect};
#[cfg(test)]
use crate::reader::highlighting::Stamp;
#[cfg(test)]
use crate::reader::highlighting::highlight;
use crate::reader::page_text::PageText;

/// A note's mark is never drawn smaller than this.
const MARK_LEAST: i32 = 8;
/// The parts of the mark, as shares of its side: its lines' thickness, where
/// the writing starts and how much of the margin is left free beside it.
const MARK_LINE_SHARE: i32 = 9;
const MARK_INSET_SHARE: i32 = 4;
const MARK_TEXT_SHARE: i32 = 3;
/// How much of each grey of the page stays under a lightened highlight, of 255.
const LIGHTENED: u32 = 0xdd;
const WHOLE_GREY: u32 = u8::MAX as u32;

/// One highlight of a book laid out from places (not of a PDF).
#[derive(Clone, Debug)]
pub struct DrawnHighlight {
    pub id: AnnotationId,
    pub start: String,
    pub end: String,
    pub text: String,
    pub note: Option<String>,
    pub chapter: Option<String>,
    drawer: String,
    /// The pages it begins and ends on, once asked
    pages: Option<(u32, u32)>,
}

#[derive(Default)]
pub struct DrawnHighlights {
    /// In the order of the book
    list: Vec<DrawnHighlight>,
}

fn words(annotation: &Annotation, name: &str) -> Option<String> {
    let value = annotation.0.str(name)?;
    (!value.is_empty()).then(|| value.into_owned())
}

fn drawn(annotation: &Annotation) -> Option<DrawnHighlight> {
    if !annotation.is_highlight() {
        return None;
    }
    Some(DrawnHighlight {
        id: annotation.id(),
        start: words(annotation, "pos0")?,
        end: words(annotation, "pos1")?,
        text: words(annotation, "text").unwrap_or_default(),
        note: words(annotation, "note"),
        chapter: words(annotation, "chapter"),
        drawer: words(annotation, "drawer").unwrap_or_default(),
        pages: None,
    })
}

impl DrawnHighlight {
    /// Its words, as if they were selected.
    pub fn selection(&self) -> Selection {
        Selection {
            start: self.start.clone(),
            end: self.end.clone(),
            text: self.text.clone(),
        }
    }
}

impl DrawnHighlights {
    pub fn read(book: &ReadingRecord) -> Self {
        Self {
            list: book.annotations().iter().filter_map(drawn).collect(),
        }
    }

    /// Read again, keeping the pages already known.
    pub fn refresh(&mut self, book: &ReadingRecord) {
        let old = std::mem::take(&mut self.list);
        *self = Self::read(book);
        for highlight in &mut self.list {
            highlight.pages = old
                .iter()
                .find(|o| o.start == highlight.start && o.end == highlight.end)
                .and_then(|o| o.pages);
        }
    }

    pub fn list(&self) -> &[DrawnHighlight] {
        &self.list
    }

    /// The highlight that is exactly these words.
    pub fn exactly(&self, selection: &Selection) -> Option<&DrawnHighlight> {
        self.list
            .iter()
            .find(|m| m.start == selection.start && m.end == selection.end)
    }

    /// The page a highlight begins on, to jump to.
    pub fn page_of(&self, pages: &dyn PageText, index: usize) -> Option<u32> {
        pages.page_of_place(&self.list.get(index)?.start)
    }

    /// After the book was laid out again.
    pub fn relaid(&mut self) {
        for highlight in &mut self.list {
            highlight.pages = None;
        }
    }

    /// The boxes on `page` of each highlight that reaches it.
    fn on<'a>(
        &'a mut self,
        pages: &'a dyn PageText,
        page: u32,
    ) -> impl Iterator<Item = (usize, &'a DrawnHighlight, Vec<Rect>)> {
        self.list
            .iter_mut()
            .enumerate()
            .filter_map(move |(i, highlight)| {
                if highlight.pages.is_none() {
                    let first = pages.page_of_place(&highlight.start)?;
                    let last = pages.page_of_place(&highlight.end)?;
                    highlight.pages = Some((first, last));
                }
                let (first, last) = highlight.pages?;
                (first..=last).contains(&page).then(|| {
                    let boxes = pages.boxes(page, &highlight.start, &highlight.end);
                    (i, &*highlight, boxes)
                })
            })
    }

    /// Over the page just drawn. `thick` is the width of a line.
    pub fn draw(&mut self, canvas: &mut Canvas, pages: &dyn PageText, page: u32, thick: i32) {
        for (_, highlight, boxes) in self.on(pages, page) {
            for area in boxes {
                paint(canvas, area, &highlight.drawer, thick);
            }
        }
    }

    /// A small mark in the right margin beside the first line of each
    /// highlight that has a note and begins on this page.
    pub fn draw_notes(
        &mut self,
        canvas: &mut Canvas,
        pages: &dyn PageText,
        page: u32,
        margin: i32,
        side: i32,
    ) {
        let side = side.min(margin - side / MARK_INSET_SHARE).max(MARK_LEAST);
        let x = canvas.width - margin / 2 - side / 2;
        for (_, highlight, boxes) in self.on(pages, page) {
            let begins = highlight.pages.is_some_and(|(first, _)| first == page);
            if let Some(line) = boxes.first()
                && highlight.note.is_some()
                && begins
            {
                note_mark(canvas, x, line.y + (line.h - side) / 2, side);
            }
        }
    }

    /// The highlight under a finger; of several, the last made.
    pub fn at(&mut self, pages: &dyn PageText, page: u32, x: i32, y: i32) -> Option<usize> {
        self.on(pages, page)
            .filter(|(_, _, boxes)| boxes.iter().any(|b| b.contains(x, y)))
            .map(|(i, ..)| i)
            .last()
    }
}

/// A sheet of paper with two lines of writing.
fn note_mark(canvas: &mut Canvas, x: i32, y: i32, side: i32) {
    let thick = (side / MARK_LINE_SHARE).max(1);
    let mut ink = |dx, dy, w, h| canvas.fill(Rect::new(x + dx, y + dy, w, h), BLACK);
    ink(0, 0, side, thick);
    ink(0, side - thick, side, thick);
    ink(0, 0, thick, side);
    ink(side - thick, 0, thick, side);
    let third = side / MARK_TEXT_SHARE;
    for line in [third, side - third - thick] {
        ink(side / MARK_INSET_SHARE, line, side - side / 2, thick);
    }
}

/// Changes every pixel of `area`.
pub fn shade(canvas: &mut Canvas, area: Rect, to: impl Fn(u8) -> u8) {
    let x0 = area.x.clamp(0, canvas.width);
    let x1 = area.x.saturating_add(area.w).clamp(x0, canvas.width);
    for y in area.y.max(0)..area.y.saturating_add(area.h).min(canvas.height) {
        let row = (y * canvas.width) as usize;
        for pixel in &mut canvas.pixels[row + x0 as usize..row + x1 as usize] {
            *pixel = to(*pixel);
        }
    }
}

/// One line of a highlight, in KOReader's ways of drawing them.
fn paint(canvas: &mut Canvas, area: Rect, drawer: &str, thick: i32) {
    let line = |y| Rect::new(area.x, y, area.w, thick);
    match drawer {
        "underscore" => canvas.fill(line(area.y + area.h - thick), BLACK),
        "strikeout" => canvas.fill(line(area.y + (area.h - thick) / 2), BLACK),
        "invert" => shade(canvas, area, |p| !p),
        // Grey paper under the same ink
        _ => shade(canvas, area, |p| {
            (u32::from(p) * LIGHTENED / WHOLE_GREY) as u8
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::WHITE;
    use crate::made_up::{LINE, Made, place};
    use reading_data::HighlightStyle;
    use reading_data::RecordFolders;

    const STAMP: Stamp = Stamp {
        style: HighlightStyle::Underline,
        color: "gray",
        now: "2026-01-02 03:04:05",
    };

    fn selection(from: String, to: String) -> Selection {
        Selection {
            start: from,
            end: to,
            text: "made up words".to_owned(),
        }
    }

    /// A book with a sidecar that has things this app knows nothing of
    fn book(dir: &std::path::Path) -> (ReadingRecord, std::path::PathBuf) {
        let path = dir.join("made-up.epub");
        std::fs::write(&path, "made up").expect("a book");
        let sidecar = dir.join("made-up.sdr");
        std::fs::create_dir(&sidecar).expect("a folder");
        let file = sidecar.join("metadata.epub.lua");
        std::fs::write(
            &file,
            "return { [\"something_new\"] = { [\"kept\"] = 7 }, [\"annotations\"] = {} }\n",
        )
        .expect("a sidecar");
        let book = RecordFolders::default()
            .open(path.to_str().expect("a name"))
            .expect("the book");
        (book, file)
    }

    #[test]
    fn highlights_are_saved_and_their_notes_kept() {
        let dir = tempfile::tempdir().expect("a folder");
        let (mut book, file) = book(dir.path());
        let chosen = selection(place(0, 1, 1), place(0, 2, 0));
        let id = highlight(&mut book, &chosen, Some("One"), Some(0), STAMP);
        // A note as KOReader would have written it
        book.edit_annotation(&id, STAMP.now, |a| a.set_note(Some("a note")));
        // Again over the same words: nothing is lost
        highlight(&mut book, &chosen, Some("One"), Some(0), STAMP);
        book.save().expect("saved");

        let text = std::fs::read_to_string(&file).expect("the sidecar");
        for kept in ["something_new", "underscore", "a note", "pageno"] {
            assert!(text.contains(kept), "{kept} in {text}");
        }
        let highlights = DrawnHighlights::read(&book);
        assert_eq!(highlights.list().len(), 1);
        assert_eq!(highlights.list()[0].note.as_deref(), Some("a note"));
        crate::reader::highlighting::remove(None, &mut book, &id, None);
        book.save().expect("saved");
        assert!(DrawnHighlights::read(&book).list().is_empty());
        let text = std::fs::read_to_string(&file).expect("the sidecar");
        assert!(text.contains("something_new"), "{text}");
    }

    #[test]
    fn each_style_of_highlight_looks_its_own_way() {
        let dir = tempfile::tempdir().expect("a folder");
        let pages = Made { urdu: false };
        let styles = [
            HighlightStyle::Underline,
            HighlightStyle::Lighten,
            HighlightStyle::Strikeout,
            HighlightStyle::Invert,
        ];
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for style in styles {
            let folder = dir.path().join(format!("{style:?}"));
            std::fs::create_dir(&folder).expect("a folder");
            let (mut book, _) = book(&folder);
            let chosen = selection(place(0, 1, 1), place(0, 2, 0));
            highlight(&mut book, &chosen, None, Some(0), Stamp { style, ..STAMP });
            let mut canvas = Canvas::new(500, 240);
            DrawnHighlights::read(&book).draw(&mut canvas, &pages, 0, 4);
            assert!(!seen.contains(&canvas.pixels), "{style:?}");
            seen.push(canvas.pixels);
        }
    }

    #[test]
    fn a_highlight_is_drawn_on_every_page_it_reaches() {
        let dir = tempfile::tempdir().expect("a folder");
        let (mut book, _) = book(dir.path());
        // From the last line of one page to the first of the third
        let long = selection(place(0, 3, 2), place(2, 0, 1));
        highlight(&mut book, &long, None, Some(0), STAMP);
        for urdu in [false, true] {
            let pages = Made { urdu };
            let mut highlights = DrawnHighlights::read(&book);
            for (page, lines) in [(0, 1), (1, 4), (2, 1), (3, 0)] {
                let mut canvas = Canvas::new(500, 240);
                highlights.draw(&mut canvas, &pages, page, 4);
                let marked = (0..4)
                    .filter(|line| {
                        let row = ((line + 1) * LINE - 1) * 500;
                        canvas.pixels[row as usize..][..500].contains(&BLACK)
                    })
                    .count();
                assert_eq!(marked, lines, "page {page}");
                // The rest of the page is untouched
                assert_eq!(canvas.pixels[0], WHITE);
            }
            let (x, y) = pages.point(3, 4);
            assert_eq!(highlights.at(&pages, 0, x, y), Some(0));
            let (x, y) = pages.point(3, 0);
            assert_eq!(highlights.at(&pages, 0, x, y), None);
            assert_eq!(highlights.page_of(&pages, 0), Some(0));
        }
    }
}
