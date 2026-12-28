//! Shown first on a Kindle the app has not been tried on.

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::{Context, Screen, ScreenRequest, button_node, components, exit_area, top_bar};
use crate::text::Placing;

#[derive(Default)]
pub struct Untested;

pub fn continue_area(metrics: &ScreenMetrics) -> Rect {
    let (width, height) = (metrics.scale(360), metrics.scale(100));
    Rect::new(
        (metrics.screen.width - width) / 2,
        metrics.screen.height * 3 / 5,
        width,
        height,
    )
}

impl Screen for Untested {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        top_bar(canvas, context, "Kashkol", metrics.scale(36), false);
        let style = context.style(40);
        context.fonts.paragraph(
            canvas,
            "Kashkol has not been tested on this Kindle.\nTap Continue to try it, or Exit to go back.",
            style,
            (metrics.margin(), metrics.screen.height / 4),
            (metrics.screen.width - 2 * metrics.margin(), continue_area(&metrics).y),
            true,
        );
        let go = button_node(continue_area(&metrics), "Continue", false);
        components(canvas, context, vec![go]);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if exit_area(&context.metrics).contains(x, y) {
            ScreenRequest::Exit
        } else if continue_area(&context.metrics).contains(x, y) {
            ScreenRequest::Back
        } else {
            ScreenRequest::Nothing
        }
    }
}
