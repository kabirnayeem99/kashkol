//! Pieces for a book's details page, which the app puts together: a description
//! that opens to its full text, chips, rows of facts and a star rating.
//!
//! Each returns [`Block`]s with places measured from their top, `x` and `width`
//! in pixels. Lay them out with [`crate::scroll::lay`] and draw them with a
//! [`crate::draw::Retained`]; a tap on a node with an `act` is the app's to do.

use crate::canvas::{PALE, Rect};
use crate::rich::{self, Paragraph};
use crate::screens::Block;
use crate::size::{line, space, text};
use crate::text::Fonts;
use crate::widgets::{Act, Kind, Node, ScreenSize, height_of};

/// Lines of a closed description.
const CLOSED: usize = 6;
/// The row of "Read more" and of a row of chips, and the width of the first.
const ROW_HIGH: i32 = 100;
const MORE_WIDE: i32 = 320;
/// Between two chips, beside a chip's words and the least a chip is wide.
const CHIP_GAP: i32 = space::S;
const CHIP_PAD: i32 = 30;
const CHIP_LEAST: i32 = 100;
/// A fact: its least height, the room round its lines, between its name and
/// value, and how many lines the value may take.
const FACT_LEAST: i32 = 72;
const FACT_ROOM: i32 = 20;
const FACT_BETWEEN: i32 = 28;
const FACT_LINES: usize = 2;
/// The stars: how many, their side, and the room over and under them.
const STARS: i32 = 5;
const STAR_SIDE: i32 = 48;
const STAR_ROOM: i32 = space::XS;
/// The most half stars.
const HALVES: u8 = 10;

fn block(height: i32, nodes: Vec<Node>) -> Block {
    Block { height, nodes }
}

fn words(text: &str, px: i32, bold: bool) -> Kind {
    Kind::Text {
        text: text.into(),
        px,
        bold,
        centred: false,
        lines: 1,
    }
}

/// A description: closed, six lines and "Read more"; open, all of it and
/// "Less". The row with those words does `act`.
#[allow(clippy::too_many_arguments)]
pub fn description(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    text: &[Paragraph],
    x: i32,
    width: i32,
    open: bool,
    act: Act,
) -> Vec<Block> {
    let limit = (!open).then_some(CLOSED);
    let (mut blocks, cut) = rich::blocks(screen_size, fonts, text, x, width, limit);
    let long = cut || (open && blocks.len() > CLOSED);
    if long {
        let height = screen_size.s(ROW_HIGH);
        let label = if open { "Less" } else { "Read more" };
        let area = Rect::new(x, 0, screen_size.s(MORE_WIDE), height);
        let node = Node::new(area, words(label, text::BODY, true)).act(act);
        blocks.push(block(height, vec![node]));
    }
    blocks
}

/// Category names as pills: all of them on as many rows as they need, or one row
/// that ends in "+3 more", which does `act`.
#[allow(clippy::too_many_arguments)]
pub fn chips(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    labels: &[&str],
    x: i32,
    width: i32,
    all: bool,
    act: Act,
) -> Block {
    let height = screen_size.s(ROW_HIGH);
    let (gap, pad) = (screen_size.s(CHIP_GAP), screen_size.s(CHIP_PAD));
    let style = screen_size.text(text::CHIP);
    let mut wide = |label: &str| {
        let text = fonts.single(label, style).width.ceil() as i32;
        (text + 2 * pad).max(screen_size.s(CHIP_LEAST)).min(width)
    };
    let widths: Vec<i32> = labels.iter().map(|l| wide(l)).collect();
    let chip = |label: &str, at: Rect| Node::new(at, Kind::Chip(label.into()));
    let mut nodes = Vec::new();
    let (mut left, mut top) = (x, 0);
    let fit_one = widths.iter().sum::<i32>() + gap * (labels.len() as i32 - 1).max(0) <= width;
    for (i, (label, &w)) in labels.iter().zip(&widths).enumerate() {
        if all {
            if left > x && left + w > x + width {
                left = x;
                top += height;
            }
        } else if !fit_one {
            let more = format!("+{} more", labels.len() - i);
            let more_wide = wide(&more);
            if left + w + gap + more_wide > x + width {
                let at = Rect::new(left, top, more_wide, height);
                nodes.push(chip(&more, at).act(act));
                break;
            }
        }
        nodes.push(chip(label, Rect::new(left, top, w, height)));
        left += w + gap;
    }
    block(if nodes.is_empty() { 0 } else { top + height }, nodes)
}

/// "Language ........ English", compact, with a pale line under it.
pub fn fact(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    label: &str,
    value: &str,
    x: i32,
    width: i32,
) -> Block {
    let rule = screen_size.s(line::RULE).max(1);
    let style = screen_size.text(text::CHIP);
    let name = fonts.single(label, style).width.ceil() as i32 + 1;
    let name = name.min(width / 2);
    let free = width - name - screen_size.s(FACT_BETWEEN);
    // The value is set bold.
    let lines = fonts.wrap(value, style.bold(), free as f32, FACT_LINES);
    let high = height_of(&lines, text::LINE_APART * style.px).ceil() as i32;
    let height = screen_size
        .s(FACT_LEAST)
        .max(high + screen_size.s(FACT_ROOM));
    let inner = height - rule;
    let value_wide = lines.iter().map(|l| l.width.ceil() as i32 + 1).max();
    let value_wide = value_wide.unwrap_or(0).min(free);
    let nodes = vec![
        Node::new(
            Rect::new(x, 0, name, inner),
            words(label, text::CHIP, false),
        ),
        Node::new(
            Rect::new(x + width - value_wide, 0, value_wide, inner),
            Kind::Text {
                text: value.into(),
                px: text::CHIP,
                bold: true,
                centred: false,
                lines: FACT_LINES,
            },
        ),
        Node::new(Rect::new(x, inner, width, rule), Kind::Fill(PALE)),
    ];
    block(height, nodes)
}

/// Five stars showing `halves` of ten. It only shows.
pub fn rating(screen_size: ScreenSize, halves: u8, x: i32) -> Block {
    let side = screen_size.s(STAR_SIDE);
    let room = screen_size.s(STAR_ROOM);
    let area = Rect::new(x, room, STARS * side, side);
    let node = Node::new(area, Kind::Stars(halves.min(HALVES)));
    block(side + 2 * room, vec![node])
}
