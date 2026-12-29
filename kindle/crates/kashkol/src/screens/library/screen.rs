//! The library as a screen: drawing, idle work, touches and events.

use std::any::Any;

use reading_data::LibraryView;
use ui::size::text;

use super::areas::{cover_size, stacked, strip_area, strip_cover};
use super::covers::draw_cover;
use super::grid::covers_of;
use super::top::{draw_header, draw_no_books};
use super::{LibraryScreen, Wanted};
use crate::canvas::{Canvas, Rect};
use crate::device::refresh::Refresh;
use crate::library::LibraryScanned;
use crate::screens::details::BookDetailsScreen;
use crate::screens::{Context, STATUS, Screen, ScreenRequest, WorkerAnswered};
use crate::text::Placing;
use crate::view::books_count;

/// A full refresh after this many scrolls.
const FULL_EVERY: u32 = 6;
/// Where "0 books here." stands under the top of the grid.
const NONE_DOWN: i32 = 100;
/// The touch area of a triangle of the scroll bar.
const ARROW_HIGH: i32 = 100;
const ARROW_WIDE: i32 = 56;

impl LibraryScreen {
    /// Sees to a book of the strip that is gone, and starts a waiting check.
    fn look_for_changes(&mut self, context: &mut Context) {
        context.covers.library.notice_reading();
        // The book of the strip, deleted or renamed while the app runs.
        let current = context.covers.library.catalogue.current();
        if let Some(file) = current.and_then(|i| context.covers.books.get(i).cloned()) {
            self.gone.look(context.covers, &file);
        }
        if context.covers.library.wants_check() {
            let post = context.shared.post.clone();
            context
                .covers
                .library
                .start(move || post.send(LibraryScanned));
        }
    }

    /// Moves the rows as a new list or view needs, or a folder or group left.
    fn follow_list(&mut self, context: &mut Context) {
        let metrics = context.metrics;
        let library = &context.covers.library;
        if self.filter != library.filter || self.sort != library.sort {
            // Another list starts at its top.
            self.sort = library.sort;
            self.filter = library.filter.clone();
            (self.top_row, self.past_head) = (0, false);
        }
        self.version = context.covers.library.version;
        let view = context.shared.settings.library_view;
        let columns = if view == LibraryView::List {
            1
        } else {
            metrics.columns.max(1) as usize
        };
        if let Some((before, across)) = self.drawn_as.replace((view, columns))
            && before != view
        {
            // The same book stays at the top.
            self.top_row = self.top_row * across / columns;
        }
        if context.covers.library.filter.group.is_none()
            && let Some(place) = self.before_group.take()
        {
            (self.top_row, self.past_head) = place;
        }
    }
}

impl Screen for LibraryScreen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        self.look_for_changes(context);
        self.follow_list(context);
        let shown = self.shown(context);
        self.top_row = self
            .top_row
            .min(ui::scroll::last_top(&shown.heights, shown.view));
        self.pending.clear();
        self.preload = None;
        draw_header(canvas, context);
        if draw_no_books(canvas, context) {
            return;
        }
        if let Some(current) = shown.current.filter(|_| shown.head) {
            self.draw_head(canvas, context, current);
        }
        self.draw_chips(canvas, context, shown.chips_top);
        self.draw_cells(canvas, context, &shown);
        if context.covers.library.items.is_empty() {
            let style = context.style(text::MINOR);
            context.fonts.label_centred(
                canvas,
                &format!("{} here.", books_count(0)),
                style,
                metrics.screen.width / 2,
                shown.grid_top + metrics.scale(NONE_DOWN),
            );
        }
        self.scroll_bar(canvas, context, &shown);
        if self.pending.is_empty() {
            self.look_ahead(context, &shown);
        }
    }

    fn has_idle_work(&self) -> bool {
        !self.pending.is_empty()
    }

    fn do_idle_work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let metrics = context.metrics;
        if self.pending.is_empty() {
            return Vec::new();
        }
        let shown = self.shown(context);
        match self.pending.remove(0) {
            Wanted::Current => {
                let area = strip_cover(&metrics);
                if let Some(index) = shown.current
                    && let Some(preview) = context.covers.preview(index, cover_size(area))
                {
                    draw_cover(canvas, context, area, &preview, true);
                    // The size of the grid too: opening shows it, and so
                    // does the grid once another book is in the strip.
                    let size = metrics.grid_cover();
                    context
                        .covers
                        .preview(index, (size.0 as usize, size.1 as usize));
                }
            }
            Wanted::Stack(slot) => {
                let item = shown.items[shown.drawn(self.top_row, &metrics).start + slot];
                let area = shown.cell(self.top_row, slot, &metrics);
                if let Some(covers) = covers_of(context, item).cloned() {
                    let size = cover_size(stacked(&metrics, Self::stack_area(context, area), 0, 1));
                    for index in covers {
                        context.covers.preview(index as usize, size);
                    }
                    Self::draw_cell(canvas, context, area, item, None, true);
                }
            }
            Wanted::Cell(slot) => {
                let item = shown.items[shown.drawn(self.top_row, &metrics).start + slot];
                let area = shown.cell(self.top_row, slot, &metrics);
                if let Some(index) = Self::book_of(context, item) {
                    let size = Self::size_in(context, area);
                    let preview = context.covers.preview(index, size);
                    Self::draw_cell(canvas, context, area, item, preview, true);
                }
            }
        }
        if self.pending.is_empty() {
            self.look_ahead(context, &shown);
        }
        vec![context.whole()]
    }

    fn free_memory(&mut self) {
        self.preload = None;
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        context.covers.library.touch_pause.touched();
        self.preload = None;
        let metrics = context.metrics;
        if y < metrics.scale(STATUS) {
            return self.tap_status(x, context);
        }
        if let Some(request) = self.tap_header(x, y, context) {
            return request;
        }
        if context.covers.books.is_empty() {
            return Self::tap_no_books(x, y, context);
        }
        let shown = self.shown(context);
        if shown.head
            && strip_area(&metrics).contains(x, y)
            && let Some(book) = shown.current.and_then(|i| context.covers.books.get(i))
        {
            let book = book.clone();
            self.gone.look(context.covers, &book);
            return ScreenRequest::Read(book);
        }
        // The triangles of the scroll bar.
        let ends = [
            shown.grid_top,
            metrics.screen.height - metrics.scale(ARROW_HIGH),
        ];
        if x >= metrics.screen.width - metrics.scale(ARROW_WIDE)
            && let Some(at) = ends
                .iter()
                .position(|&top| y >= top && y < top + metrics.scale(ARROW_HIGH))
        {
            let dy = if at == 0 { 1 } else { -1 };
            return self.swipe(dy, context);
        }
        let chip = self
            .chips
            .iter()
            .find(|c| c.0.contains(x, y))
            .map(|c| c.1.clone());
        if let Some(chip) = chip {
            return self.tap_chip(chip, context);
        }
        // Brings the whole of that row, whose titles do not show yet.
        if self.on_peeked(x, y, context) {
            return self.swipe(-1, context);
        }
        if let Some(request) = self.tap_tile(x, y, context) {
            return request;
        }
        let Some(book) = self.book_at(x, y, context) else {
            return ScreenRequest::Nothing;
        };
        self.gone.look(context.covers, &book);
        ScreenRequest::Read(book)
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        context.covers.library.touch_pause.touched();
        self.preload = None;
        let index = self
            .book_at(x, y, context)
            .and_then(|path| context.covers.books.iter().position(|b| *b == path));
        index.map_or(ScreenRequest::Nothing, |index| {
            ScreenRequest::Push(Box::new(BookDetailsScreen::new(
                context.covers.books[index].clone(),
            )))
        })
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        context.covers.library.touch_pause.touched();
        self.preload = None;
        if !self.step(context, dy < 0) {
            return ScreenRequest::Nothing;
        }
        self.scrolls += 1;
        ScreenRequest::Redraw(if self.scrolls.is_multiple_of(FULL_EVERY) {
            Refresh::Full
        } else {
            Refresh::Partial
        })
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        if event.is::<LibraryScanned>() && context.covers.take_check() {
            return self.redraw();
        }
        if event.is::<WorkerAnswered>() && self.left.take(context.covers) {
            return self.redraw();
        }
        ScreenRequest::Nothing
    }
}
