//! What the library puts on and around covers: how far a book is, and the
//! sheets behind a folder.
//!
//! A screen that draws its covers itself calls [`draw`] and [`folder`] after
//! them; one made of nodes has [`Kind::CoverBadge`](crate::widgets::Kind) and
//! [`Kind::Stack`](crate::widgets::Kind) with the cover's area.

use crate::canvas::{BLACK, Canvas, PALE, Rect, WHITE};
use crate::icons;
use crate::size::line;
use crate::widgets::ScreenSize;

/// How far a book is. A new one has no badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverBadge {
    /// Started: a slim bar, 0 to 1000.
    Read(u16),
    /// A check mark in the corner.
    Finished,
}

/// From the cover's edges to its badge.
const INSET: i32 = 11;
/// The round badge of a finished book, its white rim and the tick on it.
const ROUND: i32 = 23;
const RIM: i32 = 3;
const TICK: [(i32, i32); 3] = [(-10, 1), (-3, 8), (10, -7)];
const TICK_WIDE: i32 = 5;
/// The bar of a started book: its white edge, its height and the least read
/// part, so that a book just started still shows that it was.
const BAR_EDGE: i32 = 3;
const BAR_HIGH: i32 = 8;
const LEAST_READ: i32 = 6;
/// The thinnest a bar stays readable at, in pixels.
const BAR_LEAST_PIXELS: i32 = 2;
/// All of a book.
const WHOLE: i32 = 1000;
/// The front sheet of a folder stands this far from the back one, with these
/// corners.
const SHEET_OFF: i32 = 14;
const SHEET_CORNER: i32 = 10;

/// Draws `badge` over the picture of a cover that lies in `cover`.
pub fn draw(canvas: &mut Canvas, screen_size: ScreenSize, cover: Rect, badge: CoverBadge) {
    let s = |v| screen_size.s(v);
    let inset = s(INSET);
    match badge {
        CoverBadge::Finished => {
            let radius = s(ROUND);
            let cx = cover.right() - inset - radius;
            let cy = cover.bottom() - inset - radius;
            canvas.disc(cx, cy, radius, WHITE);
            canvas.disc(cx, cy, radius - s(RIM).max(1), BLACK);
            let at = |x: i32, y: i32| ((cx + s(x)) as f32, (cy + s(y)) as f32);
            let tick = TICK.map(|(x, y)| at(x, y));
            icons::Painter::default().line_in(canvas, &tick, s(TICK_WIDE) as f32, WHITE);
        }
        CoverBadge::Read(permille) => {
            let edge = s(BAR_EDGE).max(1);
            let tall = s(BAR_HIGH).max(BAR_LEAST_PIXELS);
            let outer = Rect::new(
                cover.x + inset,
                cover.bottom() - inset - tall - 2 * edge,
                cover.w - 2 * inset,
                tall + 2 * edge,
            );
            canvas.fill(outer, WHITE);
            let bar = outer.inset(edge);
            canvas.fill(bar, PALE);
            let permille = i32::from(permille).min(WHOLE);
            let done = (bar.w * permille + WHOLE / 2) / WHOLE;
            let done = done.max(s(LEAST_READ)).min(bar.w);
            canvas.fill(Rect::new(bar.x, bar.y, done, bar.h), BLACK);
        }
    }
}

/// The front sheet of a folder that takes `area`: its covers or name go inside.
pub fn front(screen_size: ScreenSize, area: Rect) -> Rect {
    let off = screen_size.s(SHEET_OFF);
    Rect::new(area.x, area.y + off, area.w - off, area.h - off)
}

/// The two sheets of a folder. The front one is filled white, so draw what it
/// holds afterwards, inside [`front`].
pub fn folder(canvas: &mut Canvas, screen_size: ScreenSize, area: Rect) {
    let off = screen_size.s(SHEET_OFF);
    let radius = screen_size.s(SHEET_CORNER);
    let border = screen_size.s(line::RULE).max(1);
    let back = Rect::new(area.x + off, area.y, area.w - off, area.h - off);
    canvas.round_frame(back, radius, border, BLACK);
    let front = front(screen_size, area);
    canvas.round(front, radius, WHITE);
    canvas.round_frame(front, radius, border, BLACK);
}
