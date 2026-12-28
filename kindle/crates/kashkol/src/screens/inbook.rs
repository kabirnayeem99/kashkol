//! What the screens about the open book share: the status line, the title
//! with its close button, the tabs and a list of equal rows of which only
//! those on screen are built.

use ui::canvas::{BLACK, PALE, Rect as Area, WHITE};
use ui::icons::{self, Icon, Shape};
use ui::scroll;
use ui::widgets::{Act, Kind, Node, Row, ScreenSize, StatusBar};

use crate::layout::ScreenMetrics;
use crate::screens::nodes::Build;
use crate::screens::settings::{battery, clock_and_date, now};
use crate::screens::toolbar::RIGHT_TO_LEFT;
use crate::screens::{Context, STATUS};

/// Heights in the design's measure.
const TITLE: i32 = 112;
const TABS: i32 = 110;
/// Where each tab's word is, and how wide, as drawn in the design.
const WORDS: [(i32, i32); 3] = [(60, 182), (293, 216), (560, 202)];
/// Where a list starts under the title, and under the tabs.
pub(super) const UNDER_TITLE: i32 = STATUS + TITLE;
pub(super) const UNDER_TABS: i32 = UNDER_TITLE + TABS;

pub(super) fn right_to_left(language: &str) -> bool {
    let language = language.split(['-', '_']).next().unwrap_or_default();
    RIGHT_TO_LEFT.contains(&language)
}

pub(super) fn screen_size(metrics: &ScreenMetrics) -> ScreenSize {
    let shape = metrics.screen;
    ScreenSize::new(shape.width, shape.height, shape.dpi)
}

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
        wifi: icons::wifi(context.shared.wifi, false, false, 3),
        battery: charge.map_or_else(String::new, |(p, _)| format!("{p}%")),
        battery_icon: icons::battery(i64::from(percent), charging),
    }
}

/// The title from `left` on, and a button at `at`.
fn title<T: Copy>(
    b: &mut Build<T>,
    text: &str,
    left: i32,
    (at, shape, tap): (i32, &'static Shape, T),
) {
    let screen = b.screen;
    let side = screen.s(106);
    let button = Area::new(screen.s(at), screen.s(STATUS + 3), side, side);
    let right = if button.x > screen.width / 2 {
        button.x
    } else {
        screen.width
    };
    let name = Area::new(
        screen.s(left),
        screen.s(STATUS),
        right - screen.s(left + 10),
        screen.s(TITLE),
    );
    let kind = Kind::Text {
        text: text.into(),
        px: 48,
        bold: true,
        centred: false,
        lines: 1,
    };
    b.nodes.push(Node::new(name, kind));
    b.nodes
        .push(Node::new(button, Kind::Icon(Icon(shape), screen.s(56))));
    b.taps.push((button, tap));
}

/// A screen with a title and a button that closes it, at the right.
pub(super) fn page<T: Copy>(context: &mut Context, text: &str, close: T) -> Build<T> {
    let mut b = blank(context);
    title(&mut b, text, 50, (948, &icons::CLOSE, close));
    b
}

/// The row of tabs under the title; `on` is the one shown.
pub(super) fn tabs<T: Copy>(b: &mut Build<T>, tabs: &[(&str, T)], on: usize) {
    for (i, (&(name, tap), (x, w))) in tabs.iter().zip(WORDS).enumerate() {
        // Room for the bold word, about the same middle.
        b.text(name, (x - 20, UNDER_TITLE, w + 40, 100), 40, i == on, true);
        if i == on {
            b.fill(x, UNDER_TITLE + 96, w, 10, BLACK);
        }
        // To halfway to the neighbours.
        b.taps
            .push((b.area(x - 26, UNDER_TITLE, w + 52, TABS), tap));
    }
    b.fill(0, UNDER_TABS - 4, 1072, 4, PALE);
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
            let (side, inset) = (screen.s(60), screen.s(inset));
            let x = if row.rtl { side } else { side + inset };
            let area = Area::new(x, y, screen.width - 2 * side - inset, each);
            b.nodes.push(Node::new(area, Kind::Row(row)));
            b.taps.push((area, tap(i)));
            y += each;
        }
        let wide = screen.s(60);
        let column = Area::new(screen.width - wide, screen.s(self.from), wide, view);
        for node in scroll::nodes(screen, column, &heights, view, *top) {
            if let Some(Act::Scroll { to, .. }) = node.act {
                // A finger is given more than the narrow margin.
                let reach = Area::new(
                    screen.width - screen.s(100),
                    node.area.y,
                    screen.s(100),
                    node.area.h,
                );
                b.taps.push((reach, scrolled(to)));
            }
            b.nodes.push(node);
        }
    }
}

/// A line of words in the middle of an empty list.
pub(super) fn nothing<T: Copy>(b: &mut Build<T>, words: &str) {
    b.text(words, (60, 560, 952, 80), 40, false, true);
}
