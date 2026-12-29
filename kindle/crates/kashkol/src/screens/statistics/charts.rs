//! What only the statistics are drawn with: bars, steps and small squares.

use ui::canvas::{BLACK, DARK, WHITE};
use ui::size::{self, line, space, text};

use super::Sheet;
use crate::screens::nodes::Flat;

/// The corner radius of bars, and of the small squares.
pub(super) const ROUND: i32 = 10;
pub(super) const SOFT: i32 = 6;

/// The widest a bar is, and the least room between two.
const BAR_WIDE: i32 = 80;
const BAR_GAP: i32 = 6;
/// Room over the highest bar for its value.
const VALUE_ROOM: i32 = 50;
/// Something read is never too low to be seen.
const LEAST_BAR: i32 = 4;
/// The least width of a label under a bar.
const LABEL_WIDE: i32 = 100;
/// The white box behind a value: about this wide a digit, and this much more.
const DIGIT_WIDE: i32 = 18;
const VALUE_PAD: i32 = 8;
const VALUE_HIGH: i32 = 36;
/// From a bar's top to the value's white box and to its words.
const VALUE_BOX_UP: i32 = 42;
const VALUE_UP: i32 = 46;
const VALUE_WIDE: i32 = 200;
const VALUE_LINE: i32 = 44;
/// A label under the base line.
const LABEL_HIGH: i32 = 46;
/// How thick a chart's lines are.
pub(super) const CHART_LINE: i32 = 3;
const STEP_LINE: i32 = 6;

/// A small square with an edge `thick` wide.
pub(super) fn square(
    b: &mut Sheet,
    (x, y, w, h): (i32, i32, i32, i32),
    thick: i32,
    edge: u8,
    inside: u8,
) {
    b.rounded((x, y, w, h), SOFT, edge, Flat::Nothing);
    let within = (x + thick, y + thick, w - 2 * thick, h - 2 * thick);
    b.rounded(within, SOFT - thick.min(line::THIN), inside, Flat::Nothing);
}

/// Bars on a base line, `height` high with their values, and a label under each
/// that has one.
pub(super) fn bars(
    b: &mut Sheet,
    y: i32,
    height: i32,
    values: &[(u64, String, String)],
    strong: Option<usize>,
) {
    let most = values.iter().map(|v| v.0).max().unwrap_or(0).max(1);
    let step = size::INSIDE / values.len().max(1) as i32;
    let wide = (step - BAR_GAP).min(BAR_WIDE);
    for (i, (value, shown, label)) in values.iter().enumerate() {
        let x = size::MARGIN + step * i as i32 + (step - wide) / 2;
        let tall = ((height - VALUE_ROOM) as u64 * value / most) as i32;
        let grey = if strong == Some(i) { BLACK } else { DARK };
        let tall = if *value > 0 { tall.max(LEAST_BAR) } else { 0 };
        let bar = (x, y + height - tall, wide, tall);
        b.rounded(bar, ROUND, grey, Flat::Bottom);
        let room = step.max(LABEL_WIDE);
        let middle = x + wide / 2 - room / 2;
        if !shown.is_empty() && *value > 0 {
            // White behind the number, where a line crosses the chart.
            let long = DIGIT_WIDE * shown.chars().count() as i32 + VALUE_PAD;
            let left = x + wide / 2 - long / 2;
            let top = y + height - tall;
            b.fill(left.max(0), top - VALUE_BOX_UP, long, VALUE_HIGH, WHITE);
            let at = (x + wide / 2 - VALUE_WIDE / 2).max(space::XS);
            let area = (at, top - VALUE_UP, VALUE_WIDE, VALUE_LINE);
            b.text(shown, area, text::NOTE, strong == Some(i), true);
        }
        if !label.is_empty() {
            let area = (middle, y + height + space::XS, room, LABEL_HIGH);
            b.text(label, area, text::NOTE, strong == Some(i), true);
        }
    }
    b.fill(size::MARGIN, y + height, size::INSIDE, CHART_LINE, BLACK);
}

/// Totals that only grow, as a line of steps from one day to the next.
pub(super) fn steps(b: &mut Sheet, y: i32, height: i32, days: &[(u64, String, String)]) {
    let most = days.iter().map(|d| d.0).max().unwrap_or(0).max(1);
    let step = size::INSIDE / days.len().max(1) as i32;
    let mut last = None;
    for (i, (value, shown, label)) in days.iter().enumerate() {
        let x = size::MARGIN + step * i as i32;
        let at = y + height - ((height - VALUE_ROOM) as u64 * value / most) as i32;
        b.fill(x, at, step, STEP_LINE, BLACK);
        if let Some(before) = last {
            let (high, low) = (at.min(before), at.max(before));
            b.fill(x, high, STEP_LINE, low - high + STEP_LINE, BLACK);
        }
        last = Some(at);
        if !shown.is_empty() {
            let area = (x, at - VALUE_UP, step, VALUE_LINE);
            b.text(shown, area, text::NOTE, true, true);
        }
        let area = (x, y + height + space::XS, step, LABEL_HIGH);
        b.text(label, area, text::NOTE, false, true);
    }
    b.fill(size::MARGIN, y + height, size::INSIDE, CHART_LINE, BLACK);
}
