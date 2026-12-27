//! A screen draws itself onto the canvas and reacts to taps and swipes. A reading
//! screen is another implementation: it copies its page's 8-bit grey picture
//! with `Canvas::image` and needs nothing from the library screen.

pub mod busy;
pub mod details;
pub mod library;
pub mod test_page;
pub mod untested;

use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::layout::Layout;
use crate::library::Library;
use crate::text::{Fonts, Style};

/// How the panel should show a new picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// Quick, for scrolling and filling in covers.
    Partial,
    /// Flashing, clears ghosts.
    Full,
}

/// What a touch asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Redraw(Refresh),
    /// Show the details of this book.
    Open(usize),
    Test,
    Back,
    Exit,
}

/// Facts shown on the test page.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub mode: String,
    pub memory: String,
    pub screen: String,
    pub start_ms: Option<u64>,
    pub first_screen_ms: Option<u64>,
    pub scroll_ms: Option<u64>,
    pub full_ms: Option<u64>,
    pub touch: Option<(i32, i32)>,
}

pub struct Context<'a> {
    pub fonts: &'a mut Fonts,
    pub library: &'a mut Library,
    pub stats: &'a Stats,
    pub layout: Layout,
}

impl Context<'_> {
    /// A text style whose size is given for 300 ppi.
    pub fn style(&self, px: i32) -> Style {
        Style::new(self.layout.scale(px) as f32)
    }
}

pub trait Screen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context);
    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome;

    fn swipe(&mut self, _dy: i32, _context: &mut Context) -> Outcome {
        Outcome::Nothing
    }

    /// Whether there is deferred work.
    fn busy(&self) -> bool {
        false
    }

    /// Does one small piece of deferred work and draws its result.
    fn work(&mut self, _canvas: &mut Canvas, _context: &mut Context) {}
}

/// The Exit button, at the top right of every screen.
pub fn exit_area(layout: &Layout) -> Rect {
    let s = |v| layout.scale(v);
    Rect::new(layout.key.width - s(180), s(18), s(156), s(74))
}

/// The Back button, at the top left.
pub fn back_area(layout: &Layout) -> Rect {
    let s = |v| layout.scale(v);
    Rect::new(s(12), s(18), s(120), s(74))
}

pub fn button(canvas: &mut Canvas, context: &mut Context, area: Rect, label: &str) {
    canvas.fill(area, WHITE);
    canvas.frame(area, context.layout.scale(3).max(1), BLACK);
    let style = context.style(34).bold();
    context.fonts.label_centred(
        canvas,
        label,
        style,
        area.x + area.w / 2,
        area.y + area.h / 2 + context.layout.scale(12),
    );
}

/// A button showing an arrow that points back.
pub fn back_arrow(canvas: &mut Canvas, layout: &Layout) {
    let area = back_area(layout);
    let s = |v| layout.scale(v);
    let (x, y) = (area.x + s(30), area.y + area.h / 2);
    canvas.frame(area, s(3).max(1), BLACK);
    canvas.fill(Rect::new(x, y - s(3), s(60), s(6).max(1)), BLACK);
    for step in 0..s(22) {
        for side in [-1, 1] {
            canvas.fill(
                Rect::new(x + step, y + side * step - s(3), s(5).max(1), s(6).max(1)),
                BLACK,
            );
        }
    }
}

/// The title bar with the Exit button every screen carries.
pub fn header(canvas: &mut Canvas, context: &mut Context, title: &str, left: i32) {
    let layout = context.layout;
    let style = context.style(44).bold();
    context
        .fonts
        .label(canvas, title, style, left, layout.scale(70));
    button(canvas, context, exit_area(&layout), "Exit");
    canvas.fill(
        Rect::new(0, layout.header() - 4, layout.key.width, 2),
        BLACK,
    );
}
