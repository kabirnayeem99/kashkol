//! What a gesture means: the settings, the place on the screen and what is in
//! front decide. The screens only carry it out. Names and order of the switches
//! are those of the Gestures page.

use reading_data::AppSettings;

use crate::device::touch::Gesture;
use crate::layout::ScreenMetrics;

/// A swipe down that starts in this share of the screen's height, in percent,
/// is from the top edge.
const TOP_EDGE_PERCENT: i32 = 8;
const PERCENT: i32 = 100;
/// A tap in this part of the height, counted from the top, opens the toolbar.
const TOP_STRIP_PARTS: i32 = 8;
/// The middle of the page is the middle one of this many parts, both ways.
const MIDDLE_PARTS: i32 = 3;
/// The side of a bottom corner's square at 300 pixels an inch.
const CORNER: i32 = 160;
/// A swipe up or down that starts this close to the left side, at 300 pixels
/// an inch, is along the left edge.
const LEFT_EDGE: i32 = 96;
/// The finger's travel for one step of the light.
const LIGHT_TRAVEL: i32 = 50;
/// How far it goes, at 300 pixels an inch, before the light follows it.
const LIGHT_START: i32 = 80;
/// And how many times further up or down than to the side: a page is turned
/// along an arc that may begin at the edge.
const UPRIGHT: i32 = 2;

/// What is in front when a finger touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InFront {
    /// A book's page with nothing over it.
    Page,
    /// The quick panel.
    QuickPanel,
    /// Anything else.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    QuickPanel,
    Toolbar,
    Contents,
    /// The light so many steps brighter; dimmer for fewer than none.
    Light(i32),
    /// Show the status line, or hide it.
    StatusLine,
    /// Draw the screen afresh, flashing.
    FullRefresh,
    /// An ordinary tap on the page: the side it is on turns it.
    Turn,
}

/// A tap on a page with nothing over it; links, cards and the like have had it
/// before.
pub fn page_tap(settings: &AppSettings, metrics: &ScreenMetrics, x: i32, y: i32) -> Action {
    let (width, height) = (metrics.screen.width, metrics.screen.height);
    let corner = metrics.scale(CORNER);
    if y >= height - corner {
        // The light is in the quick panel.
        if x < corner && settings.tap_bottom_left_light {
            return Action::QuickPanel;
        }
        if x >= width - corner && settings.tap_bottom_right_contents {
            return Action::Contents;
        }
    }
    let part = |size: i32| size / MIDDLE_PARTS..size - size / MIDDLE_PARTS;
    let middle = part(width).contains(&x) && part(height).contains(&y);
    // The toolbar is the way back to the library, so the top of the page opens
    // it whatever is switched off.
    if y < height / TOP_STRIP_PARTS || (middle && settings.tap_toolbar) {
        Action::Toolbar
    } else {
        Action::Turn
    }
}

/// Whether the status line under the page is to be seen. With the gesture off
/// nothing could bring a hidden one back, so it shows.
pub fn status_line_shown(settings: &AppSettings) -> bool {
    settings.status_line || !settings.two_fingers_status
}

/// What a movement means. `None` leaves it to the screen in front, as a plain
/// swipe.
pub fn movement(
    settings: &AppSettings,
    metrics: &ScreenMetrics,
    gesture: Gesture,
    front: InFront,
) -> Option<Action> {
    let top = metrics.screen.height * TOP_EDGE_PERCENT / PERCENT;
    match gesture.otherwise() {
        // From the top edge downwards: the quick panel's, or nobody's.
        Gesture::Swipe { y, dy, .. } if dy > 0 && y < top => {
            let opens = front != InFront::QuickPanel && settings.swipe_top_panel;
            opens.then_some(Action::QuickPanel)
        }
        Gesture::Swipe { x, dy, .. }
            if x < metrics.scale(LEFT_EDGE)
                && front == InFront::Page
                && settings.swipe_left_edge_light =>
        {
            Some(Action::Light(light_steps(metrics, dy)))
        }
        Gesture::TwoDown if front == InFront::Page && settings.two_fingers_status => {
            Some(Action::StatusLine)
        }
        _ => {
            // Only over a bare page: elsewhere a sloppy scroll must scroll.
            let slant = matches!(gesture, Gesture::Slant { .. }) && front == InFront::Page;
            (slant && settings.slant_swipe_refresh).then_some(Action::FullRefresh)
        }
    }
}

/// The light's steps for a finger that went `dy` down, or up for less than none.
pub fn light_steps(metrics: &ScreenMetrics, dy: i32) -> i32 {
    -dy / metrics.scale(LIGHT_TRAVEL).max(1)
}

/// The light's steps for a finger still on the glass, from where it came down
/// to where it is: none before it clearly goes up or down along the left edge.
pub fn light_while_moving(
    settings: &AppSettings,
    metrics: &ScreenMetrics,
    (x, y): (i32, i32),
    to: (i32, i32),
    front: InFront,
) -> Option<i32> {
    let (dx, dy) = (to.0 - x, to.1 - y);
    if dy.abs() < metrics.scale(LIGHT_START) || dy.abs() < dx.abs() * UPRIGHT {
        return None;
    }
    match movement(settings, metrics, Gesture::Swipe { x, y, dy }, front) {
        Some(Action::Light(steps)) => Some(steps),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::ScreenShape;

    fn metrics() -> ScreenMetrics {
        ScreenMetrics::compute(ScreenShape::PW4)
    }

    type Change = fn(&mut AppSettings);

    fn settings(change: Change) -> AppSettings {
        let mut settings = AppSettings::default();
        change(&mut settings);
        settings
    }

    #[test]
    fn what_a_tap_on_the_page_means() {
        use Action::{Contents, QuickPanel, Toolbar, Turn};
        let as_set: Change = |_| {};
        let no_toolbar: Change = |s| s.tap_toolbar = false;
        let no_corners: Change = |s| {
            s.tap_bottom_left_light = false;
            s.tap_bottom_right_contents = false;
        };
        for (change, (x, y), means) in [
            (as_set, (536, 724), Toolbar),
            (as_set, (536, 100), Toolbar),
            (as_set, (100, 100), Toolbar),
            (as_set, (100, 724), Turn),
            (as_set, (900, 724), Turn),
            (as_set, (536, 1100), Turn),
            (no_toolbar, (536, 724), Turn),
            (as_set, (0, 1447), QuickPanel),
            (as_set, (159, 1288), QuickPanel),
            (as_set, (160, 1400), Turn),
            (as_set, (100, 1287), Turn),
            (as_set, (1071, 1447), Contents),
            (as_set, (912, 1288), Contents),
            (as_set, (911, 1400), Turn),
            (no_corners, (60, 1400), Turn),
            (no_corners, (1000, 1400), Turn),
            // The way back to the library stays.
            (no_toolbar, (536, 100), Toolbar),
        ] {
            let got = page_tap(&settings(change), &metrics(), x, y);
            assert_eq!(got, means, "({x}, {y})");
        }
    }

    #[test]
    fn a_status_line_hidden_shows_again_with_the_gesture_off() {
        let hidden = settings(|s| s.status_line = false);
        assert!(!status_line_shown(&hidden));
        let off = settings(|s| {
            s.status_line = false;
            s.two_fingers_status = false;
        });
        assert!(status_line_shown(&off));
    }

    #[test]
    fn the_light_follows_only_an_upright_finger_at_the_left_edge() {
        let as_set: Change = |_| {};
        let no_edge: Change = |s| s.swipe_left_edge_light = false;
        for (change, from, to, front, steps) in [
            (as_set, (20, 900), (30, 700), InFront::Page, Some(4)),
            (as_set, (20, 600), (20, 700), InFront::Page, Some(-2)),
            (as_set, (20, 900), (20, 830), InFront::Page, None),
            (as_set, (20, 900), (130, 700), InFront::Page, None),
            (as_set, (20, 900), (300, 850), InFront::Page, None),
            (as_set, (96, 900), (96, 700), InFront::Page, None),
            (as_set, (20, 900), (20, 700), InFront::Other, None),
            // From the top edge: the quick panel's.
            (as_set, (20, 20), (20, 500), InFront::Page, None),
            (no_edge, (20, 900), (20, 700), InFront::Page, None),
        ] {
            let got = light_while_moving(&settings(change), &metrics(), from, to, front);
            assert_eq!(got, steps, "{from:?} to {to:?}");
        }
    }

    #[test]
    fn what_a_movement_means() {
        let as_set: Change = |_| {};
        let no_panel: Change = |s| s.swipe_top_panel = false;
        let no_edge: Change = |s| s.swipe_left_edge_light = false;
        let no_two: Change = |s| s.two_fingers_status = false;
        let two = Gesture::TwoDown;
        let no_slant: Change = |s| s.slant_swipe_refresh = false;
        let slant = |x, y, dx, dy| Gesture::Slant { x, y, dx, dy };
        let refresh = Some(Action::FullRefresh);
        let swipe = |y, dy| Gesture::Swipe { x: 500, y, dy };
        let edge = |x, y, dy| Gesture::Swipe { x, y, dy };
        let light = |steps| Some(Action::Light(steps));
        for (change, gesture, front, means) in [
            (
                as_set,
                swipe(20, 500),
                InFront::Page,
                Some(Action::QuickPanel),
            ),
            (
                as_set,
                swipe(20, 500),
                InFront::Other,
                Some(Action::QuickPanel),
            ),
            (as_set, swipe(20, 500), InFront::QuickPanel, None),
            (as_set, swipe(400, 500), InFront::Page, None),
            (as_set, swipe(20, -500), InFront::Page, None),
            (no_panel, swipe(20, 500), InFront::Page, None),
            (as_set, edge(10, 900, -400), InFront::Page, light(8)),
            (as_set, edge(95, 500, 260), InFront::Page, light(-5)),
            (as_set, edge(96, 900, -400), InFront::Page, None),
            (as_set, edge(10, 900, -400), InFront::Other, None),
            // Not the swipe from the top edge, even with the panel's off.
            (no_panel, edge(10, 20, 500), InFront::Page, None),
            (no_edge, edge(10, 900, -400), InFront::Page, None),
            (as_set, two, InFront::Page, Some(Action::StatusLine)),
            (as_set, two, InFront::Other, None),
            (no_two, two, InFront::Page, None),
            (as_set, slant(500, 700, 150, 150), InFront::Page, refresh),
            (as_set, slant(500, 700, -200, -150), InFront::Page, refresh),
            (as_set, slant(500, 700, -200, -150), InFront::Other, None),
            (as_set, slant(500, 700, 150, 150), InFront::QuickPanel, None),
            (no_slant, slant(500, 700, 150, 150), InFront::Page, None),
            // At the left edge, mostly upwards: the light's.
            (as_set, slant(20, 900, 100, -200), InFront::Page, light(4)),
            (as_set, slant(20, 900, 200, -100), InFront::Page, refresh),
            // From the top edge, mostly downwards: the quick panel's.
            (
                as_set,
                slant(500, 20, 100, 200),
                InFront::Page,
                Some(Action::QuickPanel),
            ),
            (no_panel, slant(500, 20, 100, 200), InFront::Page, None),
        ] {
            let got = movement(&settings(change), &metrics(), gesture, front);
            assert_eq!(got, means, "{gesture:?} over {front:?}");
        }
    }
}
