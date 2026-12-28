//! The grid and the list: books, folder stacks and captions, the scroll bar
//! and the covers read ahead.

use reading_data::LibraryView;
use ui::marks;

use super::covers::round_cover;
use super::layout::{cover_size, look, stacked, title_line};
use super::{LibraryScreen, Script, Shown, Wanted, script, set_lines, theirs, words};
use crate::canvas::{Canvas, Rect, WHITE};
use crate::library::{Ahead, Card};
use crate::screens::{Context, components, rows, with_ui};
use crate::text::Placing;
use crate::view::{Group, Item};

/// The covers on the tile at a place.
pub(super) fn covers_of<'a>(context: &'a Context, item: usize) -> Option<&'a Vec<u32>> {
    match context.library.shelf.items.get(item)? {
        Item::Folder { covers, .. } | Item::Group { covers, .. } => Some(covers),
        Item::Book(_) => None,
    }
}

/// The name of a series or genre.
pub(super) fn group_name(group: &Group) -> String {
    match group {
        Group::Series(name) | Group::Genre(name) => name.clone(),
        Group::NoGenre => "Without genre".to_owned(),
    }
}

impl LibraryScreen {
    /// A place of the grid, or a row of the list. False if a cover is still
    /// to be drawn.
    pub(super) fn draw_cell(
        canvas: &mut Canvas,
        context: &mut Context,
        area: Rect,
        item: usize,
        card: Option<Card>,
        make: bool,
    ) -> bool {
        let list = context.shared.settings.library_view == LibraryView::List;
        let layout = context.layout;
        let s = |v| layout.scale(v);
        match context.library.shelf.items.get(item) {
            Some(Item::Group {
                group,
                books,
                covers,
            }) => {
                let (name, books, covers) = (group_name(group), *books, covers.clone());
                if list {
                    rows::group_row(canvas, context, area, &name, books);
                    let cover = rows::list_cover(context, area);
                    Self::draw_stack(canvas, context, cover, "", &covers);
                } else {
                    let all = Rect::new(area.x, area.y - s(8), area.w + s(10), area.h + s(66));
                    canvas.fill(all, WHITE);
                    Self::draw_stack(canvas, context, area, &name, &covers);
                    // On the front sheet, so that nothing sticks out of it.
                    let front = marks::front(look(&layout), theirs(area));
                    let front = Rect::new(front.x, front.y, front.w, front.h);
                    rows::tag(canvas, context, front, &books.to_string());
                    rows::centred(canvas, context, title_line(&layout, area), &name, 28);
                }
                true
            }
            Some(Item::Folder {
                name,
                books,
                covers,
                ..
            }) => {
                let (name, books, covers) = (name.clone(), *books, covers.clone());
                if list {
                    rows::folder_row(canvas, context, area, &name, books);
                } else {
                    Self::draw_stack(canvas, context, area, &name, &covers);
                    Self::draw_caption(canvas, context, area, &name, books);
                }
                true
            }
            Some(Item::Book(index)) => {
                let index = *index as usize;
                let card = card.unwrap_or_else(|| Card {
                    info: context.library.name_only(index),
                    cover: None,
                });
                if list {
                    return rows::book_row(canvas, context, area, index, &card, make);
                }
                // The cover, its shadow and marks, and the line under it.
                let all = Rect::new(area.x, area.y, area.w + s(10), area.h + s(58));
                canvas.fill(all, WHITE);
                let done = rows::grid_cover(canvas, context, area, index, &card, make);
                let line = title_line(&layout, area);
                if let Some(book) = context.library.shelf.catalog.books.get(index) {
                    let title = book.title.to_string();
                    let px = if script(&title) == Script::Urdu {
                        24
                    } else {
                        28
                    };
                    rows::centred(canvas, context, line, &title, px);
                }
                done
            }
            None => true,
        }
    }

    /// Where in a place a stack is drawn.
    pub(super) fn stack_area(context: &Context, area: Rect) -> Rect {
        if context.shared.settings.library_view == LibraryView::List {
            rows::list_cover(context, area)
        } else {
            area
        }
    }

    /// The size a cover has in a place.
    pub(super) fn size_in(context: &Context, area: Rect) -> (usize, usize) {
        if context.shared.settings.library_view == LibraryView::List {
            rows::list_cover_size(&context.layout)
        } else {
            cover_size(area)
        }
    }

    /// A folder's name in bold, and how many books it has.
    fn draw_caption(
        canvas: &mut Canvas,
        context: &mut Context,
        area: Rect,
        name: &str,
        books: impl std::fmt::Display,
    ) {
        let layout = context.layout;
        let below = area.y + area.h + layout.scale(7);
        let line = Rect::new(area.x, below, area.w, layout.scale(38));
        canvas.fill(line, WHITE);
        let (bold, plain) = (context.style(28).bold(), context.style(28));
        let count = format!(" · {books}");
        let count_width = context.fonts.single(&count, plain).width as i32;
        let room = area.w - count_width;
        let wide = context.fonts.single(name, bold).width.ceil() as i32;
        let name_width = wide.min(room);
        let x = area.x + (area.w - name_width - count_width) / 2;
        let lines = context.fonts.wrap(name, bold, (name_width + 1) as f32, 1);
        set_lines(canvas, context, &lines, bold, (x, line.y), line.h, None);
        words(canvas, context, &count, plain, x + name_width, line);
    }

    /// A folder: two sheets, the front one with up to four of its covers, or
    /// with its name if it has none.
    fn draw_stack(
        canvas: &mut Canvas,
        context: &mut Context,
        area: Rect,
        name: &str,
        covers: &[u32],
    ) {
        canvas.fill(area, WHITE);
        let look = look(&context.layout);
        with_ui(canvas, context.fonts, |c, _| {
            marks::folder(c, look, theirs(area))
        });
        let layout = context.layout;
        // Only what takes no work: the rest stays an empty frame.
        let pixels: Vec<Option<Vec<u8>>> = covers
            .iter()
            .enumerate()
            .map(|(at, &index)| {
                let size = cover_size(stacked(&layout, area, at, covers.len()));
                context.library.cached(index as usize, size)?.cover
            })
            .collect();
        // With no picture to show, the folder's name.
        if pixels.iter().all(Option::is_none) {
            let front = marks::front(look, theirs(area));
            let style = context.style(36).bold();
            let width = front.w - layout.scale(24);
            let at = (
                front.x + layout.scale(12),
                front.y + front.h / 2 - layout.scale(24),
            );
            context
                .fonts
                .paragraph_lines(canvas, name, style, at, (width, 1), true);
            return;
        }
        for (at, cover) in pixels.into_iter().enumerate() {
            let small = stacked(&layout, area, at, covers.len());
            if let Some(pixels) = cover {
                canvas.image(small.x, small.y, small.w as u32, &pixels);
            }
            round_cover(canvas, context, small);
        }
    }

    /// The places on the screen with what takes no work, noting what is
    /// still to be read.
    pub(super) fn draw_cells(&mut self, canvas: &mut Canvas, context: &mut Context, shown: &Shown) {
        let layout = context.layout;
        for (slot, at) in shown.drawn(self.top_row, &layout).enumerate() {
            let item = shown.items[at];
            let area = shown.cell(self.top_row, slot, &layout);
            let book = Self::book_of(context, item);
            let size = Self::size_in(context, area);
            let card = book.and_then(|index| {
                context
                    .library
                    .cached(index, size)
                    .or_else(|| context.library.scaled(index, &layout, size))
            });
            let unread = book.is_some() && card.is_none();
            if let Some(covers) = covers_of(context, item)
                && (!shown.list
                    || matches!(
                        context.library.shelf.items.get(item),
                        Some(Item::Group { .. })
                    ))
            {
                let size = cover_size(stacked(&layout, Self::stack_area(context, area), 0, 1));
                let missing = |&i: &u32| context.library.cached(i as usize, size).is_none();
                if covers.iter().any(missing) {
                    self.pending.push(Wanted::Stack(slot));
                }
            }
            if !Self::draw_cell(canvas, context, area, item, card, false) || unread {
                self.pending.push(Wanted::Cell(slot));
            }
        }
    }

    /// The bar in the right margin with a triangle at each end.
    pub(super) fn scroll_bar(&self, canvas: &mut Canvas, context: &mut Context, shown: &Shown) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let rows = shown.heights.len();
        // A screenful of rows is one step of the bar; the head counts as one
        // row more.
        let per = shown.rows(self.top_row, &layout).max(1).min(rows);
        // With all rows on the screen there is nowhere to scroll to.
        let head = usize::from(shown.current.is_some() && rows > per);
        let steps = vec![1; rows + head];
        let at = if shown.head { 0 } else { self.top_row + head };
        let top = shown.grid_top - s(38);
        let column = ui::canvas::Rect::new(
            layout.key.width - s(40),
            top,
            s(40),
            layout.key.height + s(22) - top,
        );
        let view = per as i32;
        let nodes = ui::scroll::nodes(look(&layout), column, &steps, view, at);
        components(canvas, context, nodes);
    }

    /// Has the covers of the next screenful read, then of the one before.
    pub(super) fn look_ahead(&mut self, context: &mut Context, shown: &Shown) {
        let layout = context.layout;
        let drawn = shown.drawn(self.top_row, &layout);
        let screenful = drawn.len();
        let next = drawn.end..(drawn.end + screenful).min(shown.items.len());
        let before = drawn.start.saturating_sub(screenful)..drawn.start;
        let size = if shown.list {
            rows::list_cover_size(&layout)
        } else {
            let (width, height) = layout.grid_cover();
            (width as usize, height as usize)
        };
        let jobs = next
            .chain(before)
            .filter_map(|at| Self::book_of(context, shown.items[at]))
            .filter_map(|index| context.library.missing_cover(index, size))
            .collect();
        self.ahead = Ahead::start(jobs);
    }
}
