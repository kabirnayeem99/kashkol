//! Where the app's lines of text go. The `ui` crate shapes and draws them, and
//! the app's own styles are made with [`Style::own`].

pub use ui::text::{Fonts, Line, Style, Weight};

use crate::canvas::Canvas;
use crate::screens::draw_with_ui;

/// The height of a line, in sizes, that no script goes below
const LEAST_LINE_HEIGHT: f32 = 1.4;

/// Places text on the app's canvas.
pub trait Placing {
    /// Draws a shaped line with its left end at `x`, on `baseline`.
    fn paint(&mut self, canvas: &mut Canvas, line: &Line, x: f32, baseline: f32, style: Style);

    /// Draws wrapped lines inside `x..x+width`, starting at `y`, and returns
    /// the bottom. Lines that would pass `bottom` are left out. Right-to-left
    /// lines hug the right edge unless centred.
    fn paragraph(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        style: Style,
        at: (i32, i32),
        within: (i32, i32),
        centred: bool,
    ) -> i32;

    /// As [`Placing::paragraph`], limited to a number of lines rather than by a
    /// height, which suits scripts whose lines differ in height.
    fn paragraph_lines(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        style: Style,
        at: (i32, i32),
        within: (i32, usize),
        centred: bool,
    ) -> i32;

    /// One line with its left end at `x`, its baseline at `y`.
    fn label(&mut self, canvas: &mut Canvas, text: &str, style: Style, x: i32, y: i32);

    fn label_centred(&mut self, canvas: &mut Canvas, text: &str, style: Style, x: i32, y: i32);
}

impl Placing for Fonts {
    fn paint(&mut self, canvas: &mut Canvas, line: &Line, x: f32, baseline: f32, style: Style) {
        draw_with_ui(canvas, self, |canvas, fonts| {
            fonts.draw(canvas, line, x, baseline, style);
        });
    }

    fn paragraph(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        style: Style,
        (x, y): (i32, i32),
        (width, bottom): (i32, i32),
        centred: bool,
    ) -> i32 {
        let height = (bottom - y).max(0) as f32 + 1.0;
        let room = (height / (style.px * LEAST_LINE_HEIGHT)) as usize;
        let mut lines = self.wrap(text, style, width as f32, room);
        // Some scripts need taller lines: wrap again to what fits, so that the
        // last one shown ends with the ellipsis.
        let mut total = 0.0;
        let fitting = lines
            .iter()
            .take_while(|line| {
                total += line.height;
                total <= height
            })
            .count();
        if fitting < lines.len() {
            lines = self.wrap(text, style, width as f32, fitting);
        }
        stack(self, canvas, &lines, style, (x, y), width, centred)
    }

    fn paragraph_lines(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        style: Style,
        at: (i32, i32),
        (width, max_lines): (i32, usize),
        centred: bool,
    ) -> i32 {
        let lines = self.wrap(text, style, width as f32, max_lines);
        stack(self, canvas, &lines, style, at, width, centred)
    }

    fn label(&mut self, canvas: &mut Canvas, text: &str, style: Style, x: i32, y: i32) {
        let line = self.single(text, style);
        self.paint(canvas, &line, x as f32, y as f32, style);
    }

    fn label_centred(&mut self, canvas: &mut Canvas, text: &str, style: Style, x: i32, y: i32) {
        let line = self.single(text, style);
        self.paint(canvas, &line, x as f32 - line.width / 2.0, y as f32, style);
    }
}

/// Lines one under the other, each as high as its script needs.
fn stack(
    fonts: &mut Fonts,
    canvas: &mut Canvas,
    lines: &[Line],
    style: Style,
    (x, y): (i32, i32),
    width: i32,
    centred: bool,
) -> i32 {
    let mut top = y as f32;
    for line in lines {
        let left = x as f32
            + match (centred, line.rtl) {
                (true, _) => (width as f32 - line.width) / 2.0,
                (false, true) => width as f32 - line.width,
                (false, false) => 0.0,
            };
        fonts.paint(canvas, line, left, top + line.ascent, style);
        top += line.height;
    }
    top.ceil() as i32
}
