//! A question or choice in a box over the page.

use crate::canvas::{BLACK, Rect};
use crate::icons::Icon;
use crate::size::{self, height, line, space, text};
use crate::text::Fonts;
use crate::widgets::{Kind, Node, ScreenSize, corner, height_of};

/// The box's width, and the least room at the screen's sides.
const WIDE: i32 = 800;
const AWAY: i32 = 20;
/// The highest its top may be.
const TOP: i32 = 440;
/// The room beside the title and the body.
const TITLE_SIDE: i32 = 50;
const BODY_SIDE: i32 = 60;
/// Between the box's own edge and its flat choices.
const CHOICE_SIDE: i32 = 8;
/// Above the title and the body, below the choices, and between them.
const ABOVE: i32 = 40;
const BELOW: i32 = 30;
const BODY_GAP: i32 = 10;
const TITLE_LINES: usize = 3;
const BODY_LINES: usize = 6;

/// One choice of a dialog.
pub struct Choice<'a> {
    pub label: &'a str,
    /// The one most likely wanted: bold, or a filled button.
    pub strong: bool,
    /// Before the words; [`super::sign`] has the one for their meaning.
    pub icon: Option<Icon>,
}

/// How the choices stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    /// Flat, one under the other, as the Kindle's own.
    Stacked,
    /// Buttons beside each other.
    SideBySide,
}

/// What [`dialog`] laid out.
pub struct DialogLayout {
    pub area: Rect,
    /// The box and its words, without the choices.
    pub frame: Vec<Node>,
    /// The choices in the order given. Give each its act, or take its area.
    pub choices: Vec<Node>,
}

/// A box in the upper middle of the screen with a centred title, a body which
/// may be empty, and the choices. A tap outside `area` is the screen's to
/// answer, mostly by going back.
pub fn dialog(
    screen: ScreenSize,
    fonts: &mut Fonts,
    title: &str,
    body: &str,
    choices: &[Choice<'_>],
    arrange: Arrange,
) -> DialogLayout {
    let s = |v| screen.s(v);
    let wide = s(WIDE).min(screen.width - 2 * s(AWAY));
    let style = screen.text(text::TITLE).bold();
    let room = (wide - 2 * s(TITLE_SIDE)) as f32;
    let lines = fonts.wrap(title, style, room, TITLE_LINES);
    let title_height = (lines.len() as f32 * text::LINE_APART * style.px).ceil() as i32;
    let small = screen.text(text::BODY);
    let room = (wide - 2 * s(BODY_SIDE)) as f32;
    let lines = fonts.wrap(body, small, room, BODY_LINES);
    let body_height = height_of(&lines, text::LINE_APART * small.px).ceil() as i32;
    let choices_height = match arrange {
        Arrange::Stacked => choices.len() as i32 * s(height::BAND),
        Arrange::SideBySide => s(height::TOUCH),
    };
    let tall = s(ABOVE) + title_height + s(BELOW) + body_height;
    let tall = tall + choices_height + s(BELOW);
    let top = s(TOP).min((screen.height - tall) / 2);
    let area = Rect::new((screen.width - wide) / 2, top, wide, tall);
    let outline = Kind::Box {
        radius: s(corner::BOX),
        border: s(line::RULE).max(1),
        ink: BLACK,
    };
    let head = Rect::new(
        area.x + s(TITLE_SIDE),
        area.y + s(ABOVE),
        wide - 2 * s(TITLE_SIDE),
        title_height,
    );
    let words = |text: &str, px, bold, lines| Kind::Text {
        text: text.into(),
        px,
        bold,
        centred: true,
        lines,
    };
    let mut frame = vec![
        Node::new(area, outline),
        Node::new(head, words(title, text::TITLE, true, TITLE_LINES)),
    ];
    let mut y = head.bottom();
    if !body.is_empty() {
        let at = Rect::new(
            area.x + s(BODY_SIDE),
            y + s(BODY_GAP),
            wide - 2 * s(BODY_SIDE),
            body_height,
        );
        frame.push(Node::new(at, words(body, text::BODY, false, BODY_LINES)));
        y = at.bottom();
    }
    y += s(BELOW);
    let choices = match arrange {
        Arrange::Stacked => stacked(screen, choices, area, y),
        Arrange::SideBySide => side_by_side(screen, choices, area, y),
    };
    DialogLayout {
        area,
        frame,
        choices,
    }
}

fn stacked(screen: ScreenSize, choices: &[Choice<'_>], area: Rect, y: i32) -> Vec<Node> {
    let (side, each) = (screen.s(CHOICE_SIDE), screen.s(height::BAND));
    (choices.iter().enumerate())
        .map(|(i, choice)| {
            let at = Rect::new(area.x + side, y + each * i as i32, area.w - 2 * side, each);
            let kind = Kind::Plain {
                label: choice.label.into(),
                bold: choice.strong,
                centred: true,
            };
            let mut node = Node::new(at, kind);
            node.icon = choice.icon;
            node
        })
        .collect()
}

fn side_by_side(screen: ScreenSize, choices: &[Choice<'_>], area: Rect, y: i32) -> Vec<Node> {
    let (side, gap) = (screen.s(size::space::L), screen.s(space::M));
    let count = choices.len().max(1) as i32;
    let each = (area.w - 2 * side - gap * (count - 1)) / count;
    (choices.iter().enumerate())
        .map(|(i, choice)| {
            let x = area.x + side + (each + gap) * i as i32;
            let at = Rect::new(x, y, each, screen.s(height::TOUCH));
            let kind = Kind::Button {
                label: choice.label.into(),
                filled: choice.strong,
                icon: None,
            };
            let mut node = Node::new(at, kind);
            node.icon = choice.icon;
            node
        })
        .collect()
}
