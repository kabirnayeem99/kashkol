//! What the statistics pages are drawn with: figures, bars, steps and squares.

use ui::canvas::{BLACK, DARK, WHITE};

use super::Sheet;
use crate::screens::nodes::Flat;

/// The corner radius of bars, and of the small squares.
pub(super) const ROUND: i32 = 10;
pub(super) const SOFT: i32 = 6;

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
    b.rounded(within, SOFT - thick.min(2), inside, Flat::Nothing);
}

/// A line of words over the page, left or centred.
pub(super) fn words(b: &mut Sheet, text: &str, y: i32, px: i32, bold: bool, centred: bool) {
    let h = px * 3 / 2;
    b.text(text, (60, y, 952, h), px, bold, centred);
}

/// Large numbers side by side, each with what it counts.
pub(super) fn figures(b: &mut Sheet, y: i32, list: &[(String, &str)]) {
    let w = 992 / list.len().max(1) as i32;
    for (i, (number, what)) in list.iter().enumerate() {
        let x = 40 + w * i as i32;
        b.text(number, (x, y, w, 80), 60, true, true);
        b.text(what, (x, y + 80, w, 45), 32, false, true);
    }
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
    let step = 952 / values.len().max(1) as i32;
    let wide = (step - 6).min(80);
    for (i, (value, shown, label)) in values.iter().enumerate() {
        let x = 60 + step * i as i32 + (step - wide) / 2;
        let tall = ((height - 50) as u64 * value / most) as i32;
        let grey = if strong == Some(i) { BLACK } else { DARK };
        // Something read is never too low to be seen.
        let tall = if *value > 0 { tall.max(4) } else { 0 };
        b.rounded(
            (x, y + height - tall, wide, tall),
            ROUND,
            grey,
            Flat::Bottom,
        );
        let room = step.max(100);
        let middle = x + wide / 2 - room / 2;
        if !shown.is_empty() && *value > 0 {
            // White behind the number, where a line crosses the chart.
            let long = 18 * shown.chars().count() as i32 + 8;
            let left = x + wide / 2 - long / 2;
            b.fill(left.max(0), y + height - tall - 42, long, 36, WHITE);
            b.text(
                shown,
                ((x + wide / 2 - 100).max(8), y + height - tall - 46, 200, 44),
                32,
                strong == Some(i),
                true,
            );
        }
        if !label.is_empty() {
            b.text(
                label,
                (middle, y + height + 8, room, 46),
                32,
                strong == Some(i),
                true,
            );
        }
    }
    b.fill(60, y + height, 952, 3, BLACK);
}

/// Totals that only grow, as a line of steps from one day to the next.
pub(super) fn steps(b: &mut Sheet, y: i32, height: i32, days: &[(u64, String, String)]) {
    let most = days.iter().map(|d| d.0).max().unwrap_or(0).max(1);
    let step = 952 / days.len().max(1) as i32;
    let mut last = None;
    for (i, (value, shown, label)) in days.iter().enumerate() {
        let x = 60 + step * i as i32;
        let at = y + height - ((height - 50) as u64 * value / most) as i32;
        b.fill(x, at, step, 6, BLACK);
        if let Some(before) = last {
            let (high, low) = (at.min(before), at.max(before));
            b.fill(x, high, 6, low - high + 6, BLACK);
        }
        last = Some(at);
        if !shown.is_empty() {
            b.text(shown, (x, at - 46, step, 44), 32, true, true);
        }
        b.text(label, (x, y + height + 8, step, 46), 32, false, true);
    }
    b.fill(60, y + height, 952, 3, BLACK);
}
