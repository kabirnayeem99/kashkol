//! The toolbar over a page of a book, and the groups of an icon and a figure
//! that it shares with the status line.
//!
//! The app's reading screen draws the nodes with a
//! [`Retained`](crate::draw::Retained) and asks [`hit`] what a tap meant.
//! While the toolbar is open it draws no status line under the page.

use crate::canvas::{BLACK, PALE, Rect, WHITE};
use crate::icons::{self, Icon};
use crate::size::{self, line};
use crate::text::{Fonts, Style};
use crate::widgets::{Act, Kind, Node, ScreenSize, StatusBar};

/// The heights of the two bars, in design pixels.
pub const TOP_HIGH: i32 = 180;
pub const BOTTOM_HIGH: i32 = 310;
/// The status line within the top bar, and how far down a finger still opens
/// the quick panel.
const STATUS_HIGH: i32 = 75;
const PANEL_REACH: i32 = 100;
/// From the sides of the screen to the buttons, and a button's width, which is
/// its own height in the bottom bar too.
const EDGE: i32 = 33;
pub const BUTTON_WIDE: i32 = size::height::TOUCH;
/// The top bar's buttons reach down to the line under it.
const BUTTON_HIGH: i32 = TOP_HIGH - STATUS_HIGH - line::RULE;
/// "Aa" in the top bar.
const AA_PX: i32 = 48;
/// The bottom bar: the room above its first row, the room beside the chapter's
/// title and the room left and right of the position bar.
const ROW_TOP: i32 = 16;
const TITLE_GAP: i32 = 8;
const POSITION_SIDE: i32 = 60;
/// The figures under the bar: their line's height, their icons, and the room
/// after an icon and between two figures.
const FIGURE_LINE: i32 = 52;
const FIGURE_ICON: i32 = 40;
const FIGURE_ICON_GAP: i32 = 12;
const FIGURES_APART: i32 = 64;
/// The position bar's length, in thousandths of the book.
const WHOLE: i32 = 1000;

/// What a tap on the toolbar asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    Back,
    Appearance,
    Contents,
    Search,
    Bookmark,
    Menu,
    /// To the start of the chapter before or after.
    Previous,
    Next,
    /// To this place in the book, 0 to 1000.
    Seek(u16),
    /// The arrow in the status line.
    QuickPanel,
}

/// What the toolbar shows about the book. Unknown values show as "…".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Toolbar {
    /// The present chapter's title.
    pub chapter: String,
    /// The book reads from the right, as an Urdu one does.
    pub rtl: bool,
    /// Whether there is a chapter before and after.
    pub previous: bool,
    pub next: bool,
    /// The place in the book, 0 to 1000.
    pub position: Option<u16>,
    /// Where the chapters start, 0 to 1000. Over 40 are not marked.
    pub chapters: Vec<u16>,
    pub page: Option<(u32, u32)>,
    pub percent: Option<u8>,
    pub chapter_left: Option<String>,
    pub book_left: Option<String>,
}

/// An icon, if any, and a figure.
#[derive(Clone)]
pub(crate) struct Figure {
    pub icon: Option<Icon>,
    pub text: String,
    pub style: Style,
}

/// Where a row of figures goes: centred on `centre`, each figure as its icon's
/// left end, its words' left end and their width. `side` is the icons' size,
/// `gap` lies between an icon and its words, `between` between figures.
pub(crate) fn places(
    fonts: &mut Fonts,
    figures: &[Figure],
    centre: i32,
    (side, gap, between): (i32, i32, i32),
) -> Vec<(i32, i32, i32)> {
    let widths: Vec<(i32, i32)> = figures
        .iter()
        .map(|f| {
            let words = fonts.single(&f.text, f.style).width.ceil() as i32 + 1;
            (f.icon.map_or(0, |_| side + gap), words)
        })
        .collect();
    let total: i32 =
        widths.iter().map(|w| w.0 + w.1).sum::<i32>() + between * (figures.len() as i32 - 1).max(0);
    let mut x = centre - total / 2;
    widths
        .into_iter()
        .map(|(icon, words)| {
            let at = x;
            x += icon + words + between;
            (at, at + icon, words)
        })
        .collect()
}

fn act(node: Node, tap: Tap) -> Node {
    node.act(Act::Reading(tap))
}

fn words(text: &str, px: i32, bold: bool) -> Kind {
    Kind::Text {
        text: text.into(),
        px,
        bold,
        centred: true,
        lines: 1,
    }
}

/// The top of the toolbar: the status line, the way back and the book's tools.
pub fn top(screen_size: ScreenSize, status: StatusBar, bookmarked: bool) -> Vec<Node> {
    let s = |v| screen_size.s(v);
    let (width, thick) = (screen_size.width, s(line::RULE).max(1));
    let mut nodes = vec![
        Node::new(Rect::new(0, 0, width, s(TOP_HIGH)), Kind::Fill(WHITE)),
        Node::new(
            Rect::new(0, s(TOP_HIGH) - thick, width, thick),
            Kind::Fill(BLACK),
        ),
        Node::new(Rect::new(0, 0, width, s(STATUS_HIGH)), Kind::Status(status)),
    ];
    let (edge, side) = (s(EDGE), s(BUTTON_WIDE));
    // A finger needs more height than the status line has; the buttons under
    // it come first where they overlap.
    let reach = Rect::new(edge + side, 0, width - 2 * (edge + side), s(PANEL_REACH));
    nodes.push(act(Node::new(reach, Kind::Hit), Tap::QuickPanel));
    let button = |x: i32| Rect::new(x, s(STATUS_HIGH), side, s(BUTTON_HIGH));
    let sign = |icon| Kind::Icon(Icon(icon), s(size::icon::CONTROL));
    nodes.push(act(Node::new(button(edge), sign(&icons::PREVP)), Tap::Back));
    let mark = if bookmarked {
        &icons::BMON
    } else {
        &icons::BMOFF
    };
    let tools = [
        (words("Aa", AA_PX, false), Tap::Appearance),
        (sign(&icons::TOC), Tap::Contents),
        (sign(&icons::SEARCH), Tap::Search),
        (sign(mark), Tap::Bookmark),
        (sign(&icons::DOTS), Tap::Menu),
    ];
    let first = width - edge - side * tools.len() as i32;
    for (i, (kind, tap)) in tools.into_iter().enumerate() {
        let area = button(first + side * i as i32);
        nodes.push(act(Node::new(area, kind), tap));
    }
    nodes
}

/// The bottom of the toolbar: the chapter between its two buttons, the position
/// bar and the row of figures.
pub fn bottom(screen_size: ScreenSize, fonts: &mut Fonts, book: &Toolbar) -> Vec<Node> {
    let s = |v| screen_size.s(v);
    let width = screen_size.width;
    let y = screen_size.height - s(BOTTOM_HIGH);
    let mut nodes = vec![
        Node::new(Rect::new(0, y, width, s(BOTTOM_HIGH)), Kind::Fill(WHITE)),
        Node::new(
            Rect::new(0, y, width, s(line::RULE).max(1)),
            Kind::Fill(BLACK),
        ),
    ];
    let row = y + s(ROW_TOP);
    let (edge, side) = (s(EDGE), s(BUTTON_WIDE));
    let left = Rect::new(edge, row, side, side);
    let right = Rect::new(width - edge - side, row, side, side);
    // In a book read from the right, the chapter before lies to the right.
    let (before, after) = if book.rtl {
        ((right, &icons::NEXTCH), (left, &icons::PREVCH))
    } else {
        ((left, &icons::PREVCH), (right, &icons::NEXTCH))
    };
    for ((area, icon), on, tap) in [
        (before, book.previous, Tap::Previous),
        (after, book.next, Tap::Next),
    ] {
        let ink = if on { BLACK } else { PALE };
        let node = Node::new(area, Kind::Tinted(Icon(icon), s(size::icon::CONTROL), ink));
        nodes.push(if on { act(node, tap) } else { node });
    }
    let title = Rect::new(
        left.right() + s(TITLE_GAP),
        row,
        right.x - left.right() - 2 * s(TITLE_GAP),
        side,
    );
    nodes.push(Node::new(
        title,
        words(&book.chapter, size::text::MINOR, true),
    ));
    let bar = Rect::new(
        s(POSITION_SIDE),
        row + side,
        width - 2 * s(POSITION_SIDE),
        side,
    );
    let kind = Kind::Position {
        at: book.position.map(|p| p.min(WHOLE as u16)),
        chapters: book.chapters.as_slice().into(),
        rtl: book.rtl,
    };
    let node = Node::new(bar, kind);
    nodes.push(if book.position.is_some() {
        // Where on it, `hit` finds out from the finger.
        act(node, Tap::Seek(0))
    } else {
        node
    });

    let known = |v: Option<String>| v.unwrap_or_else(|| "…".into());
    let style = screen_size.text(size::text::NOTE);
    let figure = |icon: Option<Icon>, text, style| Figure { icon, text, style };
    let figures = [
        figure(
            None,
            known(book.page.map(|(at, of)| format!("{at} / {of}"))),
            style,
        ),
        figure(
            None,
            known(book.percent.map(|p| format!("{p}%"))),
            style.bold(),
        ),
        figure(
            Some(Icon(&icons::TINY_PAGE)),
            known(book.chapter_left.clone()),
            style,
        ),
        figure(
            Some(Icon(&icons::TINY_BOOK)),
            known(book.book_left.clone()),
            style,
        ),
    ];
    let (size, line) = (s(FIGURE_ICON), row + 2 * side);
    let gaps = (size, s(FIGURE_ICON_GAP), s(FIGURES_APART));
    let places = places(fonts, &figures, width / 2, gaps);
    for (figure, (icon_x, text_x, wide)) in figures.into_iter().zip(places) {
        if let Some(icon) = figure.icon {
            let area = Rect::new(icon_x, line, size, s(FIGURE_LINE));
            nodes.push(Node::new(area, Kind::Icon(icon, size)));
        }
        let area = Rect::new(text_x, line, wide, s(FIGURE_LINE));
        let bold = figure.style.weight == crate::text::Weight::Bold;
        nodes.push(Node::new(area, words(&figure.text, size::text::NOTE, bold)));
    }
    nodes
}

/// What a tap at (`x`, `y`) on the toolbar's nodes asks for. A tap on the bar
/// is taken where the finger lifts.
pub fn hit(nodes: &[Node], x: i32, y: i32) -> Option<Tap> {
    nodes.iter().rev().find_map(|node| match node.act {
        Some(Act::Reading(tap)) if node.area.contains(x, y) => Some(match (tap, &node.kind) {
            (Tap::Seek(_), Kind::Position { rtl, .. }) => {
                let along = (x - node.area.x) * WHOLE / (node.area.w - 1).max(1);
                let along = along.clamp(0, WHOLE) as u16;
                Tap::Seek(if *rtl { WHOLE as u16 - along } else { along })
            }
            (tap, _) => tap,
        }),
        _ => None,
    })
}
