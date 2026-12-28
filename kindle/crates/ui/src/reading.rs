//! The toolbar over a page of a book, and the groups of an icon and a figure
//! that it shares with the status line.
//!
//! The app's reading screen draws the nodes with a
//! [`Retained`](crate::draw::Retained) and asks [`hit`] what a tap meant.
//! While the toolbar is open it draws no status line under the page.

use crate::canvas::{BLACK, PALE, Rect, WHITE};
use crate::icons::{self, Icon};
use crate::text::{Fonts, Style};
use crate::widgets::{Act, Kind, Node, ScreenSize, StatusBar};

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
    let (width, thick) = (screen_size.width, s(4).max(1));
    let mut nodes = vec![
        Node::new(Rect::new(0, 0, width, s(180)), Kind::Fill(WHITE)),
        Node::new(
            Rect::new(0, s(180) - thick, width, thick),
            Kind::Fill(BLACK),
        ),
        Node::new(Rect::new(0, 0, width, s(75)), Kind::Status(status)),
    ];
    let (edge, side) = (s(33), s(106));
    // A finger needs more height than the status line has; the buttons under
    // it come first where they overlap.
    let reach = Rect::new(edge + side, 0, width - 2 * (edge + side), s(100));
    nodes.push(act(Node::new(reach, Kind::Hit), Tap::QuickPanel));
    let button = |x: i32| Rect::new(x, s(75), side, s(101));
    let sign = |icon| Kind::Icon(Icon(icon), s(56));
    nodes.push(act(Node::new(button(edge), sign(&icons::PREVP)), Tap::Back));
    let mark = if bookmarked {
        &icons::BMON
    } else {
        &icons::BMOFF
    };
    let tools = [
        (words("Aa", 48, false), Tap::Appearance),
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
    let y = screen_size.height - s(310);
    let mut nodes = vec![
        Node::new(Rect::new(0, y, width, s(310)), Kind::Fill(WHITE)),
        Node::new(Rect::new(0, y, width, s(4).max(1)), Kind::Fill(BLACK)),
    ];
    let row = y + s(16);
    let (edge, side) = (s(33), s(106));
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
        let node = Node::new(area, Kind::Tinted(Icon(icon), s(56), ink));
        nodes.push(if on { act(node, tap) } else { node });
    }
    let title = Rect::new(
        left.right() + s(8),
        row,
        right.x - left.right() - s(16),
        side,
    );
    nodes.push(Node::new(title, words(&book.chapter, 36, true)));
    let bar = Rect::new(s(60), row + side, width - s(120), side);
    let kind = Kind::Position {
        at: book.position.map(|p| p.min(1000)),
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
    let style = screen_size.text(32);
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
    let (size, line) = (s(40), row + 2 * side);
    let places = places(fonts, &figures, width / 2, (size, s(12), s(64)));
    for (figure, (icon_x, text_x, wide)) in figures.into_iter().zip(places) {
        if let Some(icon) = figure.icon {
            let area = Rect::new(icon_x, line, size, s(52));
            nodes.push(Node::new(area, Kind::Icon(icon, size)));
        }
        let area = Rect::new(text_x, line, wide, s(52));
        let bold = figure.style.weight == crate::text::Weight::Bold;
        nodes.push(Node::new(area, words(&figure.text, 32, bold)));
    }
    nodes
}

/// What a tap at (`x`, `y`) on the toolbar's nodes asks for. A tap on the bar
/// is taken where the finger lifts.
pub fn hit(nodes: &[Node], x: i32, y: i32) -> Option<Tap> {
    nodes.iter().rev().find_map(|node| match node.act {
        Some(Act::Reading(tap)) if node.area.contains(x, y) => Some(match (tap, &node.kind) {
            (Tap::Seek(_), Kind::Position { rtl, .. }) => {
                let along = (x - node.area.x) * 1000 / (node.area.w - 1).max(1);
                let along = along.clamp(0, 1000) as u16;
                Tap::Seek(if *rtl { 1000 - along } else { along })
            }
            (tap, _) => tap,
        }),
        _ => None,
    })
}
