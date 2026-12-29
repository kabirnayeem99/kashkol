//! Highlights: of one book or of all. Tap one to go to it; hold one of the
//! open book to write its note or delete it.

use std::path::PathBuf;

use ui::icons::{self, Icon};
use ui::parts::{Build, Lead};
use ui::size;
use ui::widgets::ScreenSize;

use crate::canvas::{Canvas, LIGHT, Rect};
use crate::device::refresh::Refresh;
use crate::highlight_list::{
    self, Shown, detail, kept_of, of_all, of_record, screenful_start, turned,
};
use crate::layout::ScreenMetrics;
use crate::reader::page_text::PageText;
use crate::screens::note;
use crate::screens::words::overlay::{self, Question};
use crate::screens::{Context, Screen, ScreenRequest, components};
use crate::text::Placing;

/// In the design's measure: where the list starts, and the height of a row.
const LIST: i32 = 252;
const ROW: i32 = 204;
const SIDE: i32 = size::MARGIN;
/// The two choices under the title, wide enough for icon and words.
const CHOICES_TOP: i32 = 129;
const CHOICE_WIDE: i32 = 290;
/// How far the scroll bar's column starts above and left of the list.
const SCROLL_OVER: i32 = 22;
const SCROLL_OUT: i32 = 10;
/// The words of a row and the line under them: size, and how far down.
const WORDS_PX: i32 = size::text::BODY;
const WORDS_DOWN: i32 = 16;
const DETAIL_PX: i32 = size::text::NOTE;
const DETAIL_DOWN: i32 = 78;
/// Thickness of the pale line under a row.
const ROW_LINE: i32 = 3;
/// Where the icon of an empty list starts.
const EMPTY_TOP: i32 = 440;

#[derive(Clone, Copy, Debug)]
enum Tap {
    Back,
    All(bool),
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
    taps: Vec<(ui::canvas::Rect, Tap)>,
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

impl Highlights {
    fn read(&mut self, context: &mut Context) {
        self.highlights.clear();
        if self.all {
            let books = &context.covers.library.catalogue.books;
            let data = context.shared.sources.data.as_deref();
            self.highlights = of_all(data, books, &context.covers.books);
        } else if let Some(path) = &self.book {
            self.highlights = kept_of(context.shared.sources.data.as_deref(), path, None);
        } else if let Some(book) = context.book.as_deref_mut()
            && let Some(record) = book.record()
        {
            self.highlights = of_record(record);
        }
    }

    fn turn(&mut self, forward: bool, metrics: &ScreenMetrics) -> ScreenRequest {
        let per = rows(metrics);
        match turned(self.top, self.highlights.len(), per, forward) {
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

/// What holding this row asks.
fn question(context: &Context, highlight: &Shown) -> Question {
    let has_note = highlight.note.is_some();
    if takes_notes(context) {
        Question::Held { has_note }
    } else {
        Question::Delete { has_note }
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
        let mut b = Build::new(screen, 0);
        b.title_bar("Highlights", Lead::Back(Tap::Back));
        if self.one {
            let chosen = Some(usize::from(self.all));
            b.segments(
                &["This book", "All books"],
                chosen,
                SIDE,
                CHOICES_TOP,
                CHOICE_WIDE,
            );
            b.last_icons(&[Icon(&icons::BOOK), Icon(&icons::BOOKS)]);
            b.choose(2, |i| Tap::All(i == 1));
        }
        self.read(context);
        let per = rows(&metrics);
        self.top = screenful_start(self.top, self.highlights.len(), per);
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
            let detail = detail(highlight, self.pages[at]);
            let y = s(LIST) + (at - self.top) as i32 * s(ROW);
            for (text, px, down) in [
                (&highlight.words, WORDS_PX, WORDS_DOWN),
                (&detail, DETAIL_PX, DETAIL_DOWN),
            ] {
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
                Rect::new(s(SIDE), y + s(ROW - ROW_LINE), width, s(ROW_LINE).max(1)),
                LIGHT,
            );
        }
        let column = ui::canvas::Rect::new(
            metrics.screen.width - s(SIDE + SCROLL_OUT),
            s(LIST - SCROLL_OVER),
            s(ui::scroll::REACH),
            metrics.screen.height - s(LIST - 2 * SCROLL_OVER),
        );
        let steps = vec![1; self.highlights.len()];
        let view = per as i32;
        if self.highlights.is_empty() {
            let line = if self.all { "" } else { "None in this book" };
            b.empty(
                Some(Icon(&icons::MARKER)),
                "No highlights yet",
                line,
                EMPTY_TOP,
            );
        }
        b.nodes
            .extend(ui::scroll::nodes(screen, column, &steps, view, self.top));
        components(canvas, context, b.nodes);
        self.taps = b.taps;

        if let Some(highlight) = self.asking.and_then(|i| self.highlights.get(i)) {
            let asked = question(context, highlight);
            overlay::ask(canvas, context, asked);
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let metrics = context.metrics;
        if let Some(at) = self.asking.take() {
            let Some(highlight) = self.highlights.get(at) else {
                return ScreenRequest::Redraw(Refresh::Partial);
            };
            let asked = question(context, highlight);
            let buttons = overlay::buttons(&metrics, context.fonts, asked);
            let on = buttons.iter().position(|b| b.contains(x, y));
            // The note, where it is offered, lies between the other two.
            if matches!(asked, Question::Held { .. }) && on == Some(1) {
                let about = note::About {
                    id: highlight.id.clone(),
                    start: &highlight.start,
                    end: &highlight.end,
                    words: &highlight.text,
                    note: highlight.note.as_deref(),
                };
                return note::open(about, context);
            }
            if on == Some(buttons.len() - 1)
                && let Some(record) = context.book.as_deref_mut().and_then(|b| b.record())
            {
                let data = context.shared.sources.data.as_deref();
                highlight_list::delete(data, record, highlight);
            }
            return ScreenRequest::Redraw(Refresh::Partial);
        }
        let tap = self.taps.iter().find(|(area, _)| area.contains(x, y));
        match tap.map(|t| t.1) {
            Some(Tap::Back) => return ScreenRequest::Back,
            Some(Tap::All(all)) => {
                (self.all, self.top) = (all, 0);
                return ScreenRequest::Redraw(Refresh::Partial);
            }
            None => {}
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
