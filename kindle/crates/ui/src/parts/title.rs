//! The bar at the top of a page: the way out and the title.

use super::Build;
use crate::canvas::Rect;
use crate::icons::{self, Icon};
use crate::size::{self, height, icon, space};
use crate::widgets::{Kind, Node, ScreenSize};

/// The button's place under the top of the bar.
const BUTTON_TOP: i32 = 3;
/// The title's box starts this far inside the button's, as the arrow is thin.
const TITLE_OVERLAP: i32 = 9;
/// How wide the touch area of the way out is.
const TOUCH_WIDE: i32 = 132;

/// What the button of a title bar looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleButton {
    /// An arrow at the left.
    Back,
    /// A cross at the right.
    Close,
}

/// The button of a title bar, with what a tap on it means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lead<T> {
    None,
    Back(T),
    Close(T),
}

/// The button and the title of a bar whose top is at `y` screen pixels.
/// `room` design pixels are left free at the right for something else.
pub fn title_nodes(
    screen: ScreenSize,
    y: i32,
    title: &str,
    button: Option<TitleButton>,
    room: i32,
) -> (Option<Node>, Node) {
    let side = screen.s(height::TOUCH);
    let at = |x| Rect::new(x, y + screen.s(BUTTON_TOP), side, side);
    let mut left = screen.s(size::MARGIN);
    let mut right = screen.width - screen.s(space::M + room);
    let node = button.map(|button| match button {
        TitleButton::Back => {
            let area = at(screen.s(size::EDGE));
            left = area.right() - screen.s(TITLE_OVERLAP);
            let arrow = Kind::Icon(Icon(&icons::PREVP), screen.s(icon::ARROW));
            Node::new(area, arrow)
        }
        TitleButton::Close => {
            let area = at(screen.width - screen.s(size::EDGE) - side);
            right = area.x - screen.s(room);
            let cross = Kind::Icon(Icon(&icons::CLOSE), screen.s(icon::CONTROL));
            Node::new(area, cross)
        }
    });
    let area = Rect::new(left, y, right - left, screen.s(height::TITLE_BAR));
    let kind = Kind::Text {
        text: title.into(),
        px: size::text::TITLE,
        bold: true,
        centred: false,
        lines: 1,
    };
    (node, Node::new(area, kind))
}

impl<T: Copy> Build<T> {
    /// The title bar at design height `0` of what is built:
    /// `b.title_bar("Contents", Lead::Back(Tap::Back))`. It is `TITLE_BAR` high.
    pub fn title_bar(&mut self, title: &str, lead: Lead<T>) {
        let (button, tap) = match lead {
            Lead::None => (None, None),
            Lead::Back(tap) => (Some(TitleButton::Back), Some(tap)),
            Lead::Close(tap) => (Some(TitleButton::Close), Some(tap)),
        };
        let (node, words) = title_nodes(self.screen, self.top, title, button, 0);
        self.nodes.extend(node);
        self.nodes.push(words);
        if let Some(tap) = tap {
            // The corner of the screen, more than the button itself.
            let x = match button {
                Some(TitleButton::Close) => size::PAGE - TOUCH_WIDE,
                _ => 0,
            };
            let area = self.area(x, 0, TOUCH_WIDE, height::TITLE_BAR);
            self.taps.push((area, tap));
        }
    }
}
