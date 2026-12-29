//! Segments, chips, icon buttons and a pair of buttons: what is chosen from.

use super::Build;
use crate::icons::Icon;
use crate::size::{self, height, space};
use crate::text::{Fonts, Style, Weight};
use crate::widgets::{Kind, Node, ScreenSize};

/// A chip's height with the room round it, its least width, and the words' room.
const CHIP_HIGH: i32 = 104;
const CHIP_LEAST: i32 = 92;
const CHIP_PAD: i32 = 34;
/// Between two buttons side by side.
const PAIR_GAP: i32 = 30;

impl<T: Copy> Build<T> {
    /// Segments `each` wide, `TOUCH` high; give them taps with
    /// [`Build::choose`].
    pub fn segments(&mut self, labels: &[&str], chosen: Option<usize>, x: i32, y: i32, each: i32) {
        for (i, label) in labels.iter().enumerate() {
            let area = self.area(x + each * i as i32, y, each, height::TOUCH);
            self.segment(
                label,
                chosen == Some(i),
                (i == 0, i + 1 == labels.len()),
                area,
            );
        }
    }

    /// Taps for the segments just added.
    pub fn choose(&mut self, count: usize, tap: impl Fn(usize) -> T) {
        let from = self.nodes.len() - count;
        for (i, node) in self.nodes[from..].iter().enumerate() {
            self.taps.push((node.area, tap(i)));
        }
    }

    /// Segments of their own widths, `high` high in the middle of a row `row`
    /// high, whose whole height takes the tap:
    /// `b.choices((368, y), (112, 76), &[("On", 322), ("Off", 322)], Some(0), tap)`.
    pub fn choices(
        &mut self,
        (x, y): (i32, i32),
        (row, high): (i32, i32),
        each: &[(&str, i32)],
        chosen: Option<usize>,
        tap: impl Fn(usize) -> T,
    ) {
        let mut x = x;
        for (i, &(label, wide)) in each.iter().enumerate() {
            let area = self.area(x, y + (row - high) / 2 + 1, wide, high);
            self.segment(
                label,
                chosen == Some(i),
                (i == 0, i + 1 == each.len()),
                area,
            );
            self.taps.push((self.area(x, y, wide, row), tap(i)));
            x += wide;
        }
    }

    fn segment(
        &mut self,
        label: &str,
        selected: bool,
        ends: (bool, bool),
        area: crate::canvas::Rect,
    ) {
        let kind = Kind::Segment {
            label: label.into(),
            selected,
            first: ends.0,
            last: ends.1,
        };
        self.nodes.push(Node::new(area, kind));
    }

    /// Chips in lines `width` wide from `(x, y)`, the chosen one filled. Says
    /// how high they all are: `b.chips(fonts, &names, Some(0), (60, y), 952, tap)`.
    pub fn chips(
        &mut self,
        fonts: &mut Fonts,
        labels: &[&str],
        chosen: Option<usize>,
        (x, y): (i32, i32),
        width: i32,
        tap: impl Fn(usize) -> T,
    ) -> i32 {
        let (mut left, mut top) = (x, y);
        for (i, label) in labels.iter().enumerate() {
            let on = chosen == Some(i);
            let mut style: Style = self.screen.text(size::text::CHIP);
            if on {
                style.weight = Weight::Bold;
            }
            let words = fonts.single(label, style).width.ceil() as i32;
            // Back to the design's pixels.
            let words = words * ScreenSize::PW4.dpi / self.screen.dpi.max(1);
            let wide = (words + CHIP_PAD).max(CHIP_LEAST).min(width);
            if left + wide > x + width {
                (left, top) = (x, top + CHIP_HIGH);
            }
            let area = self.area(left, top, wide, CHIP_HIGH);
            let kind = if on {
                Kind::Chosen((*label).into())
            } else {
                Kind::Chip((*label).into())
            };
            self.nodes.push(Node::new(area, kind));
            self.taps.push((area, tap(i)));
            left += wide + space::S;
        }
        if labels.is_empty() {
            0
        } else {
            top + CHIP_HIGH - y
        }
    }

    /// An icon that is tapped, in a box `(x, y, w, h)`, `side` large: a stepper's
    /// minus or plus, or an arrow. Only for signs everybody knows (back, close,
    /// search, settings, Wi-Fi, arrows, more, minus and plus). Its accessible
    /// name is the sign's, so that `b.icon_button(PREVP, at, side, tap)` is
    /// "Previous".
    pub fn icon_button(
        &mut self,
        picture: Icon,
        (x, y, w, h): (i32, i32, i32, i32),
        side: i32,
        tap: T,
    ) {
        let area = self.area(x, y, w, h);
        let kind = Kind::Icon(picture, self.screen.s(side));
        self.nodes.push(Node::new(area, kind));
        self.taps.push((area, tap));
    }

    /// An icon that only shows, `side` large in its own box.
    pub fn picture(&mut self, picture: Icon, x: i32, y: i32, side: i32) {
        let area = self.area(x, y, side, side);
        let kind = Kind::Icon(picture, self.screen.s(side));
        self.nodes.push(Node::new(area, kind));
    }

    /// Two buttons side by side between the margins: `(label, filled, tap)`.
    pub fn button_pair(&mut self, y: i32, pair: [(&str, bool, T); 2]) {
        let wide = (size::INSIDE - PAIR_GAP) / 2;
        for (i, (label, filled, tap)) in pair.into_iter().enumerate() {
            let x = size::MARGIN + (wide + PAIR_GAP) * i as i32;
            self.button(label, filled, (x, y, wide), tap);
        }
    }

    /// Icons before the words of what was added last, one each: the two of a
    /// [`Build::button_pair`], or segments.
    pub fn last_icons(&mut self, pictures: &[Icon]) {
        let from = self.nodes.len().saturating_sub(pictures.len());
        for (node, picture) in self.nodes[from..].iter_mut().zip(pictures) {
            node.icon = Some(*picture);
        }
    }
}
