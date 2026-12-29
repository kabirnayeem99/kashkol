//! The reading toolbar: the `ui` crate's bars at the top and bottom, over the
//! page, which stays as it is between them.

use ui::draw::{Refresh as Ink, Retained};
use ui::icons;
use ui::reading::{self, Tap};
use ui::widgets::{Act, Kind, Node, ScreenSize, StatusBar};

use crate::canvas::{Canvas, Rect};
use crate::clock::{clock_and_date, now};
use crate::device::hardware::battery;
use crate::layout::ScreenMetrics;
use crate::reader::toolbar_state::ToolbarState;
use crate::screens::inbook::FULL_BARS;
use crate::screens::{Context, draw_with_ui};

fn screen_size(metrics: &ScreenMetrics) -> ScreenSize {
    let shape = metrics.screen;
    ScreenSize::new(shape.width, shape.height, shape.dpi)
}

/// The parts of the screen the two bars cover.
pub fn areas(metrics: &ScreenMetrics) -> [Rect; 2] {
    let screen = screen_size(metrics);
    let (top, bottom) = (screen.s(reading::TOP_HIGH), screen.s(reading::BOTTOM_HIGH));
    [
        Rect::new(0, 0, screen.width, top),
        Rect::new(0, screen.height - bottom, screen.width, bottom),
    ]
}

/// What can be tapped on the toolbar as it was last drawn. The `ui` crate's
/// nodes cannot leave their thread, and a book is opened on another.
#[derive(Default)]
pub struct Targets {
    areas: Vec<(ui::canvas::Rect, Tap)>,
    rtl: bool,
}

impl Targets {
    fn of(nodes: &[Node], rtl: bool) -> Targets {
        let areas = nodes
            .iter()
            .filter_map(|node| match node.act {
                Some(Act::Reading(tap)) => Some((node.area, tap)),
                _ => None,
            })
            .collect();
        Targets { areas, rtl }
    }

    /// For a finger that came down on the position bar and was let go at `x`,
    /// perhaps beyond its end: the place to go to.
    pub fn slid(&self, from: (i32, i32), x: i32) -> Option<Tap> {
        let (area, _) = self
            .areas
            .iter()
            .find(|(area, tap)| matches!(tap, Tap::Seek(_)) && area.contains(from.0, from.1))?;
        self.hit(x.clamp(area.x, area.right() - 1), from.1)
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Tap> {
        let nodes: Vec<Node> = self
            .areas
            .iter()
            .map(|&(area, tap)| {
                let kind = match tap {
                    Tap::Seek(_) => Kind::Position {
                        at: None,
                        chapters: Vec::new().into(),
                        rtl: self.rtl,
                    },
                    _ => Kind::Hit,
                };
                Node::new(area, kind).act(Act::Reading(tap))
            })
            .collect();
        reading::hit(&nodes, x, y)
    }
}

/// Draws the toolbar over the page.
pub fn draw(canvas: &mut Canvas, context: &mut Context, state: &ToolbarState) -> Targets {
    let screen = screen_size(&context.metrics);
    let (time, date) = clock_and_date(now(), &context.shared.settings);
    let charge = battery();
    let (percent, charging) = charge.unwrap_or((0, false));
    let wifi = context.shared.wifi;
    let status = StatusBar {
        time,
        date: Some(date),
        wifi: icons::wifi(wifi, false, false, FULL_BARS),
        battery: charge.map_or_else(String::new, |(p, _)| format!("{p}%")),
        battery_icon: icons::battery(i64::from(percent), charging),
    };
    let shown = state.shown();
    draw_with_ui(canvas, context.fonts, |canvas, fonts| {
        let mut nodes = reading::top(screen, status, state.marked == Some(true));
        // No button that would do nothing: without a record of the book there
        // is nowhere to keep a bookmark.
        if state.marked.is_none() {
            nodes.retain(|n| n.act != Some(Act::Reading(Tap::Bookmark)));
        }
        nodes.extend(reading::bottom(screen, fonts, &shown));
        // Those left of it close up.
        if state.fixed {
            nodes.retain(|n| n.act != Some(Act::Reading(Tap::Search)));
            let left = [Tap::Appearance, Tap::Contents].map(|t| Some(Act::Reading(t)));
            for node in nodes.iter_mut().filter(|n| left.contains(&n.act)) {
                node.area.x += screen.s(reading::BUTTON_WIDE);
            }
        }
        let targets = Targets::of(&nodes, shown.rtl);
        Retained::default().render(screen, canvas, fonts, &(), nodes, Ink::Normal);
        targets
    })
}
