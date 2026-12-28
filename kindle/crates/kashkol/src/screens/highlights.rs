//! Highlights: of one book or of all. Tap one to go to it; hold one of the
//! open book to write its note or delete it.

use std::path::{Path, PathBuf};

use reading_data::{AnnotationId, Locations};
use ui::widgets::{Kind, Look, Node};

use crate::canvas::{Canvas, DARK, LIGHT, Rect};
use crate::layout::Layout;
use crate::screens::note;
use crate::screens::words::Pages;
use crate::screens::words::marks::{self, Mark, Marks};
use crate::screens::words::overlay;
use crate::screens::{Context, Outcome, Refresh, STATUS, Screen, components, head_back_area};
use crate::text::Placing;

/// In the design's measure: where the list starts, and the height of a row.
const LIST: i32 = 252;
const ROW: i32 = 204;
const SIDE: i32 = 60;

struct Shown {
    /// The book, if it is not the open one.
    book: Option<PathBuf>,
    id: AnnotationId,
    words: String,
    note: Option<String>,
    chapter: Option<String>,
    title: Option<String>,
    start: String,
    end: String,
    text: String,
}

#[derive(Default)]
struct Highlights {
    /// The book whose highlights are "this book's": none is the open one.
    book: Option<PathBuf>,
    all: bool,
    /// Whether there is a "this book" to choose.
    one: bool,
    /// The two above are known.
    settled: bool,
    /// As last drawn, for taps
    marks: Vec<Shown>,
    /// The page of each shown mark of the open book.
    pages: Vec<Option<u32>>,
    /// The first one shown
    top: usize,
    asking: Option<usize>,
}

/// From the menu: all books, or the open book's.
pub fn open(_context: &mut Context) -> Option<Box<dyn Screen>> {
    Some(Box::new(Highlights::default()))
}

/// Those of one book, from its details.
pub fn of(book: PathBuf) -> Box<dyn Screen> {
    Box::new(Highlights {
        book: Some(book),
        one: true,
        settled: true,
        ..Highlights::default()
    })
}

fn rows(layout: &Layout) -> usize {
    let room = layout.key.height - layout.scale(LIST);
    (room / layout.scale(ROW).max(1)).max(1) as usize
}

fn shown(mark: &Mark, book: Option<PathBuf>, title: Option<String>) -> Shown {
    // One row, though the words may cross paragraphs
    let words: Vec<&str> = mark.text.split_whitespace().collect();
    Shown {
        book,
        id: mark.id.clone(),
        words: format!("“{}”", words.join(" ")),
        note: mark.note.clone(),
        chapter: mark.chapter.clone(),
        title,
        start: mark.start.clone(),
        end: mark.end.clone(),
        text: mark.text.clone(),
    }
}

/// The two choices at the top.
fn choice(layout: &Layout, all: bool) -> Rect {
    let s = |v| layout.scale(v);
    let (x, w) = if all { (SIDE + 226, 224) } else { (SIDE, 226) };
    Rect::new(s(x), s(129), s(w), s(106))
}

fn theirs(a: Rect) -> ui::canvas::Rect {
    ui::canvas::Rect::new(a.x, a.y, a.w, a.h)
}

impl Highlights {
    /// What a book's kept data has, for one that is not open.
    fn kept(context: &Context, path: &Path, title: Option<String>) -> Vec<Shown> {
        let data = context.shared.sources.data.as_deref();
        data.zip(path.to_str())
            .and_then(|(data, path)| Locations::own(data).open(path).ok())
            .map_or_else(Vec::new, |kept| {
                let marks = Marks::read(&kept);
                let each = |m| shown(m, Some(path.to_path_buf()), title.clone());
                marks.list().iter().map(each).collect()
            })
    }

    fn read(&mut self, context: &mut Context) {
        self.marks.clear();
        if self.all {
            let books = &context.library.shelf.catalog.books;
            // Only those with something kept, the latest read first.
            let mut kept: Vec<usize> = (0..books.len()).filter(|&i| books[i].state != 0).collect();
            kept.sort_by_key(|&i| std::cmp::Reverse(books[i].read));
            for index in kept {
                let title = context.library.shelf.catalog.books[index].title.to_string();
                if let Some(path) = context.library.books.get(index) {
                    let found = Self::kept(context, path, Some(title));
                    self.marks.extend(found);
                }
            }
        } else if let Some(path) = &self.book {
            self.marks = Self::kept(context, path, None);
        } else if let Some(book) = context.book.as_deref_mut()
            && let Some(sidecar) = book.sidecar()
        {
            let marks = Marks::read(sidecar);
            let each = |m| shown(m, None, None);
            self.marks = marks.list().iter().map(each).collect();
        }
    }

    fn turn(&mut self, forward: bool, layout: &Layout) -> Outcome {
        let per = rows(layout);
        let to = if forward {
            Some(self.top + per).filter(|&t| t < self.marks.len())
        } else {
            (self.top > 0).then(|| self.top.saturating_sub(per))
        };
        match to {
            Some(top) => {
                self.top = top;
                Outcome::Redraw(Refresh::Partial)
            }
            None => Outcome::Nothing,
        }
    }

    /// The row under a finger.
    fn row_at(&self, y: i32, layout: &Layout) -> Option<usize> {
        let from = y - layout.scale(LIST);
        if from < 0 {
            return None;
        }
        let row = (from / layout.scale(ROW).max(1)) as usize;
        let at = self.top + row;
        (row < rows(layout) && at < self.marks.len()).then_some(at)
    }
}

/// Whether notes can be written in the open book: not on the fixed pages of a
/// PDF or comic.
fn takes_notes(context: &Context) -> bool {
    context
        .book
        .as_deref()
        .is_some_and(|b| b.fixed_view().is_none())
}

impl Screen for Highlights {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let look = Look::new(layout.key.width, layout.key.height, layout.key.dpi);
        if !self.settled {
            self.settled = true;
            self.one = context.book.is_some();
            self.all = !self.one;
        }
        // The design's page has no status line: its title is at the top.
        let mut back = head_back_area(&layout);
        back.y -= s(STATUS);
        let title = Kind::Text {
            text: "Highlights".into(),
            px: 48,
            bold: true,
            centred: false,
            lines: 1,
        };
        let area = ui::canvas::Rect::new(s(115), 0, layout.key.width - s(139), s(112));
        let arrow = Kind::Icon(ui::icons::Icon(&ui::icons::PREVP), s(64));
        let mut nodes = vec![Node::new(theirs(back), arrow), Node::new(area, title)];
        if self.one {
            for (label, all) in [("This book", false), ("All books", true)] {
                let kind = Kind::Segment {
                    label: label.into(),
                    selected: self.all == all,
                    first: !all,
                    last: all,
                };
                nodes.push(Node::new(theirs(choice(&layout, all)), kind));
            }
        }
        self.read(context);
        let per = rows(&layout);
        self.top = self.top.min(self.marks.len().saturating_sub(1));
        self.top -= self.top % per;
        self.pages = vec![None; self.marks.len()];
        let width = layout.key.width - s(2 * SIDE);
        let end = self.marks.len().min(self.top + per);
        for at in self.top..end {
            // Finding a page is work, so only for those seen
            if !self.all
                && self.book.is_none()
                && let Some(document) = context.book.as_deref().and_then(|b| b.document())
            {
                self.pages[at] = Pages::page_of_place(document, &self.marks[at].start);
            }
            let mark = &self.marks[at];
            let parts: Vec<String> = [
                mark.title.clone(),
                mark.chapter.clone(),
                self.pages[at].map(|p| format!("page {}", p + 1)),
                mark.note.as_ref().map(|n| format!("Note: {n}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let y = s(LIST) + (at - self.top) as i32 * s(ROW);
            for (text, px, down) in [(&mark.words, 40, 16), (&parts.join(" · "), 32, 78)] {
                let style = context.style(px);
                context.fonts.paragraph_lines(
                    canvas,
                    text,
                    style,
                    (s(SIDE), y + s(down)),
                    (width, 1),
                    false,
                );
            }
            canvas.fill(
                Rect::new(s(SIDE), y + s(ROW - 3), width, s(3).max(1)),
                LIGHT,
            );
        }
        let column = ui::canvas::Rect::new(
            layout.key.width - s(70),
            s(LIST - 22),
            s(100),
            layout.key.height - s(LIST - 44),
        );
        let steps = vec![1; self.marks.len()];
        let view = per as i32;
        nodes.extend(ui::scroll::nodes(look, column, &steps, view, self.top));
        components(canvas, context, nodes);

        if self.marks.is_empty() {
            let style = context.style(36).ink(DARK);
            let text = if self.all {
                "No highlights yet."
            } else {
                "No highlights in this book yet."
            };
            context.fonts.label_centred(
                canvas,
                text,
                style,
                layout.key.width / 2,
                layout.key.height / 3,
            );
        }
        if let Some(mark) = self.asking.and_then(|i| self.marks.get(i)) {
            let whole = context.whole();
            let has_note = mark.note.is_some();
            if takes_notes(context) {
                overlay::choose_for(canvas, context, whole, has_note);
            } else {
                overlay::question(canvas, context, whole, has_note);
            }
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        if let Some(at) = self.asking.take() {
            let notes = takes_notes(context);
            let [_, write, third] = overlay::three_buttons(&layout, context.whole());
            let delete = if notes {
                third
            } else {
                overlay::delete_button(&layout, context.whole())
            };
            if notes
                && write.contains(x, y)
                && let Some(mark) = self.marks.get(at)
            {
                let about = note::About {
                    id: mark.id.clone(),
                    start: &mark.start,
                    end: &mark.end,
                    words: &mark.text,
                    note: mark.note.as_deref(),
                };
                return note::open(about, context);
            }
            if delete.contains(x, y)
                && let Some(mark) = self.marks.get(at)
                && let Some(sidecar) = context.book.as_deref_mut().and_then(|b| b.sidecar())
            {
                let data = context.shared.sources.data.as_deref();
                note::forget(data, sidecar.path(), &mark.start, &mark.end);
                marks::delete(sidecar, &mark.id);
                // A save that fails is tried again when the book closes.
                let _ = sidecar.save();
            }
            return Outcome::Redraw(Refresh::Partial);
        }
        if y < layout.scale(112) && x < layout.scale(130) {
            return Outcome::Back;
        }
        if self.one {
            for all in [false, true] {
                if choice(&layout, all).contains(x, y) {
                    (self.all, self.top) = (all, 0);
                    return Outcome::Redraw(Refresh::Partial);
                }
            }
        }
        if x >= layout.key.width - layout.scale(56) && y >= layout.scale(LIST) {
            return self.turn(y > layout.key.height / 2, &layout);
        }
        let Some(at) = self.row_at(y, &layout) else {
            return Outcome::Nothing;
        };
        if let Some(path) = &self.marks[at].book {
            let start = &self.marks[at].start;
            return if start.is_empty() {
                Outcome::Read(path.clone())
            } else {
                Outcome::ReadAt(path.clone(), start.clone())
            };
        }
        match (self.pages[at], context.book.as_deref_mut()) {
            (Some(page), Some(book)) => {
                book.go_to(page);
                Outcome::Back
            }
            _ => Outcome::Nothing,
        }
    }

    fn hold(&mut self, _x: i32, y: i32, context: &mut Context) -> Outcome {
        if self.asking.is_some() {
            return Outcome::Nothing;
        }
        // Only the open book's can be deleted here.
        self.asking = self
            .row_at(y, &context.layout)
            .filter(|_| context.book.is_some())
            .filter(|&at| self.marks[at].book.is_none());
        match self.asking {
            Some(_) => Outcome::Redraw(Refresh::Partial),
            None => Outcome::Nothing,
        }
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        self.turn(dy < 0, &context.layout)
    }
}
