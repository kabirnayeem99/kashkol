//! Kashkol's line drawing with the star under it, in the middle of the screen
//! as the design has it: on the sleep screen, while the app starts and on the
//! launcher's screens.

use ui::canvas::PALE;
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::size::line;
use ui::widgets::{Kind, Node, ScreenSize};

use crate::canvas::Canvas;
pub use crate::launch_logo::write;
use crate::layout::ScreenShape;
use crate::screens::nodes::{self, Build};
use crate::text::Fonts;

/// The drawing's side, and its height with the star under it, at 300 ppi.
const SIDE: i32 = 400;
const TALL: i32 = 460;
/// The design's dots to an inch.
const DESIGN_DPI: i32 = 300;
/// The star's side, where the lines beside it begin, from its middle, and
/// their length. The star stands this far under the drawing.
const STAR: i32 = 56;
const LINE_FROM: i32 = 48;
const LINE_LONG: i32 = 110;
const STAR_UNDER: i32 = 48;

/// Two short lines with a star between, its middle at `middle`, `y`.
pub(super) fn ornament_line(b: &mut Build<()>, middle: i32, y: i32) {
    let (top, thick) = (y - line::RULE / 2, line::RULE);
    let left = middle - LINE_FROM - LINE_LONG;
    b.fill(left, top, LINE_LONG, thick, PALE);
    b.fill(middle + LINE_FROM, top, LINE_LONG, thick, PALE);
    let area = b.area(middle - STAR / 2, y - STAR / 2, STAR, STAR);
    let star = Kind::Icon(Icon(&icons::STAR8), b.screen.s(STAR));
    b.nodes.push(Node::new(area, star));
}

fn build(shape: ScreenShape) -> Build<()> {
    let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
    let mut b = Build::new(screen, 0);
    let x = (shape.width * DESIGN_DPI / shape.dpi - SIDE) / 2;
    let y = (shape.height * DESIGN_DPI / shape.dpi - TALL) / 2;
    let area = b.area(x, y, SIDE, SIDE);
    b.nodes.push(Node::new(area, Kind::Art));
    ornament_line(&mut b, x + SIDE / 2, y + SIDE + STAR_UNDER);
    b
}

/// The first row the drawing touches, and the one after its last.
pub(crate) fn rows_drawn(shape: ScreenShape) -> (i32, i32) {
    let b = build(shape);
    let top = b.nodes.iter().map(|n| n.area.y).min().unwrap_or(0).max(0);
    let bottom = b
        .nodes
        .iter()
        .map(|n| n.area.y + n.area.h)
        .max()
        .unwrap_or(0);
    (top, bottom)
}

/// Draws it on a clear canvas. False if nothing was drawn.
pub fn draw(canvas: &mut Canvas, fonts: &mut Fonts, shape: ScreenShape) -> bool {
    canvas.clear();
    let b = build(shape);
    !nodes::render(&mut Retained::default(), canvas, fonts, b.screen, b.nodes).is_empty()
}
