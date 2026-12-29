//! A short text for work that takes long enough to be noticed. It is drawn
//! once, and then only its second line when that changes: nothing moves.

use ui::icons::{self, Icon};
use ui::parts::{Build, sign};
use ui::size;

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::{
    Context, Screen, ScreenRequest, button_node, components, exit_area, inbook, top_bar,
};
use crate::text::Placing;

/// The button of a message: its size, and how far down the screen it is, in
/// fifths.
const CLOSE_WIDE: i32 = 360;
const CLOSE_HIGH: i32 = 100;
const CLOSE_FIFTHS: i32 = 3;
const FIFTHS: i32 = 5;
/// The line under the message: its height, its words and their baseline.
const DETAIL_HIGH: i32 = 80;
const DETAIL_BASELINE: i32 = 52;
/// The message, where its words start above the detail, and the sign over them.
const MESSAGE_PX: i32 = 44;
const MESSAGE_UP: i32 = 200;
const SIGN_UP: i32 = 350;
/// The title of the bar, this far from the left.
const TITLE_LEFT: i32 = size::text::MINOR;

pub struct Busy {
    pub message: String,
    /// The line below, such as a count.
    pub detail: String,
    /// Whether it can be closed, as after a failure.
    pub close: bool,
}

/// The button of a message that can be closed.
pub fn close_area(metrics: &ScreenMetrics) -> Rect {
    let (width, height) = (metrics.scale(CLOSE_WIDE), metrics.scale(CLOSE_HIGH));
    Rect::new(
        (metrics.screen.width - width) / 2,
        metrics.screen.height * CLOSE_FIFTHS / FIFTHS,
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
            metrics.scale(DETAIL_HIGH),
        )
    }

    pub fn draw_detail(&self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        let area = Self::detail_area(&metrics);
        canvas.fill(area, crate::canvas::WHITE);
        let style = context.style(size::text::CHIP).ink(crate::canvas::DARK);
        context.fonts.label_centred(
            canvas,
            &self.detail,
            style,
            metrics.screen.width / 2,
            area.y + metrics.scale(DETAIL_BASELINE),
        );
    }
}

impl Screen for Busy {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        top_bar(canvas, context, "Kashkol", metrics.scale(TITLE_LEFT), false);
        // A message to be closed tells of something; any other waits.
        let picture = if self.close {
            &icons::INFO
        } else {
            &icons::HOURGLASS
        };
        let screen = inbook::screen_size(&metrics);
        let mut b: Build<()> = Build::new(screen, 0);
        let top = Self::detail_area(&metrics).y - metrics.scale(SIGN_UP);
        let x = (size::PAGE - size::icon::LARGE) / 2;
        let y = top * size::PAGE / screen.width;
        b.picture(Icon(picture), x, y, size::icon::LARGE);
        if self.close {
            let mut close = button_node(close_area(&metrics), "Close", false);
            close.icon = sign("Close");
            b.nodes.push(close);
        }
        components(canvas, context, b.nodes);
        let style = context.style(MESSAGE_PX);
        // Lines ending where the detail begins.
        let bottom = Self::detail_area(&metrics).y;
        context.fonts.paragraph(
            canvas,
            &self.message,
            style,
            (metrics.margin(), bottom - metrics.scale(MESSAGE_UP)),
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
