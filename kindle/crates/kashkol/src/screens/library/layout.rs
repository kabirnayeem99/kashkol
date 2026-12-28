//! Where the parts of the library go: the header, the chips, the strip and
//! the cells.

use ui::marks;
use ui::widgets::Look;

use super::theirs;
use crate::canvas::Rect;
use crate::layout::Layout;
use crate::screens::rows;

/// Where what is under the search box starts.
pub(super) const TOP: i32 = 192;
/// The row of categories and the order.
pub(super) const CHIPS: i32 = 136;
/// From the top of the chips to the books.
pub(super) const UNDER_CHIPS: i32 = 124;
/// What the strip of the book being read adds above the chips.
const STRIP: i32 = 236;

/// The three dots.
pub fn menu_area(layout: &Layout) -> Rect {
    let s = |v| layout.scale(v);
    Rect::new(layout.key.width - s(12 + 106), s(86), s(106), s(106))
}

pub(super) fn search_area(layout: &Layout) -> Rect {
    let s = |v| layout.scale(v);
    let right = menu_area(layout).x - s(14);
    Rect::new(s(60), s(86), right - s(60), s(106))
}

/// The glass in a folder's header.
pub(super) fn folder_search(layout: &Layout) -> Rect {
    let menu = menu_area(layout);
    Rect::new(menu.x - layout.scale(120), menu.y, menu.w, menu.h)
}

/// The two ways to a first book: "Get books" and "Connect to computer".
pub fn none_buttons(layout: &Layout) -> [Rect; 2] {
    let s = |v| layout.scale(v);
    [(s(300), s(718)), (s(480), s(822))]
        .map(|(w, y)| Rect::new((layout.key.width - w) / 2, y, w, s(80)))
}

/// Where the chips are with nothing scrolled: under the strip of the book
/// being read, if there is one.
pub(super) fn chips_top(layout: &Layout, head: bool) -> i32 {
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
pub(super) fn spread(layout: &Layout, top: i32, least: i32) -> (i32, i32) {
    let room = layout.key.height - top;
    let rows = (room / least).max(1);
    (rows, room / rows)
}

pub(super) fn cell(layout: &Layout, column: i32, top: i32) -> Rect {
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
pub(super) fn strip_button(layout: &Layout) -> Rect {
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
pub(super) fn strip_lines(
    layout: &Layout,
    tall: i32,
    under: Option<i32>,
    titles: usize,
) -> Vec<Rect> {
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

pub(super) fn cover_size(area: Rect) -> (usize, usize) {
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

pub(super) fn look(layout: &Layout) -> Look {
    Look::new(layout.key.width, layout.key.height, layout.key.dpi)
}

/// Where the small cover `at` of a folder's four goes.
pub(super) fn stacked(layout: &Layout, area: Rect, at: usize, of: usize) -> Rect {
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

/// The line under a cover: as wide as the column and its gap allow, centred
/// on the cover with its shadow.
pub(super) fn title_line(layout: &Layout, area: Rect) -> Rect {
    let next = cell(layout, 1, 0).x - cell(layout, 0, 0).x;
    let width = next - layout.scale(8);
    Rect::new(
        area.x + (area.w + layout.scale(10) - width) / 2,
        area.y + area.h + layout.scale(16),
        width,
        layout.scale(40),
    )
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
