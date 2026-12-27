//! The list of the open book's highlights: tap one to go to it, hold it to
//! delete it.

use reading_data::AnnotationId;
use ui::widgets::{Kind, Node, Row};

use crate::canvas::{Canvas, DARK};
use crate::layout::Layout;
use crate::screens::words::Pages;
use crate::screens::words::marks::{self, Mark, Marks};
use crate::screens::words::overlay;
use crate::screens::{Context, Outcome, Refresh, Screen, back_area, back_arrow, exit_area, header};

/// In the design's measure.
const ROW: i32 = 210;
const SIDE: i32 = 60;
const FOOT: i32 = 116;

#[derive(Default)]
struct Highlights {
    /// As last drawn, for taps
    marks: Vec<(AnnotationId, Option<u32>, bool)>,
    /// The first one shown
    top: usize,
    asking: Option<usize>,
}

pub fn open(_context: &mut Context) -> Option<Box<dyn Screen>> {
    Some(Box::new(Highlights::default()))
}

fn rows(layout: &Layout) -> usize {
    let room = layout.key.height - layout.header() - layout.scale(FOOT);
    (room / layout.scale(ROW).max(1)).max(1) as usize
}

fn says(mark: &Mark, page: Option<u32>) -> Row {
    // One row, though the words may cross paragraphs
    let words: Vec<&str> = mark.text.split_whitespace().collect();
    let mut row = Row::new(&format!("“{}”", words.join(" ")));
    let mut parts = Vec::new();
    parts.extend(mark.chapter.clone());
    parts.extend(page.map(|p| format!("page {}", p + 1)));
    parts.extend(mark.note.as_ref().map(|n| format!("Note: {n}")));
    row.sub = parts.join(" · ");
    row.one_line = true;
    row
}

impl Highlights {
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
        let from = y - layout.header();
        if from < 0 {
            return None;
        }
        let row = (from / layout.scale(ROW).max(1)) as usize;
        let at = self.top + row;
        (row < rows(layout) && at < self.marks.len()).then_some(at)
    }
}

impl Screen for Highlights {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        header(canvas, context, "Highlights", s(150));
        back_arrow(canvas, &layout);

        let mut shown = Vec::new();
        self.marks.clear();
        if let Some(book) = context.book.as_deref_mut()
            && let Some(sidecar) = book.sidecar()
        {
            let read = Marks::read(sidecar);
            self.top = self.top.min(read.list().len().saturating_sub(1));
            let per = rows(&layout);
            self.top -= self.top % per;
            let document = book.document();
            for (i, mark) in read.list().iter().enumerate() {
                let visible = (self.top..self.top + per).contains(&i);
                // Finding a page is work, so only for those seen
                let page = document
                    .filter(|_| visible)
                    .and_then(|d| Pages::page_of_place(d, &mark.start));
                self.marks
                    .push((mark.id.clone(), page, mark.note.is_some()));
                if visible {
                    shown.push(says(mark, page));
                }
            }
        }

        if self.marks.is_empty() {
            let style = context.style(36).ink(DARK);
            context.fonts.label_centred(
                canvas,
                "No highlights in this book yet.",
                style,
                layout.key.width / 2,
                layout.key.height / 3,
            );
        }
        let mut nodes = Vec::new();
        for (i, row) in (0..).zip(shown) {
            let area = ui::canvas::Rect::new(
                s(SIDE),
                layout.header() + i * s(ROW),
                layout.key.width - s(2 * SIDE),
                s(ROW),
            );
            nodes.push(Node::new(area, Kind::Row(row)));
        }
        overlay::render(canvas, context, |_| nodes);

        let per = rows(&layout);
        if self.marks.len() > per {
            let pages = self.marks.len().div_ceil(per);
            let style = context.style(30).ink(DARK);
            context.fonts.label_centred(
                canvas,
                &format!("Page {} of {pages}", self.top / per + 1),
                style,
                layout.key.width / 2,
                layout.key.height - s(45),
            );
        }
        if let Some(&(_, _, note)) = self.asking.and_then(|i| self.marks.get(i)) {
            let whole = context.whole();
            overlay::question(canvas, context, whole, note);
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        if let Some(at) = self.asking.take() {
            if overlay::delete_button(&layout, context.whole()).contains(x, y)
                && let Some((id, ..)) = self.marks.get(at)
                && let Some(sidecar) = context.book.as_deref_mut().and_then(|b| b.sidecar())
            {
                marks::delete(sidecar, id);
                // A save that fails is tried again when the book closes.
                let _ = sidecar.save();
            }
            return Outcome::Redraw(Refresh::Partial);
        }
        if back_area(&layout).contains(x, y) {
            return Outcome::Back;
        }
        if exit_area(&layout).contains(x, y) {
            return Outcome::Exit;
        }
        if y > layout.key.height - layout.scale(FOOT) {
            return self.turn(x >= layout.key.width / 2, &layout);
        }
        let page = self.row_at(y, &layout).and_then(|i| self.marks[i].1);
        match (page, context.book.as_deref_mut()) {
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
        self.asking = self.row_at(y, &context.layout);
        match self.asking {
            Some(_) => Outcome::Redraw(Refresh::Partial),
            None => Outcome::Nothing,
        }
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        self.turn(dy < 0, &context.layout)
    }
}
