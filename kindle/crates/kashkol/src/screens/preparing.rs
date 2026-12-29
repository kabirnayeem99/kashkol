//! What a screen that needs the whole book shows while the second process of
//! [`crate::layout_job`] still lays it out, or after it failed.

use std::path::PathBuf;

use crate::canvas::{Canvas, DARK};
pub use crate::layout_job::{Job, LAY_OUT, Order, Prepared, STILL, clear, lay_out};
use crate::screens::busy::Busy;
use crate::screens::{
    Context, LayoutState, Screen, ScreenRequest, ShownBook, back_area, button_node, components,
    exit_area, top_bar,
};
use crate::text::Placing;

/// What is shown instead of a screen that needs the whole book, while there is
/// only a section of it.
pub(super) fn instead(book: &dyn ShownBook) -> Option<Box<dyn Screen>> {
    Some(match book.preparing()? {
        LayoutState::Running => Box::new(Busy::failure(STILL)),
        LayoutState::Failed => Box::new(Whole {
            book: book.path().to_owned(),
        }),
    })
}

/// Shown when the second process failed: the contents and the search need the
/// whole book, and here it can be opened.
pub struct Whole {
    pub book: PathBuf,
}

const OPEN_WHOLE: &str = "Open the whole book";

impl Screen for Whole {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        top_bar(canvas, context, "", 0, true);
        let style = context.style(36).ink(DARK);
        context.fonts.label_centred(
            canvas,
            "This needs the whole book.",
            style,
            metrics.screen.width / 2,
            metrics.screen.height * 2 / 5,
        );
        let area = crate::screens::busy::close_area(&metrics);
        let wide = crate::canvas::Rect::new(area.x - area.w / 4, area.y, area.w * 3 / 2, area.h);
        components(canvas, context, vec![button_node(wide, OPEN_WHOLE, false)]);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if crate::screens::busy::close_area(&context.metrics).contains(x, y) {
            ScreenRequest::ReadWhole(self.book.clone())
        } else if back_area(&context.metrics).contains(x, y) {
            ScreenRequest::Back
        } else if exit_area(&context.metrics).contains(x, y) {
            ScreenRequest::Exit
        } else {
            ScreenRequest::Nothing
        }
    }
}
