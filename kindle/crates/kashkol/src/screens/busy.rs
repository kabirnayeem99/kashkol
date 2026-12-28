//! A short text for work that takes long enough to be noticed. It is drawn
//! once, and then only its second line when that changes: nothing moves.

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::{Context, Screen, ScreenRequest, button_node, components, exit_area, top_bar};
use crate::text::Placing;

pub struct Busy {
    pub message: String,
    /// The line below, such as a count.
    pub detail: String,
    /// Whether it can be closed, as after a failure.
    pub close: bool,
}

/// The button of a message that can be closed.
pub fn close_area(metrics: &ScreenMetrics) -> Rect {
    let (width, height) = (metrics.scale(360), metrics.scale(100));
    Rect::new(
        (metrics.screen.width - width) / 2,
        metrics.screen.height * 3 / 5,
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
    pub fn detail_area(metrics: &ScreenMetrics) -> Rect {
        Rect::new(
            0,
            metrics.screen.height / 2,
            metrics.screen.width,
            metrics.scale(80),
        )
    }

    pub fn draw_detail(&self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        let area = Self::detail_area(&metrics);
        canvas.fill(area, crate::canvas::WHITE);
        let style = context.style(34).ink(crate::canvas::DARK);
        context.fonts.label_centred(
            canvas,
            &self.detail,
            style,
            metrics.screen.width / 2,
            area.y + metrics.scale(52),
        );
    }
}

impl Screen for Busy {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        top_bar(canvas, context, "Kashkol", metrics.scale(36), false);
        if self.close {
            let close = button_node(close_area(&metrics), "Close", false);
            components(canvas, context, vec![close]);
        }
        let style = context.style(44);
        // Lines ending where the detail begins.
        let bottom = Self::detail_area(&metrics).y;
        context.fonts.paragraph(
            canvas,
            &self.message,
            style,
            (metrics.margin(), bottom - metrics.scale(200)),
            (metrics.screen.width - 2 * metrics.margin(), bottom),
            true,
        );
        self.draw_detail(canvas, context);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if exit_area(&context.metrics).contains(x, y) {
            ScreenRequest::Exit
        } else if self.close && close_area(&context.metrics).contains(x, y) {
            ScreenRequest::Back
        } else {
            ScreenRequest::Nothing
        }
    }
}
