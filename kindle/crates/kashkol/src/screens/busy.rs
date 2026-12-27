//! A short text for work that takes long enough to be noticed. It is drawn
//! once, and then only its second line when that changes: nothing moves.

use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::{Context, Outcome, Screen, exit_area, header};

pub struct Busy {
    pub message: String,
    /// The line below, such as a count.
    pub detail: String,
}

impl Busy {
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
        header(canvas, context, "Kashkol", layout.scale(36));
        let style = context.style(44);
        // At most two lines, ending where the detail begins.
        let bottom = Self::detail_area(&layout).y;
        context.fonts.paragraph(
            canvas,
            &self.message,
            style,
            (layout.margin(), bottom - layout.scale(140)),
            layout.key.width - 2 * layout.margin(),
            bottom,
            true,
        );
        self.draw_detail(canvas, context);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if exit_area(&context.layout).contains(x, y) {
            Outcome::Exit
        } else {
            Outcome::Nothing
        }
    }
}
