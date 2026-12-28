//! The book's highlights and notes, in KOReader's sidecar format, and
//! their drawing over a laid out page. Drawing changes pixels only, never the
//! layout. Fields this app does not know stay as they are.

use kashkol_engine::Selection;
use reading_data::{Annotation, AnnotationId, Book, HighlightStyle, NewHighlight};

use super::Pages;
use crate::canvas::{BLACK, Canvas, Rect};

/// How a new highlight looks, and when it was made.
#[derive(Clone, Copy, Debug)]
pub struct Stamp<'a> {
    pub style: HighlightStyle,
    pub color: &'a str,
    /// Local time, as [`reading_data::format_datetime`] writes it
    pub now: &'a str,
}

/// One highlight of a book laid out from places (not of a PDF).
#[derive(Clone, Debug)]
pub struct Mark {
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
pub struct Marks {
    /// In the order of the book
    list: Vec<Mark>,
}

fn words(annotation: &Annotation, name: &str) -> Option<String> {
    let value = annotation.0.str(name)?;
    (!value.is_empty()).then(|| value.into_owned())
}

fn mark(annotation: &Annotation) -> Option<Mark> {
    if !annotation.is_highlight() {
        return None;
    }
    Some(Mark {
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

impl Marks {
    pub fn read(book: &Book) -> Self {
        Self {
            list: book.annotations().iter().filter_map(mark).collect(),
        }
    }

    /// Read again, keeping the pages already known.
    pub fn refresh(&mut self, book: &Book) {
        let old = std::mem::take(&mut self.list);
        *self = Self::read(book);
        for mark in &mut self.list {
            mark.pages = old
                .iter()
                .find(|o| o.start == mark.start && o.end == mark.end)
                .and_then(|o| o.pages);
        }
    }

    pub fn list(&self) -> &[Mark] {
        &self.list
    }

    /// The page a highlight begins on, to jump to.
    pub fn page_of(&self, pages: &dyn Pages, index: usize) -> Option<u32> {
        pages.page_of_place(&self.list.get(index)?.start)
    }

    /// After the book was laid out again.
    pub fn relaid(&mut self) {
        for mark in &mut self.list {
            mark.pages = None;
        }
    }

    /// The boxes on `page` of each highlight that reaches it.
    fn on<'a>(
        &'a mut self,
        pages: &'a dyn Pages,
        page: u32,
    ) -> impl Iterator<Item = (usize, &'a Mark, Vec<Rect>)> {
        self.list
            .iter_mut()
            .enumerate()
            .filter_map(move |(i, mark)| {
                if mark.pages.is_none() {
                    let first = pages.page_of_place(&mark.start)?;
                    let last = pages.page_of_place(&mark.end)?;
                    mark.pages = Some((first, last));
                }
                let (first, last) = mark.pages?;
                (first..=last).contains(&page).then(|| {
                    let boxes = pages.boxes(page, &mark.start, &mark.end);
                    (i, &*mark, boxes)
                })
            })
    }

    /// Over the page just drawn. `thick` is the width of a line.
    pub fn draw(&mut self, canvas: &mut Canvas, pages: &dyn Pages, page: u32, thick: i32) {
        for (_, mark, boxes) in self.on(pages, page) {
            for area in boxes {
                paint(canvas, area, &mark.drawer, thick);
            }
        }
    }

    /// A small mark in the right margin beside the first line of each
    /// highlight that has a note and begins on this page.
    pub fn draw_notes(
        &mut self,
        canvas: &mut Canvas,
        pages: &dyn Pages,
        page: u32,
        margin: i32,
        side: i32,
    ) {
        let side = side.min(margin - side / 4).max(8);
        let x = canvas.width - margin / 2 - side / 2;
        for (_, mark, boxes) in self.on(pages, page) {
            let begins = mark.pages.is_some_and(|(first, _)| first == page);
            if let Some(line) = boxes.first()
                && mark.note.is_some()
                && begins
            {
                note_mark(canvas, x, line.y + (line.h - side) / 2, side);
            }
        }
    }

    /// The highlight under a finger; of several, the last made.
    pub fn at(&mut self, pages: &dyn Pages, page: u32, x: i32, y: i32) -> Option<usize> {
        self.on(pages, page)
            .filter(|(_, _, boxes)| boxes.iter().any(|b| b.contains(x, y)))
            .map(|(i, ..)| i)
            .last()
    }
}

/// A sheet of paper with two lines of writing.
fn note_mark(canvas: &mut Canvas, x: i32, y: i32, side: i32) {
    let thick = (side / 9).max(1);
    let mut ink = |dx, dy, w, h| canvas.fill(Rect::new(x + dx, y + dy, w, h), BLACK);
    ink(0, 0, side, thick);
    ink(0, side - thick, side, thick);
    ink(0, 0, thick, side);
    ink(side - thick, 0, thick, side);
    for line in [side / 3, side * 2 / 3 - thick] {
        ink(side / 4, line, side - side / 2, thick);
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
        "invert" => shade(canvas, area, |p| 255 - p),
        // Grey paper under the same ink
        _ => shade(canvas, area, |p| (u32::from(p) * 0xdd / 255) as u8),
    }
}

/// Marks the selection. One already there is left as it is, with its note.
pub fn highlight(
    book: &mut Book,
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

pub fn delete(book: &mut Book, id: &AnnotationId) {
    book.remove_annotation(id);
}

#[cfg(test)]
mod tests {
    use super::super::made_up::{LINE, Made, place};
    use super::*;
    use crate::canvas::WHITE;
    use reading_data::Locations;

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
    fn book(dir: &std::path::Path) -> (Book, std::path::PathBuf) {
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
        let book = Locations::default()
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
        let marks = Marks::read(&book);
        assert_eq!(marks.list().len(), 1);
        assert_eq!(marks.list()[0].note.as_deref(), Some("a note"));
        delete(&mut book, &id);
        book.save().expect("saved");
        assert!(Marks::read(&book).list().is_empty());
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
            Marks::read(&book).draw(&mut canvas, &pages, 0, 4);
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
            let mut marks = Marks::read(&book);
            for (page, lines) in [(0, 1), (1, 4), (2, 1), (3, 0)] {
                let mut canvas = Canvas::new(500, 240);
                marks.draw(&mut canvas, &pages, page, 4);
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
            assert_eq!(marks.at(&pages, 0, x, y), Some(0));
            let (x, y) = pages.point(3, 0);
            assert_eq!(marks.at(&pages, 0, x, y), None);
            assert_eq!(marks.page_of(&pages, 0), Some(0));
        }
    }
}
