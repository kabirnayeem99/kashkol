//! The parts every screen is made of, so that each is built once: title bar,
//! tabs, section heading, list row, buttons, segments and chips, dialog, sheet,
//! progress bar, figures and the empty state. All places are in design pixels of
//! 300 ppi, with the sizes of [`crate::size`].
//!
//! A screen makes a [`Build`] with its own type of tap, calls the parts and
//! draws the nodes with a [`Retained`](crate::draw::Retained). The taps say
//! what a touch at each place means.
//!
//! ```ignore
//! let mut b = Build::page(screen);
//! b.title_bar("Reading statistics", Lead::Back(Tap::Back));
//! b.tabs(&[("Overview", None), ("Time", None)], 0, size::height::TITLE_BAR, Tap::Tab);
//! ```

mod choices;
mod dialog;
mod progress;
mod signs;
mod tabs;
mod title;
mod words;

pub use dialog::{Arrange, Choice, DialogLayout, dialog};
pub use progress::{PROGRESS_HIGH, progress_nodes};
pub use signs::sign;
pub use title::{Lead, TitleButton, title_nodes};

use crate::canvas::{BLACK, Rect, WHITE};
use crate::icons::Icon;
use crate::size::{self, grey};
use crate::widgets::{Kind, Node, Row, ScreenSize};

/// Which corners of a [`Build::rounded`] box stay square.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flat {
    Nothing,
    Bottom,
    Left,
    Right,
    Sides,
}

/// The nodes of a screen and what a tap on each does, laid out in design pixels
/// from `top`.
pub struct Build<T> {
    pub screen: ScreenSize,
    /// Where the design's zero is, in the screen's pixels.
    pub top: i32,
    pub nodes: Vec<Node>,
    pub taps: Vec<(Rect, T)>,
}

impl<T: Copy> Build<T> {
    pub fn new(screen: ScreenSize, top: i32) -> Build<T> {
        Build {
            screen,
            top,
            nodes: Vec::new(),
            taps: Vec::new(),
        }
    }

    /// A whole screen, white.
    pub fn page(screen: ScreenSize) -> Build<T> {
        let mut b = Build::new(screen, 0);
        let whole = Rect::new(0, 0, screen.width, screen.height);
        b.nodes.push(Node::new(whole, Kind::Fill(WHITE)));
        b
    }

    /// A sheet of `height` at the foot of the screen, white, with a line along
    /// its top. Places are counted from that line.
    pub fn sheet(screen: ScreenSize, height: i32) -> Build<T> {
        let top = screen.height - screen.s(height);
        let mut b = Build::new(screen, top);
        let white = Rect::new(0, top, screen.width, screen.height - top);
        b.nodes.push(Node::new(white, Kind::Fill(WHITE)));
        b.fill(0, 0, size::PAGE, size::line::RULE, BLACK);
        b
    }

    pub fn area(&self, x: i32, y: i32, w: i32, h: i32) -> Rect {
        let s = |v| self.screen.s(v);
        Rect::new(s(x), self.top + s(y), s(w), s(h))
    }

    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, grey: u8) {
        let area = self.area(x, y, w, h);
        self.nodes.push(Node::new(area, Kind::Fill(grey)));
    }

    /// A box of one grey with rounded corners, all but those of the sides
    /// named by `flat`. A bar's foot is flat on its base line, and its radius
    /// no more than its height or half its width.
    pub fn rounded(
        &mut self,
        (x, y, w, h): (i32, i32, i32, i32),
        radius: i32,
        ink: u8,
        flat: Flat,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let (most_wide, most_high) = match flat {
            Flat::Nothing => (w / 2, h / 2),
            Flat::Bottom => (w / 2, h),
            Flat::Left | Flat::Right => (w, h / 2),
            Flat::Sides => (0, 0),
        };
        let r = radius.min(most_wide).min(most_high);
        if r <= 0 {
            self.fill(x, y, w, h, ink);
            return;
        }
        // A bar is drawn longer, so that a low one keeps its whole radius.
        let area = match flat {
            Flat::Bottom => self.area(x, y, w, h + r),
            _ => self.area(x, y, w, h),
        };
        // A border as wide as the box fills it.
        let kind = Kind::Box {
            radius: self.screen.s(r),
            border: area.w.max(area.h),
            ink,
        };
        self.nodes.push(Node::new(area, kind));
        match flat {
            // What is below the base line is made paper again.
            Flat::Bottom => self.fill(x, y + h, w, r, grey::WHITE),
            // A side that joins another box gets its corners back.
            Flat::Left => {
                self.fill(x, y, r, r, ink);
                self.fill(x, y + h - r, r, r, ink);
            }
            Flat::Right => {
                self.fill(x + w - r, y, r, r, ink);
                self.fill(x + w - r, y + h - r, r, r, ink);
            }
            Flat::Nothing | Flat::Sides => {}
        }
    }

    /// One line of words in the box `area`.
    pub fn text(
        &mut self,
        text: &str,
        area: (i32, i32, i32, i32),
        px: i32,
        bold: bool,
        centred: bool,
    ) {
        let area = self.area(area.0, area.1, area.2, area.3);
        let kind = Kind::Text {
            text: text.into(),
            px,
            bold,
            centred,
            lines: 1,
        };
        self.nodes.push(Node::new(area, kind));
    }

    /// Explaining words in dark grey, over as many as three lines.
    pub fn note(&mut self, words: &str, (x, y, w, h): (i32, i32, i32, i32), centred: bool) {
        if words.is_empty() {
            return;
        }
        let kind = Kind::Note {
            text: words.into(),
            centred,
        };
        let area = self.area(x, y, w, h);
        self.nodes.push(Node::new(area, kind));
    }

    /// Puts `picture` before the words of what was added last: a button, a
    /// line of text or a segment. An icon alone is [`Build::icon_button`].
    pub fn with_icon(&mut self, picture: Icon) {
        if let Some(node) = self.nodes.last_mut() {
            node.icon = Some(picture);
        }
    }

    /// A button `TOUCH` high at `(x, y, w)`, filled for the main action.
    pub fn button(&mut self, label: &str, filled: bool, at: (i32, i32, i32), tap: T) {
        let area = self.area(at.0, at.1, at.2, size::height::TOUCH);
        let kind = Kind::Button {
            label: label.into(),
            filled,
            icon: None,
        };
        self.nodes.push(Node::new(area, kind));
        self.taps.push((area, tap));
    }

    /// A row anywhere. Screens mostly want [`Build::list_row`].
    pub fn row(&mut self, mut row: Row, y: i32, x: i32, w: i32, tap: T) {
        row.one_line = true;
        let area = self.area(x, y, w, size::height::ROW);
        self.nodes.push(Node::new(area, Kind::Row(row)));
        self.taps.push((area, tap));
    }

    /// A row of a list between the margins, `ROW` high, one line of title.
    pub fn list_row(&mut self, mut row: Row, y: i32, tap: Option<T>) {
        row.one_line = true;
        let area = self.area(size::MARGIN, y, size::INSIDE, size::height::ROW);
        self.nodes.push(Node::new(area, Kind::Row(row)));
        self.taps.extend(tap.map(|tap| (area, tap)));
    }
}

#[cfg(test)]
mod tests;
