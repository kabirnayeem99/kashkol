//! What can only be learned on the device: screen facts, timings and touch.

use ui::size::line;

use crate::canvas::{BLACK, Canvas, Rect};
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::screens::{Context, Screen, ScreenRequest, back_area, button_node, components, top_bar};
use crate::text::Placing;

/// Design pixels: the margin, the title's start, the facts, the button, the
/// strip of greys, the sample of the other scripts and the touched dot.
const MARGIN: i32 = 36;
const TITLE_LEFT: i32 = 160;
const FACTS_DOWN: i32 = 70;
const FACT_APART: i32 = 58;
const FACT_TEXT: i32 = 30;
const BUTTON: (i32, i32, i32) = (760, 360, 80);
const GREYS_TOP: i32 = 900;
const GREYS_HIGH: i32 = 100;
const SCRIPTS_TOP: i32 = 1100;
const SCRIPTS_TEXT: i32 = 40;
const DOT: i32 = 12;
/// The display's greys, and the step between two of 8 bits.
const GREYS: i32 = 16;
const GREY_STEP: i32 = u8::MAX as i32 / (GREYS - 1);

#[derive(Default)]
pub struct TestPage;

fn full_area(metrics: &ScreenMetrics) -> Rect {
    let s = |v| metrics.scale(v);
    let (top, wide, high) = BUTTON;
    Rect::new(s(MARGIN), s(top), s(wide), s(high))
}

fn ms(value: Option<u64>) -> String {
    value.map_or_else(|| "not measured yet".into(), |v| format!("{v} ms"))
}

impl Screen for TestPage {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let stats = context.facts;
        top_bar(canvas, context, "Test page", s(TITLE_LEFT), true);
        let touch = stats
            .touch
            .map_or_else(|| "none yet".into(), |(x, y)| format!("{x}, {y}"));
        let lines = [
            format!("Start mode: {}", stats.mode),
            format!("Memory: {}", stats.memory),
            format!("Start to first screen: {}", ms(stats.start_ms)),
            format!("First screen (app): {}", ms(stats.first_screen_ms)),
            format!("Last scroll: {}", ms(stats.scroll_ms)),
            format!("Last full refresh: {}", ms(stats.full_ms)),
            format!("Screen: {}", stats.screen),
            format!("Last touch: {touch}"),
            "Tap the corners: the dot must be under your finger.".to_owned(),
        ];
        let style = context.style(FACT_TEXT);
        for (row, line) in lines.iter().enumerate() {
            let y = metrics.header() + s(FACTS_DOWN) + row as i32 * s(FACT_APART);
            context.fonts.label(canvas, line, style, s(MARGIN), y);
        }
        let full = button_node(full_area(&metrics), "Full refresh", false);
        components(canvas, context, vec![full]);
        let step = (metrics.screen.width - 2 * s(MARGIN)) / GREYS;
        let (top, high) = (s(GREYS_TOP), s(GREYS_HIGH));
        for level in 0..GREYS {
            let x = s(MARGIN) + level * step;
            canvas.fill(Rect::new(x, top, step, high), (level * GREY_STEP) as u8);
        }
        let strip = Rect::new(s(MARGIN), top, GREYS * step, high);
        canvas.frame(strip, line::THIN, BLACK);
        let style = context.style(SCRIPTS_TEXT);
        context.fonts.label(
            canvas,
            "বাংলা: ক্ষুদ্র কর্ণফুলী   اردو: کتابوں کی دنیا",
            style,
            s(MARGIN),
            s(SCRIPTS_TOP),
        );
        if let Some((x, y)) = stats.touch {
            canvas.dot(x, y, s(DOT), BLACK);
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let metrics = context.metrics;
        if back_area(&metrics).contains(x, y) {
            ScreenRequest::Back
        } else if full_area(&metrics).contains(x, y) {
            ScreenRequest::Redraw(Refresh::Full)
        } else {
            ScreenRequest::Redraw(Refresh::Partial)
        }
    }
}
