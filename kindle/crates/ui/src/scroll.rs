//! The one scroll bar of every long list: which rows a screenful holds, where a
//! tap on a triangle leads, and the bar with its two triangles.
//!
//! Lists move in whole rows, never past their ends. After a move the last low
//! row (or line of text) stays visible as the first one; high rows do not.

use crate::canvas::Rect;
use crate::screens::Block;
use crate::widgets::{Act, Kind, Node, ScreenSize};

/// The height of a triangle's touch area, the track's width, at least in
/// pixels, and the least length of the thumb.
const ARROW_HIGH: i32 = 100;
const TRACK_WIDE: i32 = 10;
const TRACK_LEAST_PIXELS: i32 = 3;
const THUMB_LEAST: i32 = 40;

/// How wide the strip at the screen's right edge is where a finger finds the
/// triangles, in the design's measure.
pub const REACH: i32 = 100;

/// A row no higher than this share of the view is kept across a move.
const LOW: i32 = 4;

/// The first row from which everything to the end fits.
pub fn last_top(heights: &[i32], view: i32) -> usize {
    let mut top = heights.len().saturating_sub(1);
    let mut sum = heights.last().copied().unwrap_or(0);
    while top > 0 && sum + heights[top - 1] <= view {
        top -= 1;
        sum += heights[top];
    }
    top
}

/// How many whole rows fit from `top` on.
pub fn shown(heights: &[i32], view: i32, top: usize) -> usize {
    let mut sum = 0;
    heights
        .iter()
        .skip(top)
        .take_while(|&&h| {
            sum += h;
            sum <= view
        })
        .count()
}

/// The first row after moving one screenful down.
pub fn down(heights: &[i32], view: i32, top: usize) -> usize {
    let count = shown(heights, view, top).max(1);
    let last = (top + count - 1).min(heights.len().saturating_sub(1));
    let keep = count > 1 && heights.get(last).is_some_and(|&h| h * LOW <= view);
    let next = if keep { last } else { last + 1 };
    next.min(last_top(heights, view)).max(top)
}

/// The first row after moving one screenful up.
pub fn up(heights: &[i32], view: i32, top: usize) -> usize {
    let top = top.min(heights.len().saturating_sub(1));
    if top == 0 {
        return 0;
    }
    // The row that becomes the last one shown.
    let keep = heights[top] * LOW <= view;
    let end = if keep { top } else { top - 1 };
    let mut first = end;
    let mut sum = heights[end];
    while first > 0 && sum + heights[first - 1] <= view {
        first -= 1;
        sum += heights[first];
    }
    first.min(top - 1)
}

/// Puts the whole rows from `top` into `body`, and the scroll bar beside them if
/// not all fit. `top` is pulled back if the list has grown shorter.
pub fn lay(
    screen_size: ScreenSize,
    body: Rect,
    blocks: Vec<Block>,
    top: &mut usize,
    into: &mut Vec<Node>,
) {
    let heights: Vec<i32> = blocks.iter().map(|b| b.height).collect();
    *top = (*top).min(last_top(&heights, body.h));
    let count = shown(&heights, body.h, *top);
    let mut y = body.y;
    for block in blocks.into_iter().skip(*top).take(count) {
        for mut node in block.nodes {
            node.area.y += y;
            into.push(node);
        }
        y += block.height;
    }
    let wide = screen_size.s(REACH);
    let column = Rect::new(screen_size.width - wide, body.y, wide, body.h);
    into.extend(nodes(screen_size, column, &heights, body.h, *top));
}

/// For a triangle that leads somewhere: the area a finger has for it, wider
/// than the margin it is drawn in, and the row it moves to. Such areas go
/// before whatever lies under them.
pub fn reach(screen_size: ScreenSize, node: &Node) -> Option<(Rect, usize)> {
    let Some(Act::Scroll { to }) = node.act else {
        return None;
    };
    let wide = screen_size.s(REACH);
    let left = screen_size.width - wide;
    Some((Rect::new(left, node.area.y, wide, node.area.h), to))
}

/// The triangles and the bar in `column`, a strip at the right edge as high as
/// the list; nothing if everything fits.
pub fn nodes(
    screen_size: ScreenSize,
    column: Rect,
    heights: &[i32],
    view: i32,
    top: usize,
) -> Vec<Node> {
    if heights.iter().sum::<i32>() <= view {
        return Vec::new();
    }
    let total = heights.len();
    let count = shown(heights, view, top);
    let side = screen_size.s(ARROW_HIGH).min(column.h / 2);
    let arrow = |up: bool, on: bool, to: usize| {
        let y = if up { column.y } else { column.bottom() - side };
        let area = Rect::new(column.x, y, column.w, side);
        let mut node = Node::new(area, Kind::Arrow { up, on });
        node.act = on.then_some(Act::Scroll { to });
        node
    };
    let wide = screen_size.s(TRACK_WIDE).max(TRACK_LEAST_PIXELS);
    let track = Rect::new(
        column.x + (column.w - wide) / 2,
        column.y + side,
        wide,
        column.h - 2 * side,
    );
    let mut nodes = vec![
        arrow(true, top > 0, up(heights, view, top)),
        arrow(false, top + count < total, down(heights, view, top)),
    ];
    if track.h >= screen_size.s(THUMB_LEAST) {
        let size = (track.h as usize * count / total) as i32;
        let size = size.clamp(screen_size.s(THUMB_LEAST).min(track.h), track.h);
        let last = last_top(heights, view).max(1);
        let start = (track.h - size) * top.min(last) as i32 / last as i32;
        let thumb = (start, start + size);
        nodes.push(Node::new(track, Kind::ScrollBar { thumb }));
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(heights: &[i32], view: i32) -> (Vec<usize>, Vec<usize>) {
        let mut tops = vec![0];
        let mut top = 0;
        while top + shown(heights, view, top) < heights.len() {
            top = down(heights, view, top);
            assert!(top > *tops.last().expect("one"), "stuck at {top}");
            tops.push(top);
        }
        let mut back = vec![top];
        while top > 0 {
            let next = up(heights, view, top);
            assert!(next < top);
            top = next;
            back.push(top);
        }
        (tops, back)
    }

    #[test]
    fn low_rows_overlap_by_one() {
        let (tops, back) = walk(&[100; 25], 1000);
        assert_eq!(tops, [0, 9, 15]);
        assert_eq!(back, [15, 6, 0]);
    }

    #[test]
    fn high_rows_do_not_overlap() {
        let (tops, back) = walk(&[400; 7], 1000);
        assert_eq!(tops, [0, 2, 4, 5]);
        assert_eq!(back, [5, 3, 1, 0]);
    }

    #[test]
    fn one_row_too_many() {
        let heights = [100; 11];
        assert_eq!(last_top(&heights, 1000), 1);
        assert_eq!(walk(&heights, 1000), (vec![0, 1], vec![1, 0]));
    }

    #[test]
    fn every_row_of_long_uneven_lists_is_reached() {
        let heights: Vec<i32> = (0..500).map(|i| 100 + i * 37 % 160).collect();
        for view in [300, 700, 1300] {
            let (tops, back) = walk(&heights, view);
            for list in [tops.clone(), back.into_iter().rev().collect()] {
                let mut seen = 0;
                for top in list {
                    assert!(top <= seen, "rows {seen}..{top} are skipped");
                    seen = top + shown(&heights, view, top);
                }
                assert_eq!(seen, heights.len());
            }
        }
    }

    #[test]
    fn a_shorter_list_has_nothing_past_its_end() {
        assert_eq!(last_top(&[100; 3], 1000), 0);
        assert_eq!(up(&[100; 3], 1000, 40), 0);
        assert!(
            nodes(
                ScreenSize::PW4,
                Rect::new(972, 0, 100, 1000),
                &[100; 3],
                1000,
                9
            )
            .is_empty()
        );
    }
}
