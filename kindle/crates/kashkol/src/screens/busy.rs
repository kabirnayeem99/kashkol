//! A short text for work that takes long enough to be noticed. It is drawn
//! once, and then only its second line when that changes: nothing moves.

use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::{Context, Outcome, Screen, button_node, components, exit_area, top_bar};
use crate::text::Placing;

pub struct Busy {
    pub message: String,
    /// The line below, such as a count.
    pub detail: String,
    /// Whether it can be closed, as after a failure.
    pub close: bool,
}

/// The button of a message that can be closed.
pub fn close_area(layout: &Layout) -> Rect {
    let (width, height) = (layout.scale(360), layout.scale(100));
    Rect::new(
        (layout.key.width - width) / 2,
        layout.key.height * 3 / 5,
        width,
        height,
    )
}

impl Busy {
    /// A message that can be closed.
    pub fn failure(message: &str) -> Busy {
        Busy {
            message: message.into(),
            detail: String::new(),
            close: true,
        }
    }

    /// The only part that changes.
    pub fn detail_area(layout: &Layout) -> Rect {
        Rect::new(0, layout.key.height / 2, layout.key.width, layout.scale(80))
    }

    pub fn draw_detail(&self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let area = Self::detail_area(&layout);
        canvas.fill(area, crate::canvas::WHITE);
        let style = context.style(34).ink(crate::canvas::DARK);
        context.fonts.label_centred(
            canvas,
            &self.detail,
            style,
            layout.key.width / 2,
            area.y + layout.scale(52),
        );
    }
}

impl Screen for Busy {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        top_bar(canvas, context, "Kashkol", layout.scale(36), false);
        if self.close {
            let close = button_node(close_area(&layout), "Close", false);
            components(canvas, context, vec![close]);
        }
        let style = context.style(44);
        // Lines ending where the detail begins.
        let bottom = Self::detail_area(&layout).y;
        context.fonts.paragraph(
            canvas,
            &self.message,
            style,
            (layout.margin(), bottom - layout.scale(200)),
            (layout.key.width - 2 * layout.margin(), bottom),
            true,
        );
        self.draw_detail(canvas, context);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if exit_area(&context.layout).contains(x, y) {
            Outcome::Exit
        } else if self.close && close_area(&context.layout).contains(x, y) {
            Outcome::Back
        } else {
            Outcome::Nothing
        }
    }
}
