//! What the screens about the open book share: the status line, the title
//! bar, the tabs and a list of equal rows of which only
//! those on screen are built.

use ui::canvas::{Rect as Area, WHITE};
use ui::icons::{self, Icon, Shape};
use ui::parts::{TitleButton, title_nodes};
use ui::scroll;
use ui::size;
use ui::widgets::{Kind, Node, Row, ScreenSize, StatusBar};

use crate::clock::{clock_and_date, now};
use crate::device::hardware::battery;
use crate::layout::ScreenMetrics;
use crate::screens::nodes::Build;
use crate::screens::{Context, STATUS};

/// Where a list starts under the title, and under the tabs.
pub(super) const UNDER_TITLE: i32 = STATUS + size::height::TITLE_BAR;
pub(super) const UNDER_TABS: i32 = UNDER_TITLE + size::height::ROW;

pub(super) fn screen_size(metrics: &ScreenMetrics) -> ScreenSize {
    let shape = metrics.screen;
    ScreenSize::new(shape.width, shape.height, shape.dpi)
}

/// The bars of the Wi-Fi sign where the strength is not shown.
pub(super) const FULL_BARS: i64 = 3;

/// A white screen with the status line.
fn blank<T: Copy>(context: &mut Context) -> Build<T> {
    let screen = screen_size(&context.metrics);
    let status = status_bar(context);
    let mut b = Build::new(screen, 0);
    let whole = Area::new(0, 0, screen.width, screen.height);
    b.nodes.push(Node::new(whole, Kind::Fill(WHITE)));
    let line = Area::new(0, 0, screen.width, screen.s(STATUS));
    b.nodes.push(Node::new(line, Kind::Status(status)));
    b
}

/// What the status line says now.
pub(super) fn status_bar(context: &Context) -> StatusBar {
    let (time, _) = clock_and_date(now(), &context.shared.settings);
    let charge = battery();
    let (percent, charging) = charge.unwrap_or((0, false));
    StatusBar {
        time,
        date: None,
        wifi: icons::wifi(context.shared.wifi, false, false, FULL_BARS),
        battery: charge.map_or_else(String::new, |(p, _)| format!("{p}%")),
        battery_icon: icons::battery(i64::from(percent), charging),
    }
}

/// A screen with a title and a button that closes it, at the right.
pub(super) fn page<T: Copy>(context: &mut Context, text: &str, close: T) -> Build<T> {
    let mut b = blank(context);
    let y = b.screen.s(STATUS);
    let (cross, words) = title_nodes(b.screen, y, text, Some(TitleButton::Close), 0);
    b.nodes.push(words);
    if let Some(cross) = cross {
        b.taps.push((cross.area, close));
        b.nodes.push(cross);
    }
    b
}

/// The row of tabs under the title, each with its icon; `on` is the one shown.
pub(super) fn tabs<T: Copy>(b: &mut Build<T>, tabs: &[(&str, &'static Shape, T)], on: usize) {
    let names: Vec<_> = tabs.iter().map(|t| (t.0, Some(Icon(t.1)))).collect();
    b.tabs(&names, on, UNDER_TITLE, |i| tabs[i].2);
}

/// A list of `count` rows, each `each` high, from `from` to the foot.
#[derive(Clone, Copy)]
pub(super) struct List {
    pub(super) from: i32,
    pub(super) each: i32,
    pub(super) count: usize,
}

impl List {
    fn measure(&self, screen: ScreenSize) -> (Vec<i32>, i32) {
        let each = screen.s(self.each).max(1);
        (vec![each; self.count], screen.height - screen.s(self.from))
    }

    /// How many rows a screenful holds.
    pub(super) fn fit(&self, screen: ScreenSize) -> usize {
        ((screen.height - screen.s(self.from)) / screen.s(self.each).max(1)).max(1) as usize
    }

    /// The first row a screenful on or back.
    pub(super) fn turned(&self, screen: ScreenSize, top: usize, on: bool) -> usize {
        let (heights, view) = self.measure(screen);
        if on {
            scroll::down(&heights, view, top)
        } else {
            scroll::up(&heights, view, top)
        }
    }

    /// Lays the rows on screen, each made by `row` with how far it is set in,
    /// and the scroll bar. `top` is pulled back if the list grew shorter.
    pub(super) fn lay<T: Copy>(
        &self,
        b: &mut Build<T>,
        top: &mut usize,
        mut row: impl FnMut(usize) -> (Row, i32),
        tap: impl Fn(usize) -> T,
        scrolled: impl Fn(usize) -> T,
    ) {
        let screen = b.screen;
        let (heights, view) = self.measure(screen);
        *top = (*top).min(scroll::last_top(&heights, view));
        let each = screen.s(self.each).max(1);
        let mut y = screen.s(self.from);
        let end = self.count.min(*top + self.fit(screen));
        for i in *top..end {
            let (row, inset) = row(i);
            let (side, inset) = (screen.s(size::MARGIN), screen.s(inset));
            let x = if row.rtl { side } else { side + inset };
            let area = Area::new(x, y, screen.width - 2 * side - inset, each);
            b.nodes.push(Node::new(area, Kind::Row(row)));
            b.taps.push((area, tap(i)));
            y += each;
        }
        let wide = screen.s(size::MARGIN);
        let column = Area::new(screen.width - wide, screen.s(self.from), wide, view);
        for node in scroll::nodes(screen, column, &heights, view, *top) {
            if let Some((reach, to)) = scroll::reach(screen, &node) {
                b.taps.push((reach, scrolled(to)));
            }
            b.nodes.push(node);
        }
    }
}
