//! Shown first on a Kindle the app has not been tried on.

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::{Context, Screen, ScreenRequest, button_node, components, exit_area, top_bar};
use crate::text::Placing;

/// The button's size and how far down the screen it is.
const BUTTON: (i32, i32) = (360, 100);
const BUTTON_DOWN: (i32, i32) = (3, 5);
/// The words start this part of the way down.
const WORDS_DOWN: i32 = 4;
/// Where the title starts, and the words' size.
const TITLE_LEFT: i32 = 36;
const WORDS: i32 = 40;

#[derive(Default)]
pub struct Untested;

/// What is said, with the model's name where it is known.
fn words(model: Option<&str>) -> String {
    let name = model.map_or_else(String::new, |name| format!(": {name}"));
    format!(
        "Kashkol is experimental on this Kindle{name}.\n\
         Tap Continue to try it, or Exit to go back."
    )
}

pub fn continue_area(metrics: &ScreenMetrics) -> Rect {
    let (width, height) = (metrics.scale(BUTTON.0), metrics.scale(BUTTON.1));
    Rect::new(
        (metrics.screen.width - width) / 2,
        metrics.screen.height * BUTTON_DOWN.0 / BUTTON_DOWN.1,
        width,
        height,
    )
}

impl Screen for Untested {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        top_bar(canvas, context, "Kashkol", metrics.scale(TITLE_LEFT), false);
        let style = context.style(WORDS);
        context.fonts.paragraph(
            canvas,
            &words(context.shared.model_name),
            style,
            (metrics.margin(), metrics.screen.height / WORDS_DOWN),
            (
                metrics.screen.width - 2 * metrics.margin(),
                continue_area(&metrics).y,
            ),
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
