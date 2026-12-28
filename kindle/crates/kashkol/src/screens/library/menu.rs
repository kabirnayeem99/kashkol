//! The menu of the three dots, and the box under the sort button.

use reading_data::LibraryView;
use ui::icons;
use ui::widgets::{Kind, Node};

use super::{rounded, theirs, words};
use crate::canvas::{BLACK, Canvas, LIGHT, Rect, WHITE};
use crate::layout::Layout;
use crate::screens::{Context, Outcome, Screen, components, with_ui};
use crate::view::SORTS;

/// The entries of the menu, as `ui` draws it.
pub fn menu_entries() -> [&'static str; 4] {
    ["Highlights", "Statistics", "Get books", "Exit Kashkol"]
}

/// Where the entry `at` is.
pub fn menu_row(layout: &Layout, at: usize) -> Rect {
    let width = layout.scale(640);
    Rect::new(
        layout.key.width - width - layout.scale(24),
        layout.scale(196 + 4) + at as i32 * layout.scale(112),
        width,
        layout.scale(112),
    )
}

/// The box under the sort button, drawn like the menu.
pub struct SortMenu {
    pub(super) button: Rect,
}

impl SortMenu {
    /// Under the button at `button`, moved in where it would leave the screen.
    pub fn whole(layout: &Layout, button: Rect) -> Rect {
        let s = |v| layout.scale(v);
        let (width, height) = (s(560), s(112) * (SORTS.len() as i32 + 1) + s(8));
        let x = (layout.key.width - s(24) - width).max(s(12));
        let under = button.y + s(116);
        let y = under.min(layout.key.height - height - s(12)).max(s(12));
        Rect::new(x, y, width, height)
    }

    /// Where the order `at` of [`SORTS`] is.
    pub fn row(layout: &Layout, button: Rect, at: usize) -> Rect {
        let whole = Self::whole(layout, button);
        Rect::new(
            whole.x,
            whole.y + layout.scale(4) + (at as i32 + 1) * layout.scale(112),
            whole.w,
            layout.scale(112),
        )
    }

    /// The half of the first row that says Grid, or List.
    pub fn view_half(layout: &Layout, button: Rect, view: LibraryView) -> Rect {
        let whole = Self::whole(layout, button);
        let half = whole.w / 2;
        let x = whole.x + if view == LibraryView::List { half } else { 0 };
        Rect::new(x, whole.y + layout.scale(4), half, layout.scale(112))
    }
}

const VIEWS: [(LibraryView, &str); 2] = [(LibraryView::Grid, "Grid"), (LibraryView::List, "List")];

impl Screen for SortMenu {
    // All of it takes taps: one beside the box closes it.
    fn area(&self, layout: &Layout) -> Option<Rect> {
        Some(Rect::new(0, 0, layout.key.width, layout.key.height))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let whole = Self::whole(&layout, self.button);
        let panel = Kind::Panel {
            radius: s(36),
            border: s(4).max(1),
            ink: BLACK,
        };
        components(canvas, context, vec![Node::new(theirs(whole), panel)]);
        for (view, label) in VIEWS {
            let half = Self::view_half(&layout, self.button, view);
            let chosen = context.shared.settings.library_view == view;
            if chosen {
                let pill = Rect::new(half.x + s(16), half.y + s(16), half.w - s(32), s(80));
                rounded(canvas, context, pill, pill.h / 2, BLACK);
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
            let row = Self::row(&layout, self.button, at);
            let current = *sort == context.library.shelf.sort;
            let style = context.style(40);
            let style = if current { style.bold() } else { style };
            words(canvas, context, label, style, row.x + s(40), row);
            if current {
                let (x, y) = (row.x + row.w - s(84), row.y + row.h / 2);
                let at = |dx: i32, dy: i32| ((x + s(dx)) as f32, (y + s(dy)) as f32);
                let tick = [at(0, 2), at(12, 14), at(36, -12)];
                let wide = s(6).max(2) as f32;
                with_ui(canvas, context.fonts, |c, _| {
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

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        for (view, _) in VIEWS {
            if Self::view_half(&layout, self.button, view).contains(x, y) {
                context.shared.settings.library_view = view;
                context.shared.save_settings();
                return Outcome::Home;
            }
        }
        let chosen =
            (0..SORTS.len()).find(|&at| Self::row(&layout, self.button, at).contains(x, y));
        if let Some(at) = chosen {
            context.library.shelf.set_sort(SORTS[at].0);
        }
        // A tap beside the box closes it and changes nothing. After a choice
        // the grid is drawn anew, not put back as it was.
        match chosen {
            Some(_) => Outcome::Home,
            None if Self::whole(&layout, self.button).contains(x, y) => Outcome::Nothing,
            None => Outcome::Back,
        }
    }
}
