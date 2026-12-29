//! Where the parts of the library go: the header, the chips, the strip and
//! the cells.

use ui::badges;
use ui::size;
use ui::widgets::ScreenSize;

use super::theirs;
use crate::canvas::Rect;
use crate::layout::ScreenMetrics;
use crate::screens::rows;

/// Where what is under the search box starts.
pub(super) const TOP: i32 = 192;
/// The row of subjects and the order.
pub(super) const CHIPS: i32 = 136;
/// From the top of the chips to the books.
pub(super) const UNDER_CHIPS: i32 = 124;
/// What the strip of the book being read adds above the chips.
const STRIP: i32 = 236;
/// The header's row under the status line.
const HEADER_DOWN: i32 = 86;
/// From the dots to the screen's edge and to the search box, and how far left
/// of them a folder's glass stands.
const DOTS_FROM_RIGHT: i32 = 12;
const SEARCH_TO_DOTS: i32 = 14;
const GLASS_TO_DOTS: i32 = 120;
/// The two buttons of the page without books: each its width and top.
const NONE_BUTTONS: [(i32, i32); 2] = [(300, 718), (480, 822)];
const NONE_BUTTON_HIGH: i32 = 80;
/// The strip of the book being read, its button and its cover.
const STRIP_DOWN: i32 = 230;
const STRIP_HIGH: i32 = 186;
const GO_WIDE: i32 = 190;
const GO_HIGH: i32 = 80;
const STRIP_COVER_WIDE: i32 = 124;
/// Between the strip's cover, lines and button.
const STRIP_GAP: i32 = 28;
/// Above the author's line, above the line of progress and its height.
const UNDER_GAP: i32 = 4;
const PROGRESS_GAP: i32 = 6;
const PROGRESS_LINE: i32 = 36;
/// The shadow of a cover in the grid.
const SHADOW_DROP: i32 = 10;
/// The small covers on a folder: between them and round the four.
const STACK_GAP: i32 = 8;
const STACK_ROOM: i32 = 32;
/// A cover is half as high again as it is wide.
const COVER_HIGH_TO_WIDE: (i32, i32) = (3, 2);
/// The line under a cover: its room to the next one, its place and height.
const TITLE_APART: i32 = 8;
const TITLE_DOWN: i32 = 16;
const TITLE_HIGH: i32 = 40;

/// The three dots.
pub fn menu_area(metrics: &ScreenMetrics) -> Rect {
    let s = |v| metrics.scale(v);
    let side = s(size::height::TOUCH);
    let from_right = s(DOTS_FROM_RIGHT + size::height::TOUCH);
    Rect::new(
        metrics.screen.width - from_right,
        s(HEADER_DOWN),
        side,
        side,
    )
}

pub(super) fn search_area(metrics: &ScreenMetrics) -> Rect {
    let s = |v| metrics.scale(v);
    let right = menu_area(metrics).x - s(SEARCH_TO_DOTS);
    let left = s(size::MARGIN);
    let high = s(size::height::TOUCH);
    Rect::new(left, s(HEADER_DOWN), right - left, high)
}

/// The glass in a folder's header.
pub(super) fn folder_search(metrics: &ScreenMetrics) -> Rect {
    let menu = menu_area(metrics);
    Rect::new(
        menu.x - metrics.scale(GLASS_TO_DOTS),
        menu.y,
        menu.w,
        menu.h,
    )
}

/// The two ways to a first book: "Get books" and "Connect to computer".
pub fn none_buttons(metrics: &ScreenMetrics) -> [Rect; 2] {
    let s = |v| metrics.scale(v);
    NONE_BUTTONS.map(|(wide, top)| {
        let (w, high) = (s(wide), s(NONE_BUTTON_HIGH));
        Rect::new((metrics.screen.width - w) / 2, s(top), w, high)
    })
}

/// Where the chips are with nothing scrolled: under the strip of the book
/// being read, if there is one.
pub(super) fn chips_top(metrics: &ScreenMetrics, head: bool) -> i32 {
    metrics.scale(TOP + if head { STRIP } else { 0 })
}

/// Where the cover in place `slot` goes, without the book being read above the
/// grid and with no folders in it.
pub fn cover_area(metrics: &ScreenMetrics, slot: usize) -> Rect {
    let (column, row) = (slot as i32 % metrics.columns, slot as i32 / metrics.columns);
    let top = metrics.scale(TOP + UNDER_CHIPS) + rows::grid_pad(metrics);
    cell(metrics, column, top + row * rows::grid_row(metrics))
}

/// How many rows of at least `least` go under `top`, and the height each has
/// when they share what is left.
pub(super) fn spread(metrics: &ScreenMetrics, top: i32, least: i32) -> (i32, i32) {
    let room = metrics.screen.height - top;
    let rows = (room / least).max(1);
    (rows, room / rows)
}

pub(super) fn cell(metrics: &ScreenMetrics, column: i32, top: i32) -> Rect {
    let (width, height) = metrics.grid_cover();
    // The last column's shadow ends at the margin.
    let shadow = metrics.scale(SHADOW_DROP);
    let room = metrics.screen.width - 2 * metrics.margin() - shadow;
    let gap = (room - metrics.columns * width) / (metrics.columns - 1).max(1);
    Rect::new(
        metrics.margin() + column * (width + gap),
        top,
        width,
        height,
    )
}

/// The strip of the book being read: a tap anywhere on it goes on reading.
pub fn strip_area(metrics: &ScreenMetrics) -> Rect {
    let width = metrics.screen.width - 2 * metrics.margin();
    Rect::new(
        metrics.margin(),
        metrics.scale(STRIP_DOWN),
        width,
        metrics.scale(STRIP_HIGH),
    )
}

/// The button at its right.
pub(super) fn strip_button(metrics: &ScreenMetrics) -> Rect {
    let strip = strip_area(metrics);
    let (width, height) = (metrics.scale(GO_WIDE), metrics.scale(GO_HIGH));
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
pub(super) fn strip_lines(
    metrics: &ScreenMetrics,
    tall: i32,
    under: Option<i32>,
    titles: usize,
) -> Vec<Rect> {
    let s = |v| metrics.scale(v);
    let (strip, cover) = (strip_area(metrics), strip_cover(metrics));
    let x = cover.x + cover.w + s(STRIP_GAP);
    let width = strip_button(metrics).x - s(STRIP_GAP) - x;
    let foot = s(PROGRESS_GAP) + s(PROGRESS_LINE);
    let rest = under.map_or(0, |u| s(UNDER_GAP) + s(u)) + foot;
    let titles = titles.min(((strip.h - rest) / s(tall)).max(1) as usize);
    let height = titles as i32 * s(tall) + rest;
    let mut y = strip.y + (strip.h - height) / 2;
    let mut line = |gap: i32, height: i32| {
        let area = Rect::new(x, y + gap, width, height);
        y += gap + height;
        area
    };
    let mut lines: Vec<Rect> = (0..titles).map(|_| line(0, s(tall))).collect();
    lines.extend(under.map(|u| line(s(UNDER_GAP), s(u))));
    lines.push(line(s(PROGRESS_GAP), s(PROGRESS_LINE)));
    lines
}

/// Its cover.
pub fn strip_cover(metrics: &ScreenMetrics) -> Rect {
    let strip = strip_area(metrics);
    Rect::new(strip.x, strip.y, metrics.scale(STRIP_COVER_WIDE), strip.h)
}

pub(super) fn cover_size(area: Rect) -> (usize, usize) {
    (area.w as usize, area.h as usize)
}

/// The places that keep covers, each at its own size.
const COVER_SIZES: usize = 5;

/// Every size at which a screen has a cover kept: the grid, the book being
/// read, the details and a folder's small ones.
pub(crate) fn cover_sizes(metrics: &ScreenMetrics) -> [(usize, usize); COVER_SIZES] {
    let grid = cell(metrics, 0, 0);
    [
        cover_size(grid),
        cover_size(strip_cover(metrics)),
        cover_size(crate::screens::details::cover_area(metrics)),
        cover_size(stacked(metrics, grid, 0, 1)),
        rows::list_cover_size(metrics),
    ]
}

pub(super) fn screen_size(metrics: &ScreenMetrics) -> ScreenSize {
    ScreenSize::new(
        metrics.screen.width,
        metrics.screen.height,
        metrics.screen.dpi,
    )
}

/// Where the small cover `at` of a folder's four goes.
pub(super) fn stacked(metrics: &ScreenMetrics, area: Rect, at: usize, of: usize) -> Rect {
    let front = badges::front(screen_size(metrics), theirs(area));
    let (gap, room) = (metrics.scale(STACK_GAP), metrics.scale(STACK_ROOM));
    let (high, wide) = COVER_HIGH_TO_WIDE;
    let width = ((front.w - room) / wide).min((front.h - room) / high) & !1;
    let height = width * high / wide;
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

/// The line under a cover: as wide as the column and its gap allow, centred
/// on the cover with its shadow.
pub(super) fn title_line(metrics: &ScreenMetrics, area: Rect) -> Rect {
    let next = cell(metrics, 1, 0).x - cell(metrics, 0, 0).x;
    let width = next - metrics.scale(TITLE_APART);
    Rect::new(
        area.x + (area.w + metrics.scale(SHADOW_DROP) - width) / 2,
        area.y + area.h + metrics.scale(TITLE_DOWN),
        width,
        metrics.scale(TITLE_HIGH),
    )
}

#[cfg(test)]
mod strip_tests {
    use super::*;
    use crate::layout::ScreenShape;

    #[test]
    fn the_lines_stay_in_the_strip_and_apart() {
        let metrics = ScreenMetrics::compute(ScreenShape::PW4);
        let (strip, button) = (strip_area(&metrics), strip_button(&metrics));
        // A line of each script, for the title and for the author.
        for tall in [46, 48, 64] {
            for under in [None, Some(40), Some(52)] {
                for titles in [1, 2] {
                    let lines = strip_lines(&metrics, tall, under, titles);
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
