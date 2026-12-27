//! For screens that lay out their own `ui` nodes: the Aa sheet and the
//! statistics.

use ui::canvas::{Rect as Area, WHITE};
use ui::data::{Data, Key, Value};
use ui::widgets::{Kind, Look, Node, Row};

use crate::canvas::Canvas;
use crate::canvas::Rect;
use crate::screens::Shared;
use ui::draw::{Refresh, Retained};

/// Which corners of a [`Build::rounded`] box stay square.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flat {
    Nothing,
    Bottom,
    Left,
    Right,
    Sides,
}

/// Such screens draw no pictures and read no keys.
pub(super) struct NoData;

impl Data for NoData {
    fn get(&self, _: Key) -> Value<'_> {
        Value::None
    }

    fn set(&mut self, _: Key, _: Value<'_>) {}
}

/// The nodes of a screen and what a tap on each does, laid out in pixels for
/// 300 ppi from `top`.
pub(super) struct Build<T> {
    pub(super) look: Look,
    pub(super) top: i32,
    pub(super) nodes: Vec<Node>,
    pub(super) taps: Vec<(Area, T)>,
}

impl<T: Copy> Build<T> {
    pub(super) fn new(look: Look, top: i32) -> Build<T> {
        Build {
            look,
            top,
            nodes: Vec::new(),
            taps: Vec::new(),
        }
    }

    pub(super) fn area(&self, x: i32, y: i32, w: i32, h: i32) -> Area {
        let s = |v| self.look.s(v);
        Area::new(s(x), self.top + s(y), s(w), s(h))
    }

    pub(super) fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, grey: u8) {
        let area = self.area(x, y, w, h);
        self.nodes.push(Node::new(area, Kind::Fill(grey)));
    }

    /// A box of one grey with rounded corners, all but those of the sides
    /// named by `flat`. A bar's foot is flat on its base line, and its radius
    /// no more than its height or half its width.
    pub(super) fn rounded(
        &mut self,
        (x, y, w, h): (i32, i32, i32, i32),
        radius: i32,
        grey: u8,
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
            self.fill(x, y, w, h, grey);
            return;
        }
        // A bar is drawn longer, so that a low one keeps its whole radius.
        let area = match flat {
            Flat::Bottom => self.area(x, y, w, h + r),
            _ => self.area(x, y, w, h),
        };
        // A border as wide as the box fills it.
        let kind = Kind::Panel {
            radius: self.look.s(r),
            border: area.w.max(area.h),
            ink: grey,
        };
        self.nodes.push(Node::new(area, kind));
        match flat {
            // What is below the base line is made paper again.
            Flat::Bottom => self.fill(x, y + h, w, r, WHITE),
            // A side that joins another box gets its corners back.
            Flat::Left => {
                self.fill(x, y, r, r, grey);
                self.fill(x, y + h - r, r, r, grey);
            }
            Flat::Right => {
                self.fill(x + w - r, y, r, r, grey);
                self.fill(x + w - r, y + h - r, r, r, grey);
            }
            Flat::Nothing | Flat::Sides => {}
        }
    }

    pub(super) fn text(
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

    pub(super) fn button(&mut self, label: &str, filled: bool, at: (i32, i32, i32), tap: T) {
        let area = self.area(at.0, at.1, at.2, 106);
        let kind = Kind::Button {
            label: label.into(),
            filled,
            icon: None,
        };
        self.nodes.push(Node::new(area, kind));
        self.taps.push((area, tap));
    }

    pub(super) fn row(&mut self, mut row: Row, y: i32, x: i32, w: i32, tap: T) {
        row.one_line = true;
        let area = self.area(x, y, w, 110);
        self.nodes.push(Node::new(area, Kind::Row(row)));
        self.taps.push((area, tap));
    }

    pub(super) fn segments(
        &mut self,
        labels: &[&str],
        chosen: Option<usize>,
        x: i32,
        y: i32,
        each: i32,
    ) {
        for (i, label) in labels.iter().enumerate() {
            let area = self.area(x + each * i as i32, y, each, 106);
            let kind = Kind::Segment {
                label: (*label).into(),
                selected: chosen == Some(i),
                first: i == 0,
                last: i + 1 == labels.len(),
            };
            self.nodes.push(Node::new(area, kind));
        }
    }

    /// Taps for the segments just added.
    pub(super) fn choose(&mut self, count: usize, tap: impl Fn(usize) -> T) {
        let from = self.nodes.len() - count;
        for (i, node) in self.nodes[from..].iter().enumerate() {
            self.taps.push((node.area, tap(i)));
        }
    }
}

/// Draws what changed of `nodes` and says where.
pub(super) fn render(
    screen: &mut Retained,
    canvas: &mut Canvas,
    shared: &mut Shared,
    look: Look,
    nodes: Vec<Node>,
) -> Vec<Rect> {
    shared
        .with_ui(canvas, |c, fonts| {
            fonts.start_screen();
            let damage = screen.render(look, c, fonts, &NoData, nodes, Refresh::Normal);
            fonts.end_screen();
            damage
                .iter()
                .map(|d| Rect::new(d.area.x, d.area.y, d.area.w, d.area.h))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use ui::canvas::BLACK;

    use super::*;

    /// The grey at a point after drawing one box on white, at 300 ppi.
    fn drawn(box_: (i32, i32, i32, i32), flat: Flat) -> impl Fn(i32, i32) -> u8 {
        let mut b: Build<()> = Build::new(Look::PW4, 0);
        b.rounded(box_, 10, BLACK, flat);
        let mut shared = Shared::new(crate::screens::Sources {
            fonts: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts"),
            ..Default::default()
        });
        let mut canvas = Canvas::new(200, 200);
        render(
            &mut Retained::default(),
            &mut canvas,
            &mut shared,
            b.look,
            b.nodes,
        );
        move |x, y| canvas.pixels[(y * 200 + x) as usize]
    }

    #[test]
    fn a_bar_is_round_above_and_flat_below() {
        let at = drawn((50, 50, 80, 100), Flat::Bottom);
        assert_eq!((at(50, 50), at(129, 50)), (255, 255));
        assert_eq!((at(50, 149), at(129, 149), at(90, 50)), (0, 0, 0));
        assert_eq!(at(90, 150), 255);
        assert!((50..60).any(|x| !matches!(at(x, 53), 0 | 255)), "smoothed");
        // A very low bar is rounded as far as it is high, and nothing for none.
        let low = drawn((50, 50, 80, 6), Flat::Bottom);
        assert!(low(50, 50) > 128 && low(90, 50) == 0 && low(50, 55) < 128);
        assert_eq!(low(90, 56), 255);
        assert_eq!(drawn((50, 50, 80, 0), Flat::Bottom)(90, 50), 255);
    }

    #[test]
    fn the_ends_of_a_split_bar_are_round_and_the_joins_straight() {
        let at = drawn((50, 50, 80, 50), Flat::Right);
        assert_eq!((at(50, 50), at(129, 50), at(129, 99)), (255, 0, 0));
        assert_eq!(at(130, 75), 255);
        let at = drawn((50, 50, 80, 50), Flat::Left);
        assert_eq!((at(50, 50), at(129, 50), at(49, 75)), (0, 255, 255));
    }
}
