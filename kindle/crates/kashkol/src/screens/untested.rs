//! Shown first on a Kindle the app has not been tried on.

use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::{Context, Outcome, Screen, button_node, components, exit_area, top_bar};
use crate::text::Placing;

#[derive(Default)]
pub struct Untested;

pub fn continue_area(layout: &Layout) -> Rect {
    let (width, height) = (layout.scale(360), layout.scale(100));
    Rect::new(
        (layout.key.width - width) / 2,
        layout.key.height * 3 / 5,
        width,
        height,
    )
}

impl Screen for Untested {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        top_bar(canvas, context, "Kashkol", layout.scale(36), false);
        let style = context.style(40);
        context.fonts.paragraph(
            canvas,
            "Kashkol has not been tested on this Kindle.\nTap Continue to try it, or Exit to go back.",
            style,
            (layout.margin(), layout.key.height / 4),
            (layout.key.width - 2 * layout.margin(), continue_area(&layout).y),
            true,
        );
        let go = button_node(continue_area(&layout), "Continue", false);
        components(canvas, context, vec![go]);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if exit_area(&context.layout).contains(x, y) {
            Outcome::Exit
        } else if continue_area(&context.layout).contains(x, y) {
            Outcome::Back
        } else {
            Outcome::Nothing
        }
    }
}
