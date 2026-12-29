//! The menu of the three dots, and the box under the sort button.

use reading_data::LibraryView;
use ui::icons;
use ui::widgets::{Kind, Node, corner};

use super::{rounded, theirs, words};
use crate::canvas::{BLACK, Canvas, LIGHT, Rect, WHITE};
use crate::layout::ScreenMetrics;
use crate::screens::{Context, Screen, ScreenRequest, components, draw_with_ui};
use crate::view::SORTS;

/// The entries of the menu, as `ui` draws it.
pub fn menu_entries() -> [&'static str; 4] {
    ["Highlights", "Statistics", "Get books", "Exit Kashkol"]
}

/// Where the entry `at` is.
pub fn menu_row(metrics: &ScreenMetrics, at: usize) -> Rect {
    let width = metrics.scale(640);
    Rect::new(
        metrics.screen.width - width - metrics.scale(24),
        metrics.scale(196 + 4) + at as i32 * metrics.scale(112),
        width,
        metrics.scale(112),
    )
}

/// The box under the sort button, drawn like the menu.
pub struct SortMenu {
    pub(super) button: Rect,
}

impl SortMenu {
    /// Under the button at `button`, moved in where it would leave the screen.
    pub fn whole(metrics: &ScreenMetrics, button: Rect) -> Rect {
        let s = |v| metrics.scale(v);
        let (width, height) = (s(560), s(112) * (SORTS.len() as i32 + 1) + s(8));
        let x = (metrics.screen.width - s(24) - width).max(s(12));
        let under = button.y + s(116);
        let y = under.min(metrics.screen.height - height - s(12)).max(s(12));
        Rect::new(x, y, width, height)
    }

    /// Where the order `at` of [`SORTS`] is.
    pub fn row(metrics: &ScreenMetrics, button: Rect, at: usize) -> Rect {
        let whole = Self::whole(metrics, button);
        Rect::new(
            whole.x,
            whole.y + metrics.scale(4) + (at as i32 + 1) * metrics.scale(112),
            whole.w,
            metrics.scale(112),
        )
    }

    /// The half of the first row that says Grid, or List.
    pub fn view_half(metrics: &ScreenMetrics, button: Rect, view: LibraryView) -> Rect {
        let whole = Self::whole(metrics, button);
        let half = whole.w / 2;
        let x = whole.x + if view == LibraryView::List { half } else { 0 };
        Rect::new(x, whole.y + metrics.scale(4), half, metrics.scale(112))
    }
}

const VIEWS: [(LibraryView, &str); 2] = [(LibraryView::Grid, "Grid"), (LibraryView::List, "List")];

impl Screen for SortMenu {
    // All of it takes taps: one beside the box closes it.
    fn area(&self, metrics: &ScreenMetrics) -> Option<Rect> {
        Some(Rect::new(0, 0, metrics.screen.width, metrics.screen.height))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let whole = Self::whole(&metrics, self.button);
        let panel = Kind::Box {
            radius: s(corner::BOX),
            border: s(4).max(1),
            ink: BLACK,
        };
        components(canvas, context, vec![Node::new(theirs(whole), panel)]);
        for (view, label) in VIEWS {
            let half = Self::view_half(&metrics, self.button, view);
            let chosen = context.shared.settings.library_view == view;
            if chosen {
                let pill = Rect::new(half.x + s(16), half.y + s(16), half.w - s(32), s(80));
                rounded(canvas, context, pill, s(corner::BUTTON), BLACK);
            }
            let style = context.style(40).ink(if chosen { WHITE } else { BLACK });
            let style = if chosen { style.bold() } else { style };
            let wide = context.fonts.single(label, style).width.ceil() as i32;
            words(
                canvas,
                context,
                label,
                style,
                half.x + (half.w - wide) / 2,
                half,
            );
        }
        for (at, (sort, label, _)) in SORTS.iter().enumerate() {
            let row = Self::row(&metrics, self.button, at);
            let current = *sort == context.covers.library.sort;
            let style = context.style(40);
            let style = if current { style.bold() } else { style };
            words(canvas, context, label, style, row.x + s(40), row);
            if current {
                let (x, y) = (row.x + row.w - s(84), row.y + row.h / 2);
                let at = |dx: i32, dy: i32| ((x + s(dx)) as f32, (y + s(dy)) as f32);
                let tick = [at(0, 2), at(12, 14), at(36, -12)];
                let wide = s(6).max(2) as f32;
                draw_with_ui(canvas, context.fonts, |c, _| {
                    icons::Painter::default().line_in(c, &tick, wide, BLACK);
                });
            }
            {
                let thick = s(4).max(1);
                let line = Rect::new(row.x + thick, row.y, row.w - 2 * thick, thick);
                canvas.fill(line, LIGHT);
            }
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let metrics = context.metrics;
        for (view, _) in VIEWS {
            if Self::view_half(&metrics, self.button, view).contains(x, y) {
                context.shared.settings.library_view = view;
                context.shared.save_settings();
                return ScreenRequest::Home;
            }
        }
        let chosen =
            (0..SORTS.len()).find(|&at| Self::row(&metrics, self.button, at).contains(x, y));
        if let Some(at) = chosen {
            context.covers.library.set_sort(SORTS[at].0);
        }
        // A tap beside the box closes it and changes nothing. After a choice
        // the grid is drawn anew, not put back as it was.
        match chosen {
            Some(_) => ScreenRequest::Home,
            None if Self::whole(&metrics, self.button).contains(x, y) => ScreenRequest::Nothing,
            None => ScreenRequest::Back,
        }
    }
}
