//! The grid and the list: books, folder stacks and captions, the scroll bar
//! and the covers read ahead.

use reading_data::LibraryView;
use ui::badges;
use ui::size::text;

use super::areas::{cover_size, screen_size, stacked, title_line};
use super::covers::round_cover;
use super::{LibraryScreen, Script, Shown, Wanted, script, set_lines, theirs, words};
use crate::canvas::{Canvas, Rect, WHITE};
use crate::cover_cache::{BookPreview, CoverPreload};
use crate::screens::{Context, components, draw_with_ui, rows};
use crate::text::Placing;
use crate::view::{Group, Item};

/// What a group's tile takes above its place, right of it and below it.
const GROUP_ABOVE: i32 = 8;
const SHADOW_DROP: i32 = 10;
const GROUP_BELOW: i32 = 66;
/// What a book's place takes under its cover.
const UNDER_BOOK: i32 = 58;
/// The size of a title under a cover, smaller in the Nastaliq of Urdu.
const TITLE_PX: i32 = text::SMALL;
const URDU_TITLE_PX: i32 = 24;
/// A folder's name and count under it.
const CAPTION_DOWN: i32 = 7;
const CAPTION_HIGH: i32 = 38;
/// The name on an empty folder: the room beside it and above its middle.
const NAME_ROOM: i32 = 24;
const NAME_SIDE: i32 = 12;
const NAME_UP: i32 = 24;
/// The scroll bar: how far above the grid it starts, its width and how far
/// past the foot it reaches.
const BAR_ABOVE: i32 = 38;
const BAR_WIDE: i32 = 40;
const BAR_PAST: i32 = 22;

/// The covers on the tile at a place.
pub(super) fn covers_of<'a>(context: &'a Context, item: usize) -> Option<&'a Vec<u32>> {
    match context.covers.library.items.get(item)? {
        Item::Folder { covers, .. } | Item::Group { covers, .. } => Some(covers),
        Item::Book(_) => None,
    }
}

/// The name of a series or subject.
pub(super) fn group_name(group: &Group) -> String {
    match group {
        Group::Series(name) | Group::Subject(name) => name.clone(),
        Group::NoSubject => "Without subject".to_owned(),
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
        preview: Option<BookPreview>,
        make: bool,
    ) -> bool {
        let list = context.shared.settings.library_view == LibraryView::List;
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        match context.covers.library.items.get(item) {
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
                    let (above, below) = (s(GROUP_ABOVE), s(GROUP_BELOW));
                    let wide = area.w + s(SHADOW_DROP);
                    let all = Rect::new(area.x, area.y - above, wide, area.h + below);
                    canvas.fill(all, WHITE);
                    Self::draw_stack(canvas, context, area, &name, &covers);
                    // On the front sheet, so that nothing sticks out of it.
                    let front = badges::front(screen_size(&metrics), theirs(area));
                    let front = Rect::new(front.x, front.y, front.w, front.h);
                    rows::tag(canvas, context, front, &books.to_string());
                    rows::centred(canvas, context, title_line(&metrics, area), &name, TITLE_PX);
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
                let preview = preview.unwrap_or_else(|| BookPreview {
                    titles: context.covers.name_only(index),
                    cover: None,
                });
                if list {
                    return rows::book_row(canvas, context, area, index, &preview, make);
                }
                // The cover, its shadow and badge, and the line under it.
                let wide = area.w + s(SHADOW_DROP);
                let all = Rect::new(area.x, area.y, wide, area.h + s(UNDER_BOOK));
                canvas.fill(all, WHITE);
                let done = rows::grid_cover(canvas, context, area, index, &preview, make);
                let line = title_line(&metrics, area);
                if let Some(book) = context.covers.library.catalogue.books.get(index) {
                    let title = book.title.to_string();
                    let px = if script(&title) == Script::Urdu {
                        URDU_TITLE_PX
                    } else {
                        TITLE_PX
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
            rows::list_cover_size(&context.metrics)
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
        let metrics = context.metrics;
        let below = area.y + area.h + metrics.scale(CAPTION_DOWN);
        let line = Rect::new(area.x, below, area.w, metrics.scale(CAPTION_HIGH));
        canvas.fill(line, WHITE);
        let (bold, plain) = (
            context.style(text::SMALL).bold(),
            context.style(text::SMALL),
        );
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
        let screen = screen_size(&context.metrics);
        draw_with_ui(canvas, context.fonts, |c, _| {
            badges::folder(c, screen, theirs(area))
        });
        let metrics = context.metrics;
        // Only what takes no work: the rest stays an empty frame.
        let pixels: Vec<Option<Vec<u8>>> = covers
            .iter()
            .enumerate()
            .map(|(at, &index)| {
                let size = cover_size(stacked(&metrics, area, at, covers.len()));
                context.covers.cached(index as usize, size)?.cover
            })
            .collect();
        // With no picture to show, the folder's name.
        if pixels.iter().all(Option::is_none) {
            let front = badges::front(screen, theirs(area));
            let style = context.style(text::MINOR).bold();
            let width = front.w - metrics.scale(NAME_ROOM);
            let at = (
                front.x + metrics.scale(NAME_SIDE),
                front.y + front.h / 2 - metrics.scale(NAME_UP),
            );
            context
                .fonts
                .paragraph_lines(canvas, name, style, at, (width, 1), true);
            return;
        }
        for (at, cover) in pixels.into_iter().enumerate() {
            let small = stacked(&metrics, area, at, covers.len());
            if let Some(pixels) = cover {
                canvas.image(small.x, small.y, small.w as u32, &pixels);
            }
            round_cover(canvas, context, small);
        }
    }

    /// The places on the screen with what takes no work, noting what is
    /// still to be read.
    pub(super) fn draw_cells(&mut self, canvas: &mut Canvas, context: &mut Context, shown: &Shown) {
        let metrics = context.metrics;
        let whole = shown.drawn(self.top_row, &metrics);
        let peeked = shown.peeked(self.top_row, &metrics);
        for (slot, at) in whole.chain(peeked).enumerate() {
            let item = shown.items[at];
            let area = shown.cell(self.top_row, slot, &metrics);
            let book = Self::book_of(context, item);
            let size = Self::size_in(context, area);
            let preview = book.and_then(|index| {
                context
                    .covers
                    .cached(index, size)
                    .or_else(|| context.covers.scaled(index, &metrics, size))
            });
            let unread = book.is_some() && preview.is_none();
            if let Some(covers) = covers_of(context, item)
                && (!shown.list
                    || matches!(
                        context.covers.library.items.get(item),
                        Some(Item::Group { .. })
                    ))
            {
                let size = cover_size(stacked(&metrics, Self::stack_area(context, area), 0, 1));
                let missing = |&i: &u32| context.covers.cached(i as usize, size).is_none();
                if covers.iter().any(missing) {
                    self.pending.push(Wanted::Stack(slot));
                }
            }
            if !Self::draw_cell(canvas, context, area, item, preview, false) || unread {
                self.pending.push(Wanted::Cell(slot));
            }
        }
    }

    /// The bar in the right margin with a triangle at each end.
    pub(super) fn scroll_bar(&self, canvas: &mut Canvas, context: &mut Context, shown: &Shown) {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let rows = shown.heights.len();
        // A screenful of rows is one step of the bar; the head counts as one
        // row more.
        let per = shown.rows(self.top_row, &metrics).max(1).min(rows);
        // With all rows on the screen there is nowhere to scroll to.
        let head = usize::from(shown.current.is_some() && rows > per);
        let steps = vec![1; rows + head];
        let at = if shown.head { 0 } else { self.top_row + head };
        let top = shown.grid_top - s(BAR_ABOVE);
        let column = ui::canvas::Rect::new(
            metrics.screen.width - s(BAR_WIDE),
            top,
            s(BAR_WIDE),
            metrics.screen.height + s(BAR_PAST) - top,
        );
        let view = per as i32;
        let nodes = ui::scroll::nodes(screen_size(&metrics), column, &steps, view, at);
        components(canvas, context, nodes);
    }

    /// Has the covers of the next screenful read, then of the one before.
    pub(super) fn look_ahead(&mut self, context: &mut Context, shown: &Shown) {
        let metrics = context.metrics;
        let drawn = shown.drawn(self.top_row, &metrics);
        let screenful = drawn.len();
        let next = drawn.end..(drawn.end + screenful).min(shown.items.len());
        let before = drawn.start.saturating_sub(screenful)..drawn.start;
        let size = if shown.list {
            rows::list_cover_size(&metrics)
        } else {
            let (width, height) = metrics.grid_cover();
            (width as usize, height as usize)
        };
        let jobs = next
            .chain(before)
            .filter_map(|at| Self::book_of(context, shown.items[at]))
            .filter_map(|index| context.covers.missing_cover(index, size))
            .collect();
        self.preload = CoverPreload::start(jobs);
    }
}
