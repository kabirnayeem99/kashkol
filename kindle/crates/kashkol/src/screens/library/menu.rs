//! The menu of the three dots, and the box under the sort button.

use reading_data::LibraryView;
use ui::icons::{self, Icon};
use ui::size;
use ui::widgets::{Kind, Node, corner};

use super::{rounded, theirs, words};
use crate::canvas::{BLACK, Canvas, LIGHT, Rect, WHITE};
use crate::layout::ScreenMetrics;
use crate::screens::{Context, Screen, ScreenRequest, components};
use crate::view::SORTS;

/// The menu of the dots: its width, its room to the right edge, its top and
/// the height of an entry.
const MENU_WIDE: i32 = 640;
const MENU_FROM_RIGHT: i32 = 24;
const MENU_TOP: i32 = 196;
const ENTRY_HIGH: i32 = 112;
/// The box's line.
const BORDER: i32 = size::line::RULE;
/// The box under the sort button: its width, how far under the button's top
/// it starts and the least room to the screen's edges.
const SORT_WIDE: i32 = 560;
const SORT_UNDER: i32 = 116;
const SORT_AWAY: i32 = 12;
/// The pill behind "Grid" or "List": its room in the half and its height.
const PILL_IN: i32 = size::space::S;
const PILL_HIGH: i32 = 80;

/// How many the menu has.
const ENTRIES: usize = 4;

/// The entries of the menu, as `ui` draws it.
pub fn menu_entries() -> [&'static str; ENTRIES] {
    ["Highlights", "Statistics", "Get books", "Exit Kashkol"]
}

/// Where the entry `at` is.
pub fn menu_row(metrics: &ScreenMetrics, at: usize) -> Rect {
    let width = metrics.scale(MENU_WIDE);
    Rect::new(
        metrics.screen.width - width - metrics.scale(MENU_FROM_RIGHT),
        metrics.scale(MENU_TOP + BORDER) + at as i32 * metrics.scale(ENTRY_HIGH),
        width,
        metrics.scale(ENTRY_HIGH),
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
        let rows = SORTS.len() as i32 + 1;
        let (width, height) = (s(SORT_WIDE), s(ENTRY_HIGH) * rows + s(2 * BORDER));
        let x = (metrics.screen.width - s(MENU_FROM_RIGHT) - width).max(s(SORT_AWAY));
        let under = button.y + s(SORT_UNDER);
        let y = under
            .min(metrics.screen.height - height - s(SORT_AWAY))
            .max(s(SORT_AWAY));
        Rect::new(x, y, width, height)
    }

    /// Where the order `at` of [`SORTS`] is.
    pub fn row(metrics: &ScreenMetrics, button: Rect, at: usize) -> Rect {
        let whole = Self::whole(metrics, button);
        Rect::new(
            whole.x,
            whole.y + metrics.scale(BORDER) + (at as i32 + 1) * metrics.scale(ENTRY_HIGH),
            whole.w,
            metrics.scale(ENTRY_HIGH),
        )
    }

    /// The half of the first row that says Grid, or List.
    pub fn view_half(metrics: &ScreenMetrics, button: Rect, view: LibraryView) -> Rect {
        let whole = Self::whole(metrics, button);
        let half = whole.w / 2;
        let x = whole.x + if view == LibraryView::List { half } else { 0 };
        let top = whole.y + metrics.scale(BORDER);
        Rect::new(x, top, half, metrics.scale(ENTRY_HIGH))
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
            border: s(BORDER).max(1),
            ink: BLACK,
        };
        components(canvas, context, vec![Node::new(theirs(whole), panel)]);
        for (view, label) in VIEWS {
            let half = Self::view_half(&metrics, self.button, view);
            let chosen = context.shared.settings.library_view == view;
            if chosen {
                let inside = s(PILL_IN);
                let width = half.w - 2 * inside;
                let pill = Rect::new(half.x + inside, half.y + inside, width, s(PILL_HIGH));
                rounded(canvas, context, pill, s(corner::BUTTON), BLACK);
            }
            let style = context
                .style(size::text::BODY)
                .ink(if chosen { WHITE } else { BLACK });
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
            let style = context.style(size::text::BODY);
            let style = if current { style.bold() } else { style };
            words(
                canvas,
                context,
                label,
                style,
                row.x + s(size::space::XL),
                row,
            );
            if current {
                let side = s(size::icon::CONTROL);
                let x = row.x + row.w - side - s(size::space::L);
                let area = Rect::new(x, row.y + (row.h - side) / 2, side, side);
                let tick = Kind::Icon(Icon(&icons::CHECK), side);
                components(canvas, context, vec![Node::new(theirs(area), tick)]);
            }
            {
                let thick = s(BORDER).max(1);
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
