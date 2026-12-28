//! What the library puts on and around covers: how far a book is, and the
//! sheets behind a folder.
//!
//! A screen that draws its covers itself calls [`draw`] and [`folder`] after
//! them; one made of nodes has [`Kind::CoverBadge`](crate::widgets::Kind) and
//! [`Kind::Stack`](crate::widgets::Kind) with the cover's area.

use crate::canvas::{BLACK, Canvas, PALE, Rect, WHITE};
use crate::icons;
use crate::widgets::ScreenSize;

/// How far a book is. A new one has no badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverBadge {
    /// Started: a slim bar, 0 to 1000.
    Read(u16),
    /// A check mark in the corner.
    Finished,
}

/// Draws `badge` over the picture of a cover that lies in `cover`.
pub fn draw(canvas: &mut Canvas, screen_size: ScreenSize, cover: Rect, badge: CoverBadge) {
    let s = |v| screen_size.s(v);
    let inset = s(11);
    match badge {
        CoverBadge::Finished => {
            let radius = s(23);
            let cx = cover.right() - inset - radius;
            let cy = cover.bottom() - inset - radius;
            canvas.disc(cx, cy, radius, WHITE);
            canvas.disc(cx, cy, radius - s(3).max(1), BLACK);
            let at = |x: i32, y: i32| ((cx + s(x)) as f32, (cy + s(y)) as f32);
            let tick = [at(-10, 1), at(-3, 8), at(10, -7)];
            icons::Painter::default().line_in(canvas, &tick, s(5) as f32, WHITE);
        }
        CoverBadge::Read(permille) => {
            let (edge, tall) = (s(3).max(1), s(8).max(2));
            let outer = Rect::new(
                cover.x + inset,
                cover.bottom() - inset - tall - 2 * edge,
                cover.w - 2 * inset,
                tall + 2 * edge,
            );
            canvas.fill(outer, WHITE);
            let bar = outer.inset(edge);
            canvas.fill(bar, PALE);
            // A book just started still shows that it was.
            let done = (bar.w * i32::from(permille.min(1000)) + 500) / 1000;
            let done = done.max(s(6)).min(bar.w);
            canvas.fill(Rect::new(bar.x, bar.y, done, bar.h), BLACK);
        }
    }
}

/// The front sheet of a folder that takes `area`: its covers or name go inside.
pub fn front(screen_size: ScreenSize, area: Rect) -> Rect {
    let off = screen_size.s(14);
    Rect::new(area.x, area.y + off, area.w - off, area.h - off)
}

/// The two sheets of a folder. The front one is filled white, so draw what it
/// holds afterwards, inside [`front`].
pub fn folder(canvas: &mut Canvas, screen_size: ScreenSize, area: Rect) {
    let off = screen_size.s(14);
    let (radius, border) = (screen_size.s(10), screen_size.s(4).max(1));
    let back = Rect::new(area.x + off, area.y, area.w - off, area.h - off);
    canvas.round_frame(back, radius, border, BLACK);
    let front = front(screen_size, area);
    canvas.round(front, radius, WHITE);
    canvas.round_frame(front, radius, border, BLACK);
}
