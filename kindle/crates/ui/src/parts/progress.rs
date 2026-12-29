//! A bar that shows how far something is.

use super::Build;
use crate::canvas::Rect;
use crate::size::grey;
use crate::widgets::{Kind, Node};

/// The design height of a progress bar.
pub const PROGRESS_HIGH: i32 = 8;
/// All of it done.
const WHOLE: i32 = 1000;

/// The track and the done part of a bar at `area`, `done` of 1000.
pub fn progress_nodes(area: Rect, done: u16) -> [Node; 2] {
    let wide = (area.w * i32::from(done).min(WHOLE) + WHOLE / 2) / WHOLE;
    let done = Rect::new(area.x, area.y, wide, area.h);
    [
        Node::new(area, Kind::Fill(grey::PALE)),
        Node::new(done, Kind::Fill(grey::BLACK)),
    ]
}

impl<T: Copy> Build<T> {
    /// A progress bar `w` wide: `b.progress(60, 700, 952, 420)` is 42 % done.
    pub fn progress(&mut self, x: i32, y: i32, w: i32, done: u16) {
        let area = self.area(x, y, w, PROGRESS_HIGH);
        self.nodes.extend(progress_nodes(area, done));
    }
}
