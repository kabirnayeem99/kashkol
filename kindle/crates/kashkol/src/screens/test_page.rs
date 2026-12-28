//! What can only be learned on the device: screen facts, timings and touch.

use crate::canvas::{BLACK, Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::{
    Context, Refresh, Screen, ScreenRequest, back_area, button_node, components, top_bar,
};
use crate::text::Placing;

#[derive(Default)]
pub struct TestPage;

fn full_area(metrics: &ScreenMetrics) -> Rect {
    let s = |v| metrics.scale(v);
    Rect::new(s(36), s(760), s(360), s(80))
}

fn ms(value: Option<u64>) -> String {
    value.map_or_else(|| "not measured yet".into(), |v| format!("{v} ms"))
}

impl Screen for TestPage {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let stats = context.facts;
        top_bar(canvas, context, "Test page", s(160), true);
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
        let style = context.style(30);
        for (row, line) in lines.iter().enumerate() {
            let y = metrics.header() + s(70) + row as i32 * s(58);
            context.fonts.label(canvas, line, style, s(36), y);
        }
        let full = button_node(full_area(&metrics), "Full refresh", false);
        components(canvas, context, vec![full]);
        // The 16 greys.
        let step = (metrics.screen.width - s(72)) / 16;
        for level in 0..16 {
            let x = s(36) + level * step;
            canvas.fill(Rect::new(x, s(900), step, s(100)), (level * 17) as u8);
        }
        canvas.frame(Rect::new(s(36), s(900), 16 * step, s(100)), 2, BLACK);
        let style = context.style(40);
        context.fonts.label(
            canvas,
            "বাংলা: ক্ষুদ্র কর্ণফুলী   اردو: کتابوں کی دنیا",
            style,
            s(36),
            s(1100),
        );
        if let Some((x, y)) = stats.touch {
            canvas.dot(x, y, s(12), BLACK);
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
