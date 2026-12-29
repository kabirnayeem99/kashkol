//! The library: the book being read, the subjects, and the folder stacks and
//! books in a grid moved over in whole rows.

mod areas;
mod chips;
mod covers;
mod grid;
mod menu;
mod screen;
mod strip;
mod top;
mod touch;

use reading_data::LibraryView;

use self::areas::{TOP, UNDER_CHIPS, cell, chips_top, spread};
use crate::canvas::{Canvas, Rect};
use crate::cover_cache::CoverPreload;
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::library_filter::{grid_items, strip_book};
use crate::library_watch::{Gone, TimeLeft};
use crate::screens::{Context, ScreenRequest, draw_with_ui, rows};
use crate::text::{Line, Placing, Style};
pub use crate::view::SORTS;
use crate::view::{Filter, Grid, Item, Sort, SubjectFilter};

pub(crate) use areas::cover_sizes;
pub use areas::{cover_area, menu_area, none_buttons, strip_area, strip_cover};
pub use covers::title_cover;
pub(super) use covers::{draw_cover, put_cover};
pub use menu::{SortMenu, menu_entries, menu_row};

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
    /// Where the rows were before a series or subject was opened.
    before_group: Option<(usize, bool)>,
    /// Covers of the rows around, being read before they are scrolled to.
    preload: Option<CoverPreload>,
    gone: Gone,
    chips: Vec<(Rect, Chip)>,
    left: TimeLeft,
}

#[derive(Clone, Debug, PartialEq)]
enum Chip {
    Subject(SubjectFilter),
    More,
    Sort,
}

#[derive(Clone, Copy, PartialEq)]
enum Script {
    Latin,
    Bangla,
    Urdu,
}

/// How far under the middle of a line its baseline is, in the size of the
/// words.
const BASELINE_DOWN: f32 = 0.34;
/// The least of a cover worth showing at the foot of the screen.
const PEEK_LEAST: i32 = 60;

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
        context.fonts.paint(canvas, line, left, baseline, style);
        top += tall;
    }
    top
}

/// A line of text, its middle at the middle of `area`.
fn words(canvas: &mut Canvas, context: &mut Context, text: &str, style: Style, x: i32, area: Rect) {
    let baseline = area.y + area.h / 2 + (style.px * BASELINE_DOWN) as i32;
    context.fonts.label(canvas, text, style, x, baseline);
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
    draw_with_ui(canvas, context.fonts, |c, _| {
        c.round(theirs(area), radius, grey)
    });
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
    fn rows(&self, top: usize, metrics: &ScreenMetrics) -> usize {
        let room = metrics.screen.height - self.grid_top + self.slack;
        ui::scroll::shown(&self.heights, room, top)
    }

    /// The items on the screen, the first row being `top`.
    fn drawn(&self, top: usize, metrics: &ScreenMetrics) -> std::ops::Range<usize> {
        let from = (top * self.grid.columns).min(self.grid.items);
        let to = (from + self.rows(top, metrics) * self.grid.columns).min(self.grid.items);
        from..to
    }

    /// The row after those of the screen, if the tops of its covers fill the
    /// room left at the foot. They come after the items of `drawn`.
    fn peeked(&self, top: usize, metrics: &ScreenMetrics) -> std::ops::Range<usize> {
        let drawn = self.drawn(top, metrics);
        let below = self.cell(top, drawn.len(), metrics).y;
        let room = metrics.screen.height - below;
        if self.list || room < metrics.scale(PEEK_LEAST) {
            return drawn.end..drawn.end;
        }
        drawn.end..(drawn.end + self.grid.columns).min(self.grid.items)
    }

    /// Where the item in place `slot` of the screen is.
    fn cell(&self, top: usize, slot: usize, metrics: &ScreenMetrics) -> Rect {
        let columns = self.grid.columns;
        let above: i32 = self.heights.iter().skip(top).take(slot / columns).sum();
        if self.list {
            let width = metrics.screen.width - 2 * metrics.margin();
            let height = self.heights.get(top + slot).copied().unwrap_or(0);
            return Rect::new(metrics.margin(), self.grid_top + above, width, height);
        }
        let pad = rows::grid_pad(metrics);
        cell(
            metrics,
            (slot % columns) as i32,
            self.grid_top + above + pad,
        )
    }
}

impl LibraryScreen {
    fn shown(&self, context: &Context) -> Shown {
        let metrics = context.metrics;
        let library = &context.covers.library;
        let current = strip_book(library);
        let head = current.is_some() && !self.past_head;
        let chips_top = chips_top(&metrics, head);
        let list = context.shared.settings.library_view == LibraryView::List;
        let columns = if list {
            1
        } else {
            metrics.columns.max(1) as usize
        };
        let items = grid_items(library, current);
        let rows = items.len().div_ceil(columns);
        let grid_top = chips_top + metrics.scale(UNDER_CHIPS);
        // Rows of the list share the height; those of the grid keep their
        // distance, and the last needs no room under it.
        let (row, slack) = if list {
            let (_, row) = spread(&metrics, grid_top, rows::list_row(&metrics));
            (row, 0)
        } else {
            (rows::grid_row(&metrics), rows::grid_slack(&metrics))
        };
        let heights = vec![row; rows];
        let view = metrics.screen.height - metrics.scale(TOP + UNDER_CHIPS) + slack;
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
        match context.covers.library.items.get(item)? {
            Item::Book(index) => Some(*index as usize),
            Item::Folder { .. } | Item::Group { .. } => None,
        }
    }

    fn redraw(&mut self) -> ScreenRequest {
        ScreenRequest::Redraw(Refresh::Partial)
    }
}
