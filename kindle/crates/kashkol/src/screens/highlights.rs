//! Highlights: of one book or of all. Tap one to go to it; hold one of the
//! open book to write its note or delete it.

use std::path::{Path, PathBuf};

use reading_data::{AnnotationId, RecordFolders};
use ui::widgets::{Kind, Node, ScreenSize};

use crate::canvas::{Canvas, DARK, LIGHT, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::note;
use crate::screens::words::PageText;
use crate::screens::words::highlights::{self, DrawnHighlight, DrawnHighlights};
use crate::screens::words::overlay;
use crate::screens::{Context, Refresh, STATUS, Screen, ScreenRequest, components, head_back_area};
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
    highlights: Vec<Shown>,
    /// The page of each shown highlight of the open book.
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

fn rows(metrics: &ScreenMetrics) -> usize {
    let room = metrics.screen.height - metrics.scale(LIST);
    (room / metrics.scale(ROW).max(1)).max(1) as usize
}

fn shown(highlight: &DrawnHighlight, book: Option<PathBuf>, title: Option<String>) -> Shown {
    // One row, though the words may cross paragraphs
    let words: Vec<&str> = highlight.text.split_whitespace().collect();
    Shown {
        book,
        id: highlight.id.clone(),
        words: format!("“{}”", words.join(" ")),
        note: highlight.note.clone(),
        chapter: highlight.chapter.clone(),
        title,
        start: highlight.start.clone(),
        end: highlight.end.clone(),
        text: highlight.text.clone(),
    }
}

/// The two choices at the top.
fn choice(metrics: &ScreenMetrics, all: bool) -> Rect {
    let s = |v| metrics.scale(v);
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
            .and_then(|(data, path)| RecordFolders::own(data).open(path).ok())
            .map_or_else(Vec::new, |kept| {
                let highlights = DrawnHighlights::read(&kept);
                let each = |m| shown(m, Some(path.to_path_buf()), title.clone());
                highlights.list().iter().map(each).collect()
            })
    }

    fn read(&mut self, context: &mut Context) {
        self.highlights.clear();
        if self.all {
            let books = &context.covers.library.catalogue.books;
            // Only those with something kept, the latest read first.
            let mut kept: Vec<usize> = (0..books.len()).filter(|&i| books[i].record != 0).collect();
            kept.sort_by_key(|&i| std::cmp::Reverse(books[i].read));
            for index in kept {
                let title = context.covers.library.catalogue.books[index]
                    .title
                    .to_string();
                if let Some(path) = context.covers.books.get(index) {
                    let found = Self::kept(context, path, Some(title));
                    self.highlights.extend(found);
                }
            }
        } else if let Some(path) = &self.book {
            self.highlights = Self::kept(context, path, None);
        } else if let Some(book) = context.book.as_deref_mut()
            && let Some(record) = book.record()
        {
            let highlights = DrawnHighlights::read(record);
            let each = |m| shown(m, None, None);
            self.highlights = highlights.list().iter().map(each).collect();
        }
    }

    fn turn(&mut self, forward: bool, metrics: &ScreenMetrics) -> ScreenRequest {
        let per = rows(metrics);
        let to = if forward {
            Some(self.top + per).filter(|&t| t < self.highlights.len())
        } else {
            (self.top > 0).then(|| self.top.saturating_sub(per))
        };
        match to {
            Some(top) => {
                self.top = top;
                ScreenRequest::Redraw(Refresh::Partial)
            }
            None => ScreenRequest::Nothing,
        }
    }

    /// The row under a finger.
    fn row_at(&self, y: i32, metrics: &ScreenMetrics) -> Option<usize> {
        let from = y - metrics.scale(LIST);
        if from < 0 {
            return None;
        }
        let row = (from / metrics.scale(ROW).max(1)) as usize;
        let at = self.top + row;
        (row < rows(metrics) && at < self.highlights.len()).then_some(at)
    }
}

/// Whether notes can be written in the open book: not on the fixed pages of a
/// PDF or comic.
fn takes_notes(context: &Context) -> bool {
    context
        .book
        .as_deref()
        .is_some_and(|b| b.page_fit().is_none())
}

impl Screen for Highlights {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let (metrics, shape) = (context.metrics, context.metrics.screen);
        let s = |v| metrics.scale(v);
        let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
        if !self.settled {
            self.settled = true;
            self.one = context.book.is_some();
            self.all = !self.one;
        }
        // The design's page has no status line: its title is at the top.
        let mut back = head_back_area(&metrics);
        back.y -= s(STATUS);
        let title = Kind::Text {
            text: "Highlights".into(),
            px: 48,
            bold: true,
            centred: false,
            lines: 1,
        };
        let area = ui::canvas::Rect::new(s(115), 0, metrics.screen.width - s(139), s(112));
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
                nodes.push(Node::new(theirs(choice(&metrics, all)), kind));
            }
        }
        self.read(context);
        let per = rows(&metrics);
        self.top = self.top.min(self.highlights.len().saturating_sub(1));
        self.top -= self.top % per;
        self.pages = vec![None; self.highlights.len()];
        let width = metrics.screen.width - s(2 * SIDE);
        let end = self.highlights.len().min(self.top + per);
        for at in self.top..end {
            // Finding a page is work, so only for those seen
            if !self.all
                && self.book.is_none()
                && let Some(document) = context.book.as_deref().and_then(|b| b.document())
            {
                self.pages[at] = PageText::page_of_place(document, &self.highlights[at].start);
            }
            let highlight = &self.highlights[at];
            let parts: Vec<String> = [
                highlight.title.clone(),
                highlight.chapter.clone(),
                self.pages[at].map(|p| format!("page {}", p + 1)),
                highlight.note.as_ref().map(|n| format!("Note: {n}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let y = s(LIST) + (at - self.top) as i32 * s(ROW);
            for (text, px, down) in [(&highlight.words, 40, 16), (&parts.join(" · "), 32, 78)] {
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
            metrics.screen.width - s(70),
            s(LIST - 22),
            s(100),
            metrics.screen.height - s(LIST - 44),
        );
        let steps = vec![1; self.highlights.len()];
        let view = per as i32;
        nodes.extend(ui::scroll::nodes(screen, column, &steps, view, self.top));
        components(canvas, context, nodes);

        if self.highlights.is_empty() {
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
                metrics.screen.width / 2,
                metrics.screen.height / 3,
            );
        }
        if let Some(highlight) = self.asking.and_then(|i| self.highlights.get(i)) {
            let whole = context.whole();
            let has_note = highlight.note.is_some();
            if takes_notes(context) {
                overlay::choose_for(canvas, context, whole, has_note);
            } else {
                overlay::question(canvas, context, whole, has_note);
            }
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let metrics = context.metrics;
        if let Some(at) = self.asking.take() {
            let notes = takes_notes(context);
            let [_, write, third] = overlay::three_buttons(&metrics, context.whole());
            let delete = if notes {
                third
            } else {
                overlay::delete_button(&metrics, context.whole())
            };
            if notes
                && write.contains(x, y)
                && let Some(highlight) = self.highlights.get(at)
            {
                let about = note::About {
                    id: highlight.id.clone(),
                    start: &highlight.start,
                    end: &highlight.end,
                    words: &highlight.text,
                    note: highlight.note.as_deref(),
                };
                return note::open(about, context);
            }
            if delete.contains(x, y)
                && let Some(highlight) = self.highlights.get(at)
                && let Some(record) = context.book.as_deref_mut().and_then(|b| b.record())
            {
                let data = context.shared.sources.data.as_deref();
                note::forget(data, record.path(), &highlight.start, &highlight.end);
                highlights::delete(record, &highlight.id);
                // A save that fails is tried again when the book closes.
                let _ = record.save();
            }
            return ScreenRequest::Redraw(Refresh::Partial);
        }
        if y < metrics.scale(112) && x < metrics.scale(130) {
            return ScreenRequest::Back;
        }
        if self.one {
            for all in [false, true] {
                if choice(&metrics, all).contains(x, y) {
                    (self.all, self.top) = (all, 0);
                    return ScreenRequest::Redraw(Refresh::Partial);
                }
            }
        }
        if x >= metrics.screen.width - metrics.scale(ui::scroll::REACH) && y >= metrics.scale(LIST)
        {
            return self.turn(y > metrics.screen.height / 2, &metrics);
        }
        let Some(at) = self.row_at(y, &metrics) else {
            return ScreenRequest::Nothing;
        };
        if let Some(path) = &self.highlights[at].book {
            let start = &self.highlights[at].start;
            return if start.is_empty() {
                ScreenRequest::Read(path.clone())
            } else {
                ScreenRequest::ReadAt(path.clone(), start.clone())
            };
        }
        match (self.pages[at], context.book.as_deref_mut()) {
            (Some(page), Some(book)) => {
                book.go_to(page);
                ScreenRequest::Back
            }
            _ => ScreenRequest::Nothing,
        }
    }

    fn hold(&mut self, _x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if self.asking.is_some() {
            return ScreenRequest::Nothing;
        }
        // Only the open book's can be deleted here.
        self.asking = self
            .row_at(y, &context.metrics)
            .filter(|_| context.book.is_some())
            .filter(|&at| self.highlights[at].book.is_none());
        match self.asking {
            Some(_) => ScreenRequest::Redraw(Refresh::Partial),
            None => ScreenRequest::Nothing,
        }
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        self.turn(dy < 0, &context.metrics)
    }
}
