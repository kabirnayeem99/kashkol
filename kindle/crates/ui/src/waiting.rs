//! The bottom of the start, opening and closing screens: what is being done in
//! words, and a bar that moves by steps. The picture above is the screen's own.
//!
//! The app draws the nodes with a [`Retained`](crate::draw::Retained), which
//! redraws only what a step changes.

use crate::canvas::{Rect, WHITE};
use crate::parts::{PROGRESS_HIGH, progress_nodes};
use crate::size::{height, text};
use crate::widgets::{Kind, Node, ScreenSize};

/// Between the sides of the screen and the words.
const SIDE: i32 = 40;
/// The height of each of the two lines.
const LINE_HIGH: i32 = 44;
/// The bar is never thinner than this many of the screen's pixels.
const BAR_LEAST: i32 = 2;

/// Where the words and the bar lie, at the very bottom of the screen.
pub fn area(screen_size: ScreenSize) -> Rect {
    let tall = screen_size.s(height::BAND);
    Rect::new(0, screen_size.height - tall, screen_size.width, tall)
}

/// `line` says what is being done, `second` adds to it in grey, `done` is how
/// far along it is, 0 to 1000; none leaves the bar out.
pub fn bottom(screen_size: ScreenSize, line: &str, second: &str, done: Option<u16>) -> Vec<Node> {
    let all = area(screen_size);
    let s = |v| screen_size.s(v);
    let wide = screen_size.width - 2 * s(SIDE);
    let row = |y: i32| Rect::new(s(SIDE), all.y + y, wide, s(LINE_HIGH));
    let mut nodes = vec![
        Node::new(all, Kind::Fill(WHITE)),
        Node::new(
            row(0),
            Kind::Text {
                text: line.into(),
                px: text::NOTE,
                bold: false,
                centred: true,
                lines: 1,
            },
        ),
        Node::new(
            row(s(LINE_HIGH)),
            Kind::Note {
                text: second.into(),
                centred: true,
            },
        ),
    ];
    if let Some(done) = done {
        let tall = s(PROGRESS_HIGH).max(BAR_LEAST);
        let bar = Rect::new(0, screen_size.height - tall, screen_size.width, tall);
        nodes.extend(progress_nodes(bar, done));
    }
    nodes
}
