//! The library as a screen: drawing, idle work, touches and events.

use std::any::Any;

use reading_data::LibraryView;

use super::covers::draw_cover;
use super::grid::covers_of;
use super::layout::{cover_size, stacked, strip_area, strip_cover};
use super::top::{draw_header, draw_no_books};
use super::{LibraryScreen, Wanted};
use crate::canvas::{Canvas, Rect};
use crate::screens::details::Details;
use crate::screens::{Context, Outcome, Refresh, STATUS, Screen, ServicesChanged};
use crate::shelf::Checked;
use crate::text::Placing;
use crate::view::books_count;

/// A full refresh after this many scrolls.
const FULL_EVERY: u32 = 6;

impl LibraryScreen {
    /// Sees to a book of the strip that is gone, and starts a waiting check.
    fn look_for_changes(&mut self, context: &mut Context) {
        context.library.shelf.notice_reading();
        // The book of the strip, deleted or renamed while the app runs.
        let current = context.library.shelf.catalog.current();
        if let Some(file) = current.and_then(|i| context.library.books.get(i).cloned()) {
            self.look_again(context, &file);
        }
        if context.library.shelf.wants_check() {
            let post = context.shared.post.clone();
            context.library.shelf.start(move || post.send(Checked));
        }
    }

    /// Moves the rows as a new list or view needs, or a folder or group left.
    fn follow_list(&mut self, context: &mut Context) {
        let layout = context.layout;
        let shelf = &context.library.shelf;
        if self.filter != shelf.filter || self.sort != shelf.sort {
            // Another list starts at its top.
            self.sort = shelf.sort;
            self.filter = shelf.filter.clone();
            (self.top_row, self.past_head) = (0, false);
        }
        self.version = context.library.shelf.version;
        let view = context.shared.settings.library_view;
        let columns = if view == LibraryView::List {
            1
        } else {
            layout.columns.max(1) as usize
        };
        if let Some((before, across)) = self.drawn_as.replace((view, columns))
            && before != view
        {
            // The same book stays at the top.
            self.top_row = self.top_row * across / columns;
        }
        if context.library.shelf.filter.group.is_none()
            && let Some(place) = self.before_group.take()
        {
            (self.top_row, self.past_head) = place;
        }
    }
}

impl Screen for LibraryScreen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        self.look_for_changes(context);
        self.follow_list(context);
        let shown = self.shown(context);
        self.top_row = self
            .top_row
            .min(ui::scroll::last_top(&shown.heights, shown.view));
        self.pending.clear();
        self.ahead = None;
        draw_header(canvas, context);
        if draw_no_books(canvas, context) {
            return;
        }
        if let Some(current) = shown.current.filter(|_| shown.head) {
            self.draw_head(canvas, context, current);
        }
        self.draw_chips(canvas, context, shown.chips_top);
        self.draw_cells(canvas, context, &shown);
        if context.library.shelf.items.is_empty() {
            let style = context.style(36);
            context.fonts.label_centred(
                canvas,
                &format!("{} here.", books_count(0)),
                style,
                layout.key.width / 2,
                shown.grid_top + layout.scale(100),
            );
        }
        self.scroll_bar(canvas, context, &shown);
        if self.pending.is_empty() {
            self.look_ahead(context, &shown);
        }
    }

    fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    fn work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let layout = context.layout;
        if self.pending.is_empty() {
            return Vec::new();
        }
        let shown = self.shown(context);
        match self.pending.remove(0) {
            Wanted::Current => {
                let area = strip_cover(&layout);
                if let Some(index) = shown.current
                    && let Some(card) = context.library.card(index, cover_size(area))
                {
                    draw_cover(canvas, context, area, &card, true);
                    // The size of the grid too: opening shows it, and so
                    // does the grid once another book is in the strip.
                    let size = layout.grid_cover();
                    context
                        .library
                        .card(index, (size.0 as usize, size.1 as usize));
                }
            }
            Wanted::Stack(slot) => {
                let item = shown.items[shown.drawn(self.top_row, &layout).start + slot];
                let area = shown.cell(self.top_row, slot, &layout);
                if let Some(covers) = covers_of(context, item).cloned() {
                    let size = cover_size(stacked(&layout, Self::stack_area(context, area), 0, 1));
                    for index in covers {
                        context.library.card(index as usize, size);
                    }
                    Self::draw_cell(canvas, context, area, item, None, true);
                }
            }
            Wanted::Cell(slot) => {
                let item = shown.items[shown.drawn(self.top_row, &layout).start + slot];
                let area = shown.cell(self.top_row, slot, &layout);
                if let Some(index) = Self::book_of(context, item) {
                    let size = Self::size_in(context, area);
                    let card = context.library.card(index, size);
                    Self::draw_cell(canvas, context, area, item, card, true);
                }
            }
        }
        if self.pending.is_empty() {
            self.look_ahead(context, &shown);
        }
        vec![context.whole()]
    }

    fn release(&mut self) {
        self.ahead = None;
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        context.library.shelf.gate.touched();
        self.ahead = None;
        let layout = context.layout;
        if y < layout.scale(STATUS) {
            return self.tap_status(x, context);
        }
        if let Some(outcome) = self.tap_header(x, y, context) {
            return outcome;
        }
        if context.library.books.is_empty() {
            return Self::tap_no_books(x, y, context);
        }
        let shown = self.shown(context);
        if shown.head
            && strip_area(&layout).contains(x, y)
            && let Some(book) = shown.current.and_then(|i| context.library.books.get(i))
        {
            let book = book.clone();
            self.look_again(context, &book);
            return Outcome::Read(book);
        }
        // The triangles of the scroll bar.
        let ends = [shown.grid_top, layout.key.height - layout.scale(100)];
        if x >= layout.key.width - layout.scale(56)
            && let Some(at) = ends
                .iter()
                .position(|&top| y >= top && y < top + layout.scale(100))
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
        if let Some(outcome) = self.tap_tile(x, y, context) {
            return outcome;
        }
        let Some(book) = self.book_at(x, y, context) else {
            return Outcome::Nothing;
        };
        self.look_again(context, &book);
        Outcome::Read(book)
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        context.library.shelf.gate.touched();
        self.ahead = None;
        let index = self
            .book_at(x, y, context)
            .and_then(|path| context.library.books.iter().position(|b| *b == path));
        index.map_or(Outcome::Nothing, |index| {
            Outcome::Push(Box::new(Details::new(context.library.books[index].clone())))
        })
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        context.library.shelf.gate.touched();
        self.ahead = None;
        if !self.step(context, dy < 0) {
            return Outcome::Nothing;
        }
        self.scrolls += 1;
        Outcome::Redraw(if self.scrolls.is_multiple_of(FULL_EVERY) {
            Refresh::Full
        } else {
            Refresh::Partial
        })
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> Outcome {
        if event.is::<Checked>() && context.library.take_check() {
            return self.redraw();
        }
        if event.is::<ServicesChanged>()
            && let Some((book, task)) = &self.left
            && let Some(seconds) = task.try_take()
        {
            let changed = context.library.shelf.set_time_left(book, seconds);
            self.left = None;
            if changed {
                return self.redraw();
            }
        }
        Outcome::Nothing
    }
}
