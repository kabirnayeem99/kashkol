//! What a screen that needs the whole book shows while the second process of
//! [`crate::layout_job`] still lays it out, or after it failed.

use std::path::PathBuf;

use ui::icons::{self, Icon};
use ui::parts::Build;

use crate::canvas::Canvas;
pub use crate::layout_job::{Job, LAY_OUT, Order, Prepared, STILL, clear, lay_out};
use crate::screens::busy::Busy;
use crate::screens::{
    Context, LayoutState, Screen, ScreenRequest, ShownBook, back_area, button_node, components,
    exit_area, inbook, top_bar,
};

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
/// Where the sign over the words starts.
const EMPTY_TOP: i32 = 380;
/// The button is wider than a closing one by this part of it on each side.
const WIDER_BY: i32 = 4;

impl Screen for Whole {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        top_bar(canvas, context, "", 0, true);
        let area = crate::screens::busy::close_area(&metrics);
        let wide = crate::canvas::Rect::new(
            area.x - area.w / WIDER_BY,
            area.y,
            area.w + 2 * (area.w / WIDER_BY),
            area.h,
        );
        let mut b: Build<()> = Build::new(inbook::screen_size(&metrics), 0);
        let needs = "This needs the whole book.";
        b.empty(Some(Icon(&icons::INFO)), needs, "", EMPTY_TOP);
        let mut open = button_node(wide, OPEN_WHOLE, false);
        open.icon = Some(Icon(&icons::BOOK));
        b.nodes.push(open);
        components(canvas, context, b.nodes);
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
