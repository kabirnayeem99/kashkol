//! The library: the book being read, the categories, and the folder stacks and
//! books in a grid moved over in whole rows.

use std::any::Any;
use std::path::{Path, PathBuf};

use kashkol_services::Task;
use kashkol_services::stats::partial_md5;

use reading_data::LibraryView;
use ui::icons::{self, Icon};
use ui::marks;
use ui::screens::Page;
use ui::widgets::{Kind, Look, Node};

use crate::canvas::{BLACK, Canvas, LIGHT, Rect, WHITE};

use crate::decorations;
use crate::layout::Layout;
use crate::library::{Ahead, Card, Info};
use crate::screens::details::Details;
use crate::screens::{
    Context, Outcome, Place, Refresh, STATUS, Screen, ServicesChanged, components, draw_status,
    head_back_area, page_head,
};
use crate::screens::{overlay, rows, settings};
use crate::shelf::Checked;
use crate::text::{Line, Style};
use crate::view::{Category, Filter, Grid, Group, Item, Language, Show, Sort, books_count};

/// A full refresh after this many scrolls.
const FULL_EVERY: u32 = 6;

/// A picture still to be read.
#[derive(Clone, Copy, Debug)]
enum Wanted {
    /// The cover in a place of the grid.
    Cell(usize),
    /// The covers on a folder in a place of the grid.
    Stack(usize),
    /// The cover of the book being read.
    Current,
}

#[derive(Default)]
pub struct LibraryScreen {
    top_row: usize,
    /// The view the rows were moved over in, and how many books its rows had.
    drawn_as: Option<(LibraryView, usize)>,
    /// Whether the rows below the first have been moved to, which hides the
    /// book being read.
    past_head: bool,
    /// The covers still to be read.
    pending: Vec<Wanted>,
    scrolls: u32,
    /// The list's version that was drawn.
    version: u64,
    /// The filter rows were moved over.
    filter: Filter,
    sort: Sort,
    /// Where the rows were before a series or genre was opened.
    before_group: Option<(usize, bool)>,
    /// Covers of the rows around, being read before they are scrolled to.
    ahead: Option<Ahead>,
    /// A book found gone, for which the folder was asked to be read again.
    gone: Option<PathBuf>,
    chips: Vec<(Rect, Chip)>,
    /// The time left being asked for, and of which book in which state.
    left: Option<(PathBuf, Task<Option<u64>, ()>)>,
    asked: Option<(PathBuf, i64, u16)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Chip {
    Category(Category),
    More,
    Sort,
}

/// Where what is under the search box starts.
const TOP: i32 = 192;
/// The row of categories and the order.
const CHIPS: i32 = 136;
/// From the top of the chips to the books.
const UNDER_CHIPS: i32 = 124;
/// What the strip of the book being read adds above the chips.
const STRIP: i32 = 236;

/// The three dots.
pub fn menu_area(layout: &Layout) -> Rect {
    let s = |v| layout.scale(v);
    Rect::new(layout.key.width - s(12 + 106), s(86), s(106), s(106))
}

fn search_area(layout: &Layout) -> Rect {
    let s = |v| layout.scale(v);
    let right = menu_area(layout).x - s(14);
    Rect::new(s(60), s(86), right - s(60), s(106))
}

/// The glass in a folder's header.
fn folder_search(layout: &Layout) -> Rect {
    let menu = menu_area(layout);
    Rect::new(menu.x - layout.scale(120), menu.y, menu.w, menu.h)
}

/// The design's search box: a pill with a glass and the word.
fn draw_search(canvas: &mut Canvas, context: &mut Context) {
    let layout = context.layout;
    let area = search_area(&layout);
    let (border, side) = (layout.scale(4).max(1), layout.scale(56));
    let left = area.x + layout.scale(40);
    context.shared.with_ui(canvas, |c, _| {
        c.round_frame(theirs(area), area.h / 2, border, BLACK);
        let y = area.y + (area.h - side) / 2;
        icons::Painter::default().draw(c, Icon(&icons::SEARCH), left, y, side);
    });
    let after = left + side + layout.scale(22);
    words(canvas, context, "Search", context.style(40), after, area);
}

#[derive(Clone, Copy, PartialEq)]
enum Script {
    Latin,
    Bangla,
    Urdu,
}

/// The script of a title, which sets the height of its lines.
fn script(text: &str) -> Script {
    let first = text.chars().find(|c| c.is_alphabetic());
    match first {
        Some('\u{980}'..='\u{9ff}') => Script::Bangla,
        Some('\u{600}'..='\u{6ff}') => Script::Urdu,
        _ => Script::Latin,
    }
}

/// Draws wrapped lines of the height `tall` from `at`, each in the middle of
/// its own, and centred in `centred` if given. Returns the bottom.
fn set_lines(
    canvas: &mut Canvas,
    context: &mut Context,
    lines: &[Line],
    style: Style,
    (x, mut top): (i32, i32),
    tall: i32,
    centred: Option<i32>,
) -> i32 {
    for line in lines {
        let left = x as f32 + centred.map_or(0.0, |w| (w as f32 - line.width) / 2.0);
        let baseline = top as f32 + (tall as f32 - line.height) / 2.0 + line.ascent;
        context.fonts.draw(canvas, line, left, baseline, style);
        top += tall;
    }
    top
}

/// The two ways to a first book: "Get books" and "Connect to computer".
pub fn none_buttons(layout: &Layout) -> [Rect; 2] {
    let s = |v| layout.scale(v);
    [(s(300), s(718)), (s(480), s(822))]
        .map(|(w, y)| Rect::new((layout.key.width - w) / 2, y, w, s(80)))
}

/// Before there is any book.
fn draw_none(canvas: &mut Canvas, context: &mut Context) {
    let layout = context.layout;
    let s = |v| layout.scale(v);
    let middle = layout.key.width / 2;
    let side = s(128);
    context.shared.with_ui(canvas, |c, _| {
        icons::Painter::default().draw(c, Icon(&icons::BOOKS), middle - side / 2, s(420), side);
    });
    let style = context.style(60).bold();
    context
        .fonts
        .label_centred(canvas, "No books yet", style, middle, s(636));
    let nodes = none_buttons(&layout)
        .into_iter()
        .zip(["Get books", "Connect to computer"])
        .map(|(area, label)| {
            let kind = Kind::Strong {
                label: label.into(),
                filled: false,
                px: 36,
            };
            Node::new(theirs(area), kind)
        })
        .collect();
    components(canvas, context, nodes);
}

/// "5h left", or minutes under an hour.
fn left_words(seconds: u64) -> String {
    let minutes = (seconds + 30) / 60;
    if minutes < 60 {
        format!("{}m left", minutes.max(1))
    } else {
        format!("{}h left", (minutes + 30) / 60)
    }
}

/// A line of text, its middle at the middle of `area`.
fn words(canvas: &mut Canvas, context: &mut Context, text: &str, style: Style, x: i32, area: Rect) {
    let baseline = area.y + area.h / 2 + (style.px * 0.34) as i32;
    context.fonts.label(canvas, text, style, x, baseline);
}

/// Where the chips are with nothing scrolled: under the strip of the book
/// being read, if there is one.
fn chips_top(layout: &Layout, head: bool) -> i32 {
    layout.scale(TOP + if head { STRIP } else { 0 })
}

/// Where the cover in place `slot` goes, without the book being read above the
/// grid and with no folders in it.
pub fn cover_area(layout: &Layout, slot: usize) -> Rect {
    let (column, row) = (slot as i32 % layout.columns, slot as i32 / layout.columns);
    let top = layout.scale(TOP + UNDER_CHIPS) + rows::grid_pad(layout);
    cell(layout, column, top + row * rows::grid_row(layout))
}

/// How many rows of at least `least` go under `top`, and the height each has
/// when they share what is left.
fn spread(layout: &Layout, top: i32, least: i32) -> (i32, i32) {
    let room = layout.key.height - top;
    let rows = (room / least).max(1);
    (rows, room / rows)
}

fn cell(layout: &Layout, column: i32, top: i32) -> Rect {
    let (width, height) = layout.grid_cover();
    // The last column's shadow ends at the margin.
    let room = layout.key.width - 2 * layout.margin() - layout.scale(10);
    let gap = (room - layout.columns * width) / (layout.columns - 1).max(1);
    Rect::new(layout.margin() + column * (width + gap), top, width, height)
}

/// The strip of the book being read: a tap anywhere on it goes on reading.
pub fn strip_area(layout: &Layout) -> Rect {
    let width = layout.key.width - 2 * layout.margin();
    Rect::new(layout.margin(), layout.scale(230), width, layout.scale(186))
}

/// The button at its right.
fn strip_button(layout: &Layout) -> Rect {
    let strip = strip_area(layout);
    let (width, height) = (layout.scale(190), layout.scale(80));
    Rect::new(
        strip.x + strip.w - width,
        strip.y + (strip.h - height) / 2,
        width,
        height,
    )
}

/// Where the lines of the strip go: those of the title, the author's if there
/// is one and the line of progress, centred on the cover. `tall` and `under`
/// are the heights of a line of the title and of the author. The title has two
/// lines only where they fit.
fn strip_lines(layout: &Layout, tall: i32, under: Option<i32>, titles: usize) -> Vec<Rect> {
    let s = |v| layout.scale(v);
    let (strip, cover) = (strip_area(layout), strip_cover(layout));
    let x = cover.x + cover.w + s(28);
    let width = strip_button(layout).x - s(28) - x;
    let rest = under.map_or(0, |u| s(4) + s(u)) + s(6) + s(36);
    let titles = titles.min(((strip.h - rest) / s(tall)).max(1) as usize);
    let height = titles as i32 * s(tall) + rest;
    let mut y = strip.y + (strip.h - height) / 2;
    let mut line = |gap: i32, height: i32| {
        let area = Rect::new(x, y + gap, width, height);
        y += gap + height;
        area
    };
    let mut lines: Vec<Rect> = (0..titles).map(|_| line(0, s(tall))).collect();
    lines.extend(under.map(|u| line(s(4), s(u))));
    lines.push(line(s(6), s(36)));
    lines
}

/// Its cover.
pub fn strip_cover(layout: &Layout) -> Rect {
    let strip = strip_area(layout);
    Rect::new(strip.x, strip.y, layout.scale(124), strip.h)
}

fn cover_size(area: Rect) -> (usize, usize) {
    (area.w as usize, area.h as usize)
}

/// Every size at which a screen has a cover kept: the grid, the book being
/// read, the details and a folder's small ones.
pub(crate) fn cover_sizes(layout: &Layout) -> [(usize, usize); 5] {
    let grid = cell(layout, 0, 0);
    [
        cover_size(grid),
        cover_size(strip_cover(layout)),
        cover_size(crate::screens::details::cover_area(layout)),
        cover_size(stacked(layout, grid, 0, 1)),
        rows::list_cover_size(layout),
    ]
}

fn look(layout: &Layout) -> Look {
    Look::new(layout.key.width, layout.key.height, layout.key.dpi)
}

pub(super) fn theirs(area: Rect) -> ui::canvas::Rect {
    ui::canvas::Rect::new(area.x, area.y, area.w, area.h)
}

/// A filled shape with smooth round corners.
pub(super) fn rounded(
    canvas: &mut Canvas,
    context: &mut Context,
    area: Rect,
    radius: i32,
    grey: u8,
) {
    context
        .shared
        .with_ui(canvas, |c, _| c.round(theirs(area), radius, grey));
}

/// The stand-in for a book without a cover: an ornament with the title and
/// author, drawn once and kept in the cache.
pub fn title_cover(canvas: &mut Canvas, context: &mut Context, area: Rect, info: &Info) {
    let size = (area.w.max(0) as usize, area.h.max(0) as usize);
    let cache = context.shared.sources.cache.clone();
    let pixels = decorations::title_cover(
        cache.as_deref(),
        context.fonts,
        &info.title,
        &info.authors,
        size,
    );
    canvas.image(area.x, area.y, size.0 as u32, &pixels);
}

/// Rounds off a cover: paper outside the corners, and the design's line.
fn round_cover(canvas: &mut Canvas, context: &mut Context, area: Rect) {
    let layout = context.layout;
    // A small cover has a thinner line.
    let small = area.w < layout.scale(120);
    let radius = layout.scale(if small { 6 } else { 8 });
    let border = layout.scale(if small { 3 } else { 4 }).max(1);
    let half = radius as f32;
    for dy in 0..radius {
        for dx in 0..radius {
            if (half - dx as f32 - 0.5).hypot(half - dy as f32 - 0.5) <= half {
                continue;
            }
            for x in [area.x + dx, area.x + area.w - 1 - dx] {
                for y in [area.y + dy, area.y + area.h - 1 - dy] {
                    canvas.fill(Rect::new(x, y, 1, 1), WHITE);
                }
            }
        }
    }
    context.shared.with_ui(canvas, |c, _| {
        c.round_frame(theirs(area), radius, border, BLACK)
    });
}

/// A cover, or its stand-in, with a line around it. A stand-in is drawn anew
/// only if `make`: the first screen does not wait for them. False if one is
/// still to be drawn, and the frame is left empty.
pub(super) fn draw_cover(
    canvas: &mut Canvas,
    context: &mut Context,
    area: Rect,
    card: &Card,
    make: bool,
) -> bool {
    let done = put_cover(canvas, context, area, card, make);
    round_cover(canvas, context, area);
    done
}

/// The picture of a cover, or its stand-in, with nothing around it.
pub(super) fn put_cover(
    canvas: &mut Canvas,
    context: &mut Context,
    area: Rect,
    card: &Card,
    make: bool,
) -> bool {
    canvas.fill(area, WHITE);
    let mut done = true;
    match &card.cover {
        Some(pixels) => canvas.image(area.x, area.y, area.w as u32, pixels),
        None if make => title_cover(canvas, context, area, &card.info),
        None => {
            let size = (area.w.max(0) as usize, area.h.max(0) as usize);
            let cache = context.shared.sources.cache.as_deref();
            let (title, authors) = (&card.info.title, &card.info.authors);
            match decorations::kept_title_cover(cache, title, authors, size) {
                Some(pixels) => canvas.image(area.x, area.y, size.0 as u32, &pixels),
                None => done = false,
            }
        }
    }
    done
}

/// Where the small cover `at` of a folder's four goes.
fn stacked(layout: &Layout, area: Rect, at: usize, of: usize) -> Rect {
    let front = marks::front(look(layout), theirs(area));
    let (gap, room) = (layout.scale(8), layout.scale(32));
    let width = ((front.w - room) / 2).min((front.h - room) / 3) & !1;
    let height = width * 3 / 2;
    let (column, row) = (at as i32 % 2, at as i32 / 2);
    let across = if of == 1 { 1 } else { 2 };
    let down = if of > 2 { 2 } else { 1 };
    Rect::new(
        front.x + (front.w - across * width - (across - 1) * gap) / 2 + column * (width + gap),
        front.y + (front.h - down * height - (down - 1) * gap) / 2 + row * (height + gap),
        width,
        height,
    )
}

/// What the grid and the head show, worked out from the list each time.
struct Shown {
    /// The book being read, in the list.
    current: Option<usize>,
    head: bool,
    chips_top: i32,
    grid_top: i32,
    slack: i32,
    /// Rows of one book, not covers side by side.
    list: bool,
    grid: Grid,
    /// The places in the list that are in the grid: all but the book in the
    /// strip.
    items: Vec<usize>,
    /// The height of every row of the grid.
    heights: Vec<i32>,
    /// What the rows have under the chips once the head is scrolled away.
    view: i32,
}

impl Shown {
    /// How many whole rows are on the screen, from `top`.
    fn rows(&self, top: usize, layout: &Layout) -> usize {
        let room = layout.key.height - self.grid_top + self.slack;
        ui::scroll::shown(&self.heights, room, top)
    }

    /// The items on the screen, the first row being `top`.
    fn drawn(&self, top: usize, layout: &Layout) -> std::ops::Range<usize> {
        let from = (top * self.grid.columns).min(self.grid.items);
        let to = (from + self.rows(top, layout) * self.grid.columns).min(self.grid.items);
        from..to
    }

    /// Where the item in place `slot` of the screen is.
    fn cell(&self, top: usize, slot: usize, layout: &Layout) -> Rect {
        let columns = self.grid.columns;
        let above: i32 = self.heights.iter().skip(top).take(slot / columns).sum();
        if self.list {
            let width = layout.key.width - 2 * layout.margin();
            let height = self.heights.get(top + slot).copied().unwrap_or(0);
            return Rect::new(layout.margin(), self.grid_top + above, width, height);
        }
        let pad = rows::grid_pad(layout);
        cell(layout, (slot % columns) as i32, self.grid_top + above + pad)
    }
}

impl LibraryScreen {
    fn shown(&self, context: &Context) -> Shown {
        let layout = context.layout;
        let shelf = &context.library.shelf;
        let current = shelf
            .catalog
            .current()
            .filter(|_| shelf.filter.folder.as_os_str().is_empty() && shelf.filter.group.is_none());
        let head = current.is_some() && !self.past_head;
        let chips_top = chips_top(&layout, head);
        let list = context.shared.settings.library_view == LibraryView::List;
        let columns = if list {
            1
        } else {
            layout.columns.max(1) as usize
        };
        let items: Vec<usize> = (0..shelf.items.len())
            .filter(|&at| match shelf.items[at] {
                Item::Book(book) => current != Some(book as usize),
                Item::Folder { .. } | Item::Group { .. } => true,
            })
            .collect();
        let rows = items.len().div_ceil(columns);
        let grid_top = chips_top + layout.scale(UNDER_CHIPS);
        // Rows of the list share the height; those of the grid keep their
        // distance, and the last needs no room under it.
        let (row, slack) = if list {
            let (_, row) = spread(&layout, grid_top, rows::list_row(&layout));
            (row, 0)
        } else {
            (rows::grid_row(&layout), rows::grid_slack(&layout))
        };
        let heights = vec![row; rows];
        let view = layout.key.height - layout.scale(TOP + UNDER_CHIPS) + slack;
        Shown {
            current,
            head,
            chips_top,
            grid_top,
            slack,
            list,
            grid: Grid {
                columns,
                rows: ui::scroll::shown(&heights, view, 0).max(1),
                items: items.len(),
            },
            items,
            heights,
            view,
        }
    }

    pub fn top_row(&self) -> usize {
        self.top_row
    }

    /// The book of a place in the grid: a folder has none.
    fn book_of(context: &Context, item: usize) -> Option<usize> {
        match context.library.shelf.items.get(item)? {
            Item::Book(index) => Some(*index as usize),
            Item::Folder { .. } | Item::Group { .. } => None,
        }
    }

    /// A place of the grid, or a row of the list. False if a cover is still
    /// to be drawn.
    fn draw_cell(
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
                    rows::tag(canvas, context, area, &books.to_string());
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
    fn stack_area(context: &Context, area: Rect) -> Rect {
        if context.shared.settings.library_view == LibraryView::List {
            rows::list_cover(context, area)
        } else {
            area
        }
    }

    /// The size a cover has in a place.
    fn size_in(context: &Context, area: Rect) -> (usize, usize) {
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
        context
            .shared
            .with_ui(canvas, |c, _| marks::folder(c, look, theirs(area)));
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
                .paragraph_lines(canvas, name, style, at, width, 1, true);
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

    fn draw_head(&mut self, canvas: &mut Canvas, context: &mut Context, index: usize) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let area = strip_cover(&layout);
        let card = context.library.cached(index, cover_size(area));
        let known = card.is_some();
        let card = card.unwrap_or_else(|| Card {
            info: context.library.name_only(index),
            cover: None,
        });
        let drawn = draw_cover(canvas, context, area, &card, false);
        if !known || !drawn {
            self.pending.push(Wanted::Current);
        }
        let Some(book) = context.library.shelf.catalog.books.get(index) else {
            return;
        };
        let (title, authors) = (book.title.to_string(), book.authors.to_string());
        let (permille, read, path) = (book.permille, book.read, book.path.clone());
        self.ask_left(context, index, (path.clone(), read, permille));
        let left = context.library.shelf.time_left(&path);
        let go = strip_button(&layout);
        let kind = Kind::Strong {
            label: "Continue".into(),
            filled: false,
            px: 32,
        };
        components(canvas, context, vec![Node::new(theirs(go), kind)]);
        // Urdu is set smaller, on taller lines, and its title keeps to one.
        let (px, tall, most) = match script(&title) {
            Script::Latin => (40, 46, 2),
            Script::Bangla => (38, 48, 2),
            Script::Urdu => (34, 64, 1),
        };
        let (author_px, under) = match script(&authors) {
            Script::Urdu => (28, 52),
            _ => (32, 40),
        };
        let under = (!authors.is_empty()).then_some(under);
        let lines = strip_lines(&layout, tall, under, most);
        let titles = lines.len() - 1 - usize::from(under.is_some());
        let (x, width) = (lines[0].x, lines[0].w);
        let title_style = context.style(px).bold();
        let wrapped = context
            .fonts
            .wrap(&title, title_style, width as f32, titles);
        // A title of one line leaves the second to the others.
        let lines = strip_lines(&layout, tall, under, wrapped.len().max(1));
        let at = (x, lines[0].y);
        set_lines(canvas, context, &wrapped, title_style, at, s(tall), None);
        if let Some(under) = under {
            let style = context.style(author_px);
            let authors = context.fonts.wrap(&authors, style, width as f32, 1);
            let at = (x, lines[lines.len() - 2].y);
            set_lines(canvas, context, &authors, style, at, s(under), None);
        }
        let percent = format!("{}%", ((permille + 5) / 10).max(1));
        let style = context.style(32);
        // The bar keeps the room of the longest words after it, so that
        // nothing moves when the time comes.
        let longest = context.fonts.single("99% · 999h left", style).width;
        let room = longest.ceil() as i32;
        let text = match left {
            Some(seconds) => format!("{percent} · {}", left_words(seconds)),
            None => percent,
        };
        let line = lines[lines.len() - 1];
        let bar = Rect::new(x, line.y + (line.h - s(10)) / 2, width - room - s(22), s(10));
        words(canvas, context, &text, style, bar.x + bar.w + s(22), line);
        let done = (bar.w * i32::from(permille) / 1000).max(bar.h).min(bar.w);
        rounded(canvas, context, bar, bar.h / 2, LIGHT);
        let done = Rect::new(bar.x, bar.y, done, bar.h);
        rounded(canvas, context, done, bar.h / 2, BLACK);
    }

    /// Asks for the folder to be read again, once, if `book` is not there.
    fn look_again(&mut self, context: &mut Context, book: &Path) {
        if self.gone.as_deref() != Some(book) && !book.is_file() {
            self.gone = Some(book.to_owned());
            context.library.shelf.check(false);
        }
    }

    /// Has the time left in the book in the strip worked out, once for each
    /// state of the book.
    fn ask_left(&mut self, context: &mut Context, index: usize, state: (PathBuf, i64, u16)) {
        let Some(services) = &context.shared.services else {
            return;
        };
        if self.asked.as_ref() == Some(&state) {
            return;
        }
        let Some(file) = context.library.books.get(index).cloned() else {
            return;
        };
        let permille = state.2;
        let task = services.statistics.run(move |recording, _| {
            let md5 = partial_md5(&file).ok()?;
            recording.statistics.left_of(&md5, permille).ok().flatten()
        });
        self.left = Some((state.0.clone(), task));
        self.asked = Some(state);
    }

    /// The words of a chip, cut short with "…" if it would be too wide.
    fn chip_words(context: &mut Context, text: &str) -> String {
        let most = context.layout.scale(220) as f32;
        let style = context.style(34).bold();
        let mut words = text.to_owned();
        let mut kept = text.chars().count();
        while kept > 1 && context.fonts.single(&words, style).width > most {
            kept -= 1;
            let start: String = text.chars().take(kept).collect();
            words = format!("{}…", start.trim_end());
        }
        words
    }

    /// How wide a chip with these words is, `more` with its small arrow.
    fn chip_width(context: &mut Context, text: &str, more: bool) -> i32 {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let style = context.style(34).bold();
        let text = context.fonts.single(text, style).width.ceil() as i32;
        let arrow = if more { s(8 + 24) } else { 0 };
        (text + arrow + s(34)).max(s(92))
    }

    fn draw_chip(
        &mut self,
        canvas: &mut Canvas,
        context: &mut Context,
        area: Rect,
        (label, chosen, more): (&str, bool, bool),
        chip: Chip,
    ) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let ink = if chosen { WHITE } else { BLACK };
        // The node's pill is inset by 12 above and below; 80 of it show.
        let pill = Rect::new(area.x, area.y + (area.h - s(104)) / 2, area.w, s(104));
        let arrow = if more { s(8 + 24) } else { 0 };
        let text = if more { "" } else { label };
        let kind = if chosen {
            Kind::Chosen(text.to_owned())
        } else {
            Kind::Chip(text.to_owned())
        };
        components(canvas, context, vec![Node::new(theirs(pill), kind)]);
        if more {
            // Words and a small arrow share the pill.
            let style = context.style(34).ink(ink);
            let style = if chosen { style.bold() } else { style };
            let room = pill.w - arrow - s(34);
            let wide = (context.fonts.single(label, style).width.ceil() as i32).min(room);
            let x = pill.x + (pill.w - wide - arrow) / 2;
            words(canvas, context, label, style, x, pill);
            let (x, y) = ((x + wide + s(8)) as f32, (pill.y + pill.h / 2) as f32);
            let u = |v: i32| s(v) as f32;
            let points = [
                (x + u(5), y - u(3)),
                (x + u(12), y + u(4)),
                (x + u(19), y - u(3)),
            ];
            context.shared.with_ui(canvas, |c, _| {
                icons::Painter::default().line_in(c, &points, u(3).max(1.0), ink)
            });
        }
        self.chips.push((area, chip));
    }

    /// The row of categories and the order.
    fn draw_chips(&mut self, canvas: &mut Canvas, context: &mut Context, top: i32) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        self.chips.clear();
        let shelf = &context.library.shelf;
        let filter = shelf.filter.clone();
        let (left, right) = (layout.margin(), layout.key.width - layout.margin());
        let sort = match shelf.sort {
            Sort::Recent => "Recent",
            Sort::Title => "Title",
            Sort::Author => "Author",
            Sort::Added => "Added",
            Sort::Series => "Series",
            Sort::Genres => "Genres",
        };
        // In a folder, only the categories of the books in it.
        let books = &context.library.books;
        let folder = context.library.shelf.folder().join(&filter.folder);
        let within = !filter.folder.as_os_str().is_empty();
        let names: Vec<String> = shelf
            .categories
            .categories()
            .into_iter()
            .filter(|c| {
                !within
                    || c.books.iter().any(|&b| {
                        books
                            .get(b as usize)
                            .is_some_and(|p| p.starts_with(&folder))
                    })
            })
            .map(|c| c.name)
            .collect();
        let height = s(CHIPS);
        // The order: its word and the sign.
        let style = context.style(36);
        let wide = context.fonts.single(sort, style).width.ceil() as i32;
        let side = s(56);
        let area = Rect::new(
            right - wide - s(12) - side,
            top,
            wide + s(12) + side,
            height,
        );
        words(canvas, context, sort, style, area.x, area);
        context.shared.with_ui(canvas, |c, _| {
            let y = area.y + (area.h - side) / 2;
            icons::Painter::default().draw(c, Icon(&icons::SORT), right - side, y, side);
        });
        self.chips.push((area, Chip::Sort));
        let end = area.x - s(18);
        let other = picked(&filter).map(|o| Self::chip_words(context, &o));
        // With one category there is nothing to choose.
        if names.len() < 2 && other.is_none() && filter.category == Category::All {
            return;
        }
        let more = other.as_deref().unwrap_or("More");
        let more_width = Self::chip_width(context, more, true);
        let mut list = vec![("All".to_owned(), Category::All)];
        list.extend(
            names
                .into_iter()
                .map(|n| (Self::chip_words(context, &n), Category::Named(n))),
        );
        if filter.category == Category::Without {
            list.push(("No category".to_owned(), Category::Without));
        }
        // The chosen one comes right after All if it would not be seen.
        let chosen = list.iter().position(|c| c.1 == filter.category);
        let (room, between) = (end - more_width - s(10), s(10));
        if let Some(at) = chosen.filter(|&at| at > 1) {
            let upto: i32 = list[..=at]
                .iter()
                .map(|c| Self::chip_width(context, &c.0, false) + between)
                .sum();
            if left + upto - between > room {
                let item = list.remove(at);
                list.insert(1, item);
            }
        }
        let mut x = left;
        for (label, category) in list {
            let w = Self::chip_width(context, &label, false);
            if x + w > room {
                break;
            }
            let area = Rect::new(x, top, w, height);
            let chosen = filter.category == category && other.is_none();
            self.draw_chip(
                canvas,
                context,
                area,
                (&label, chosen, false),
                Chip::Category(category),
            );
            x += w + between;
        }
        // A folder has no sheet behind it.
        if within {
            return;
        }
        let area = Rect::new(x, top, more_width, height);
        let label = (more, other.is_some(), true);
        self.draw_chip(canvas, context, area, label, Chip::More);
    }

    /// The bar in the right margin with a triangle at each end.
    fn scroll_bar(&self, canvas: &mut Canvas, context: &mut Context, shown: &Shown) {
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

    /// Moves a screenful of rows. False at the end.
    fn step(&mut self, context: &Context, down: bool) -> bool {
        let shown = self.shown(context);
        if down {
            if self.top_row + shown.rows(self.top_row, &context.layout) >= shown.heights.len() {
                return false;
            }
            if shown.head {
                // The book being read goes first; the rows stay.
                self.past_head = true;
            } else {
                self.top_row = ui::scroll::down(&shown.heights, shown.view, self.top_row);
            }
        } else if self.top_row == 0 {
            if !self.past_head || shown.current.is_none() {
                return false;
            }
            self.past_head = false;
        } else {
            self.top_row = ui::scroll::up(&shown.heights, shown.view, self.top_row);
        }
        true
    }

    /// Has the covers of the next screenful read, then of the one before.
    fn look_ahead(&mut self, context: &mut Context, shown: &Shown) {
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

    /// The item of the grid at a point.
    fn item_at(&self, x: i32, y: i32, context: &Context) -> Option<usize> {
        let layout = context.layout;
        let shown = self.shown(context);
        shown
            .drawn(self.top_row, &layout)
            .enumerate()
            .find(|&(slot, _)| {
                let mut area = shown.cell(self.top_row, slot, &layout);
                if !shown.list {
                    area.h += layout.scale(58);
                }
                area.contains(x, y)
            })
            .map(|(_, at)| shown.items[at])
    }

    /// The book being read, or the one in the grid, at a point.
    fn book_at(&self, x: i32, y: i32, context: &Context) -> Option<PathBuf> {
        let shown = self.shown(context);
        let index = match shown.current {
            Some(current) if shown.head && strip_area(&context.layout).contains(x, y) => current,
            _ => Self::book_of(context, self.item_at(x, y, context)?)?,
        };
        context.library.books.get(index).cloned()
    }

    fn redraw(&mut self) -> Outcome {
        Outcome::Redraw(Refresh::Partial)
    }
}

/// The line under a cover: as wide as the column and its gap allow, centred
/// on the cover with its shadow.
fn title_line(layout: &Layout, area: Rect) -> Rect {
    let next = cell(layout, 1, 0).x - cell(layout, 0, 0).x;
    let width = next - layout.scale(8);
    Rect::new(
        area.x + (area.w + layout.scale(10) - width) / 2,
        area.y + area.h + layout.scale(16),
        width,
        layout.scale(40),
    )
}

/// The covers on the tile at a place.
fn covers_of<'a>(context: &'a Context, item: usize) -> Option<&'a Vec<u32>> {
    match context.library.shelf.items.get(item)? {
        Item::Folder { covers, .. } | Item::Group { covers, .. } => Some(covers),
        Item::Book(_) => None,
    }
}

/// The name of a series or genre.
fn group_name(group: &Group) -> String {
    match group {
        Group::Series(name) | Group::Genre(name) => name.clone(),
        Group::NoGenre => "Without genre".to_owned(),
    }
}

/// What is picked besides a category, for the chip that says so.
fn picked(filter: &Filter) -> Option<String> {
    let show = match filter.show {
        Show::All => None,
        Show::Unread => Some("Unread"),
        Show::Reading => Some("Reading"),
        Show::Read => Some("Read"),
    };
    let language = match filter.language {
        Language::All => None,
        Language::English => Some("English"),
        Language::Bangla => Some("বাংলা"),
        Language::Urdu => Some("اردو"),
    };
    filter
        .author
        .clone()
        .or_else(|| filter.series.clone())
        .or_else(|| show.or(language).map(str::to_owned))
}

impl Screen for LibraryScreen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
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
        let shown = self.shown(context);
        self.top_row = self
            .top_row
            .min(ui::scroll::last_top(&shown.heights, shown.view));
        self.pending.clear();
        self.ahead = None;
        let folder = context.library.shelf.filter.folder.clone();
        if let Some(group) = context.library.shelf.filter.group.clone() {
            page_head(canvas, context, &group_name(&group));
        } else if folder.as_os_str().is_empty() {
            draw_status(canvas, context);
            draw_search(canvas, context);
        } else {
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            page_head(canvas, context, &name);
            let area = folder_search(&layout);
            let side = layout.scale(56);
            context.shared.with_ui(canvas, |c, _| {
                let (x, y) = (area.x + (area.w - side) / 2, area.y + (area.h - side) / 2);
                icons::Painter::default().draw(c, Icon(&icons::SEARCH), x, y, side);
            });
        }
        let menu = menu_area(&layout);
        for at in -1..=1 {
            let (x, y) = (
                menu.x + menu.w / 2,
                menu.y + menu.h / 2 + at * layout.scale(19),
            );
            let radius = layout.scale(5).max(1);
            let dot = Rect::new(x - radius, y - radius, 2 * radius, 2 * radius);
            rounded(canvas, context, dot, radius, BLACK);
        }
        if context.library.books.is_empty() && context.library.error.is_none() {
            draw_none(canvas, context);
            return;
        }
        if context.library.books.is_empty() {
            let message = context.library.error.unwrap_or_default();
            let style = context.style(60).bold();
            context.fonts.label_centred(
                canvas,
                message,
                style,
                layout.key.width / 2,
                layout.scale(640),
            );
            return;
        }
        if let Some(current) = shown.current.filter(|_| shown.head) {
            self.draw_head(canvas, context, current);
        }
        self.draw_chips(canvas, context, shown.chips_top);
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
            // The clock goes back to the top; the rest is the panel.
            if x < layout.scale(200) && (self.past_head || self.top_row > 0) {
                (self.top_row, self.past_head) = (0, false);
                return self.redraw();
            }
            return Outcome::Open(Place::QuickPanel);
        }
        if menu_area(&layout).contains(x, y) {
            return Outcome::Push(Box::new(overlay::open(&layout, Page::Menu)));
        }
        if context.library.shelf.filter.group.is_some() && head_back_area(&layout).contains(x, y) {
            let shelf = &mut context.library.shelf;
            shelf.filter.group = None;
            shelf.arrange();
            return self.redraw();
        }
        let within = !context.library.shelf.filter.folder.as_os_str().is_empty();
        if within && head_back_area(&layout).contains(x, y) {
            let shelf = &mut context.library.shelf;
            shelf.filter.folder.pop();
            shelf.arrange();
            return self.redraw();
        }
        let search = if within {
            folder_search(&layout)
        } else {
            search_area(&layout)
        };
        if search.contains(x, y) && context.library.shelf.filter.group.is_none() {
            return Outcome::Open(Place::Search);
        }
        if context.library.books.is_empty() {
            let [get, computer] = none_buttons(&layout);
            if get.contains(x, y) {
                return Outcome::Open(Place::Calibre);
            }
            if computer.contains(x, y) {
                return Outcome::Push(settings::open_at(context, Page::Usb));
            }
            return Outcome::Nothing;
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
            let shelf = &mut context.library.shelf;
            match chip {
                Chip::Category(category) => {
                    shelf.filter = Filter {
                        folder: shelf.filter.folder.clone(),
                        category,
                        ..Filter::default()
                    };
                }
                Chip::More => return Outcome::Open(Place::Collections),
                Chip::Sort => {
                    let button = self.chips.iter().find(|c| c.1 == Chip::Sort);
                    let button = button.map_or_else(|| Rect::new(0, 0, 0, 0), |c| c.0);
                    return Outcome::Push(Box::new(SortMenu { button }));
                }
            }
            shelf.arrange();
            return self.redraw();
        }
        if let Some(item) = self.item_at(x, y, context)
            && let Some(Item::Folder { path, .. }) = context.library.shelf.items.get(item)
        {
            context.library.shelf.filter.folder = path.clone();
            context.library.shelf.arrange();
            return self.redraw();
        }
        if let Some(item) = self.item_at(x, y, context)
            && let Some(Item::Group { group, .. }) = context.library.shelf.items.get(item)
        {
            self.before_group = Some((self.top_row, self.past_head));
            context.library.shelf.filter.group = Some(group.clone());
            context.library.shelf.arrange();
            return self.redraw();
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

/// The entries of the menu, as `ui` draws it.
pub fn menu_entries() -> [&'static str; 4] {
    ["Highlights", "Statistics", "Get books", "Exit Kashkol"]
}

/// Where the entry `at` is.
pub fn menu_row(layout: &Layout, at: usize) -> Rect {
    let width = layout.scale(640);
    Rect::new(
        layout.key.width - width - layout.scale(24),
        layout.scale(196 + 4) + at as i32 * layout.scale(112),
        width,
        layout.scale(112),
    )
}

/// The orders the sort button offers.
pub const SORTS: [(Sort, &str); 6] = [
    (Sort::Recent, "Recently read"),
    (Sort::Title, "Title"),
    (Sort::Author, "Author"),
    (Sort::Added, "Recently added"),
    (Sort::Series, "Series"),
    (Sort::Genres, "Genres"),
];

/// The box under the sort button, drawn like the menu.
pub struct SortMenu {
    button: Rect,
}

impl SortMenu {
    /// Under the button at `button`, moved in where it would leave the screen.
    pub fn whole(layout: &Layout, button: Rect) -> Rect {
        let s = |v| layout.scale(v);
        let (width, height) = (s(560), s(112) * (SORTS.len() as i32 + 1) + s(8));
        let x = (layout.key.width - s(24) - width).max(s(12));
        let under = button.y + s(116);
        let y = under.min(layout.key.height - height - s(12)).max(s(12));
        Rect::new(x, y, width, height)
    }

    /// Where the order `at` of [`SORTS`] is.
    pub fn row(layout: &Layout, button: Rect, at: usize) -> Rect {
        let whole = Self::whole(layout, button);
        Rect::new(
            whole.x,
            whole.y + layout.scale(4) + (at as i32 + 1) * layout.scale(112),
            whole.w,
            layout.scale(112),
        )
    }

    /// The half of the first row that says Grid, or List.
    pub fn view_half(layout: &Layout, button: Rect, view: LibraryView) -> Rect {
        let whole = Self::whole(layout, button);
        let half = whole.w / 2;
        let x = whole.x + if view == LibraryView::List { half } else { 0 };
        Rect::new(x, whole.y + layout.scale(4), half, layout.scale(112))
    }
}

const VIEWS: [(LibraryView, &str); 2] = [(LibraryView::Grid, "Grid"), (LibraryView::List, "List")];

impl Screen for SortMenu {
    // All of it takes taps: one beside the box closes it.
    fn area(&self, layout: &Layout) -> Option<Rect> {
        Some(Rect::new(0, 0, layout.key.width, layout.key.height))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let whole = Self::whole(&layout, self.button);
        let panel = Kind::Panel {
            radius: s(36),
            border: s(4).max(1),
            ink: BLACK,
        };
        components(canvas, context, vec![Node::new(theirs(whole), panel)]);
        for (view, label) in VIEWS {
            let half = Self::view_half(&layout, self.button, view);
            let chosen = context.shared.settings.library_view == view;
            if chosen {
                let pill = Rect::new(half.x + s(16), half.y + s(16), half.w - s(32), s(80));
                rounded(canvas, context, pill, pill.h / 2, BLACK);
            }
            let style = context.style(40).ink(if chosen { WHITE } else { BLACK });
            let style = if chosen { style.bold() } else { style };
            let wide = context.fonts.single(label, style).width.ceil() as i32;
            words(
                canvas,
                context,
                label,
                style,
                half.x + (half.w - wide) / 2,
                half,
            );
        }
        for (at, (sort, label)) in SORTS.iter().enumerate() {
            let row = Self::row(&layout, self.button, at);
            let current = *sort == context.library.shelf.sort;
            let style = context.style(40);
            let style = if current { style.bold() } else { style };
            words(canvas, context, label, style, row.x + s(40), row);
            if current {
                let (x, y) = (row.x + row.w - s(84), row.y + row.h / 2);
                let at = |dx: i32, dy: i32| ((x + s(dx)) as f32, (y + s(dy)) as f32);
                let tick = [at(0, 2), at(12, 14), at(36, -12)];
                let wide = s(6).max(2) as f32;
                context.shared.with_ui(canvas, |c, _| {
                    icons::Painter::default().line_in(c, &tick, wide, BLACK);
                });
            }
            {
                let thick = s(4).max(1);
                let line = Rect::new(row.x + thick, row.y, row.w - 2 * thick, thick);
                canvas.fill(line, LIGHT);
            }
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        for (view, _) in VIEWS {
            if Self::view_half(&layout, self.button, view).contains(x, y) {
                context.shared.settings.library_view = view;
                context.shared.save_settings();
                return Outcome::Home;
            }
        }
        let chosen =
            (0..SORTS.len()).find(|&at| Self::row(&layout, self.button, at).contains(x, y));
        if let Some(at) = chosen {
            context.library.shelf.set_sort(SORTS[at].0);
        }
        // A tap beside the box closes it and changes nothing. After a choice
        // the grid is drawn anew, not put back as it was.
        match chosen {
            Some(_) => Outcome::Home,
            None if Self::whole(&layout, self.button).contains(x, y) => Outcome::Nothing,
            None => Outcome::Back,
        }
    }
}

#[cfg(test)]
mod strip_tests {
    use super::*;
    use crate::layout::Key;

    #[test]
    fn the_lines_stay_in_the_strip_and_apart() {
        let layout = Layout::compute(Key::PW4);
        let (strip, button) = (strip_area(&layout), strip_button(&layout));
        // A line of each script, for the title and for the author.
        for tall in [46, 48, 64] {
            for under in [None, Some(40), Some(52)] {
                for titles in [1, 2] {
                    let lines = strip_lines(&layout, tall, under, titles);
                    assert!(lines.len() >= 2 + usize::from(under.is_some()));
                    for line in &lines {
                        assert!(line.y >= strip.y, "{tall} {under:?} {titles}");
                        assert!(line.y + line.h <= strip.y + strip.h);
                        assert!(line.x + line.w < button.x);
                    }
                    for pair in lines.windows(2) {
                        assert!(pair[0].y + pair[0].h <= pair[1].y);
                    }
                }
            }
        }
    }
}
