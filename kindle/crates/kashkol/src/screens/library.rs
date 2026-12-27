//! The grid of covers, scrolled in whole rows.

use crate::canvas::{BLACK, Canvas, DARK, LIGHT, Rect, WHITE};
use crate::layout::Layout;
use crate::library::{Card, Info};
use crate::screens::{Context, Outcome, Refresh, Screen, button, exit_area, header};

/// A full refresh after this many scrolls.
const FULL_EVERY: u32 = 6;

#[derive(Default)]
pub struct LibraryScreen {
    top_row: usize,
    /// The visible books whose covers are still to be read.
    pending: Vec<usize>,
    scrolls: u32,
}

pub fn test_area(layout: &Layout) -> Rect {
    let exit = exit_area(layout);
    Rect::new(exit.x - layout.scale(180), exit.y, exit.w, exit.h)
}

fn cover_size(layout: &Layout) -> (usize, usize) {
    (layout.cover_width as usize, layout.cover_height as usize)
}

/// Where the cover in place `slot` of the screen goes.
pub fn cover_area(layout: &Layout, slot: usize) -> Rect {
    let (column, row) = (slot as i32 % layout.columns, slot as i32 / layout.columns);
    Rect::new(
        layout.margin() + column * (layout.cover_width + layout.gap()),
        layout.header() + row * layout.row_height() + layout.scale(4),
        layout.cover_width,
        layout.cover_height,
    )
}

impl LibraryScreen {
    fn rows(layout: &Layout, total: usize) -> usize {
        total.div_ceil(layout.columns as usize)
    }

    fn last_top(layout: &Layout, total: usize) -> usize {
        Self::rows(layout, total).saturating_sub(layout.rows as usize)
    }

    pub fn top_row(&self) -> usize {
        self.top_row
    }

    fn draw_book(canvas: &mut Canvas, context: &mut Context, slot: usize, card: &Card) {
        let layout = context.layout;
        let area = cover_area(&layout, slot);
        canvas.fill(area, WHITE);
        match &card.cover {
            Some(pixels) => canvas.image(area.x, area.y, area.w as u32, pixels),
            None => title_cover(canvas, context, area, &card.info),
        }
        canvas.frame(area, 1, DARK);
        let below = Rect::new(
            area.x - layout.gap() / 2 + 2,
            area.y + area.h,
            area.w + layout.gap() - 4,
            layout.row_height() - area.h - layout.scale(4),
        );
        canvas.fill(below, WHITE);
        let style = context.style(25);
        let top = below.y + layout.scale(8);
        context.fonts.paragraph(
            canvas,
            &card.info.title,
            style,
            (below.x, top),
            below.w,
            // Two lines at most.
            (top + (2.0 * 1.4 * style.px) as i32).min(below.y + below.h),
            true,
        );
    }

    fn scroll_bar(&self, canvas: &mut Canvas, layout: &Layout, total: usize) {
        let rows = Self::rows(layout, total);
        let shown = layout.rows as usize;
        if rows <= shown {
            return;
        }
        let top = layout.header() + layout.scale(4);
        let track = layout.key.height - top - layout.scale(4);
        let thumb = ((i64::from(track) * shown as i64 / rows as i64) as i32).max(layout.scale(30));
        let offset =
            i64::from(track - thumb) * self.top_row as i64 / Self::last_top(layout, total) as i64;
        let x = layout.key.width - layout.scale(9);
        canvas.fill(Rect::new(x + layout.scale(2), top, 2, track), LIGHT);
        canvas.fill(
            Rect::new(x, top + offset as i32, layout.scale(6).max(2), thumb),
            BLACK,
        );
    }
}

/// The stand-in for a book without a cover.
pub fn title_cover(canvas: &mut Canvas, context: &mut Context, area: Rect, info: &Info) {
    // Designed on a cover 214 wide.
    let s = |v: i32| v * area.w / 214;
    canvas.fill(area, WHITE);
    let inner = Rect::new(
        area.x + s(12),
        area.y + s(12),
        area.w - s(24),
        area.h - s(24),
    );
    canvas.frame(inner, s(3).max(1), BLACK);
    let title = crate::text::Style::new(s(28) as f32).bold();
    context.fonts.paragraph(
        canvas,
        &info.title,
        title,
        (inner.x + s(10), inner.y + s(36)),
        inner.w - s(20),
        inner.y + s(36) + (2.0 * 1.4 * title.px) as i32,
        true,
    );
    let author = crate::text::Style::new(s(22) as f32);
    context.fonts.paragraph_lines(
        canvas,
        &info.authors,
        author,
        (inner.x + s(10), inner.y + inner.h - s(62)),
        inner.w - s(20),
        1,
        true,
    );
}

impl Screen for LibraryScreen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let total = context.library.books.len();
        self.top_row = self.top_row.min(Self::last_top(&layout, total));
        header(canvas, context, "Kashkol", layout.scale(36));
        button(canvas, context, test_area(&layout), "Test");
        // Left out where the screen is too narrow for it.
        let style = context.style(28).ink(DARK);
        let count = context.fonts.single(&format!("{total} books"), style);
        let x = layout.scale(260);
        if x + (count.width as i32) < test_area(&layout).x {
            context
                .fonts
                .draw(canvas, &count, x as f32, layout.scale(68) as f32, style);
        }
        if total == 0 {
            let message = context.library.error.unwrap_or("There are no books here.");
            let style = context.style(36);
            context.fonts.label_centred(
                canvas,
                message,
                style,
                layout.key.width / 2,
                layout.key.height * 2 / 5,
            );
        }
        self.pending.clear();
        let first = self.top_row * layout.columns as usize;
        for (slot, index) in (first..total).take(layout.books_per_screen()).enumerate() {
            let card = context
                .library
                .cached(index, cover_size(&layout))
                .unwrap_or_else(|| {
                    self.pending.push(index);
                    Card {
                        info: context.library.name_only(index),
                        cover: None,
                    }
                });
            Self::draw_book(canvas, context, slot, &card);
        }
        self.scroll_bar(canvas, &layout, total);
    }

    fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    fn work(&mut self, canvas: &mut Canvas, context: &mut Context) {
        if !self.pending.is_empty() {
            let index = self.pending.remove(0);
            let layout = context.layout;
            if let Some(card) = context.library.card(index, cover_size(&layout)) {
                let slot = index - self.top_row * layout.columns as usize;
                Self::draw_book(canvas, context, slot, &card);
            }
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        if exit_area(&layout).contains(x, y) {
            return Outcome::Exit;
        }
        if test_area(&layout).contains(x, y) {
            return Outcome::Test;
        }
        let first = self.top_row * layout.columns as usize;
        let shown = (first..context.library.books.len()).take(layout.books_per_screen());
        for (slot, index) in shown.enumerate() {
            let mut cell = cover_area(&layout, slot);
            cell.h = layout.row_height() - layout.scale(8);
            if cell.contains(x, y) {
                return Outcome::Open(index);
            }
        }
        Outcome::Nothing
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        let height = layout.row_height();
        let rows = ((dy.abs() + height / 2) / height).clamp(1, layout.rows) as usize;
        let last = Self::last_top(&layout, context.library.books.len());
        let top = if dy < 0 {
            (self.top_row + rows).min(last)
        } else {
            self.top_row.saturating_sub(rows)
        };
        if top == self.top_row {
            return Outcome::Nothing;
        }
        self.top_row = top;
        self.scrolls += 1;
        Outcome::Redraw(if self.scrolls.is_multiple_of(FULL_EVERY) {
            Refresh::Full
        } else {
            Refresh::Partial
        })
    }
}
