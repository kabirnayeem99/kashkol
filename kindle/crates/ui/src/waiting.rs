//! The bottom of the start, opening and closing screens: what is being done in
//! words, and a bar that moves by steps. The picture above is the screen's own.
//!
//! The app draws the nodes with a [`Retained`](crate::draw::Retained), which
//! redraws only what a step changes.

use crate::canvas::{BLACK, PALE, Rect, WHITE};
use crate::widgets::{Kind, Node, ScreenSize};

/// Where the words and the bar lie, at the very bottom of the screen.
pub fn area(screen_size: ScreenSize) -> Rect {
    let tall = screen_size.s(116);
    Rect::new(0, screen_size.height - tall, screen_size.width, tall)
}

/// `line` says what is being done, `second` adds to it in grey, `done` is how
/// far along it is, 0 to 1000; none leaves the bar out.
pub fn bottom(screen_size: ScreenSize, line: &str, second: &str, done: Option<u16>) -> Vec<Node> {
    let all = area(screen_size);
    let s = |v| screen_size.s(v);
    let row = |y: i32| Rect::new(s(40), all.y + y, screen_size.width - s(80), s(44));
    let mut nodes = vec![
        Node::new(all, Kind::Fill(WHITE)),
        Node::new(
            row(0),
            Kind::Text {
                text: line.into(),
                px: 32,
                bold: false,
                centred: true,
                lines: 1,
            },
        ),
        Node::new(
            row(s(44)),
            Kind::Note {
                text: second.into(),
                centred: true,
            },
        ),
    ];
    if let Some(done) = done {
        let tall = s(8).max(2);
        let bar = Rect::new(0, screen_size.height - tall, screen_size.width, tall);
        let wide = (bar.w * i32::from(done.min(1000)) + 500) / 1000;
        nodes.push(Node::new(bar, Kind::Fill(PALE)));
        nodes.push(Node::new(
            Rect::new(0, bar.y, wide, tall),
            Kind::Fill(BLACK),
        ));
    }
    nodes
}
