//! The status line at the top and the one under the text of a book.

use super::{Painting, ReadingLine, StatusBar};
use crate::canvas::{BLACK, Canvas, PALE, Rect};
use crate::icons::{self, Icon};
use crate::reading::Figure;
use crate::size::{MARGIN, icon, space, text};

/// The status line in a book: the room beside it, and the share of its width
/// the date may take; at home, the share of the time.
const DATE_PAD: i32 = 50;
const DATE_SHARE: (i32, i32) = (2, 3);
const TIME_PART: i32 = 3;
/// The handle under the status line at home: where and how wide.
const HANDLE_AT: (i32, i32) = (34, 7);
const HANDLE_HERE: i32 = 64;
const SIGN_IN_BOOK: i32 = 48;
/// The digits' middle is above the line's by this part of their size.
const DIGITS_HIGH_OF_MIDDLE: f32 = 24.0;
const BEFORE_BATTERY: i32 = 7;
const AFTER_WIFI: i32 = 30;
/// The line under a book: its words and icons, between two figures, and how
/// far above the bar they are.
const LINE_TEXT: i32 = 22;
const LINE_ICON: i32 = 24;
const BETWEEN_FIGURES: i32 = 36;
const ABOVE_BAR: i32 = 19;
/// The bar of the share read: its height, at least in pixels, and the least of
/// it that shows as read, as a part of its width.
const BAR_HIGH: i32 = 8;
const BAR_LEAST_PIXELS: i32 = 2;
const LEAST_DONE: (i32, i32) = (3, 200);
const FULL: i64 = 100;

impl Painting<'_> {
    pub(super) fn status(&mut self, canvas: &mut Canvas, a: Rect, status: &StatusBar) {
        let style = self.screen_size.text(text::NOTE);
        let cy = a.y + a.h / 2;
        let pad = self.s(if status.date.is_some() {
            DATE_PAD
        } else {
            space::XL
        });
        match &status.date {
            Some(date) => {
                let bold = style.bold();
                let width = self.width_of(&status.time, bold);
                self.line(canvas, &status.time, bold, a.x + pad, cy, width + 1);
                let apart = self.s(space::XS);
                let rest = format!("· {date}");
                let x = a.x + pad + width + apart;
                self.line(
                    canvas,
                    &rest,
                    style,
                    x,
                    cy,
                    a.w * DATE_SHARE.0 / DATE_SHARE.1 - width,
                );
            }
            None => {
                self.line(canvas, &status.time, style, a.x + pad, cy, a.w / TIME_PART);
                let y = a.y + self.s(HANDLE_AT.0) + self.s(HANDLE_AT.1);
                self.handle(canvas, a.x + a.w / 2, y, self.s(HANDLE_HERE), false);
            }
        }
        // The line at home has the larger signs of the design. They are placed
        // by what they paint, not by their boxes: the battery ends at the
        // page's margin, the number stands close before it, and Wi-Fi apart.
        let side = self.s(if status.date.is_some() {
            SIGN_IN_BOOK
        } else {
            icon::CONTROL
        });
        let right = a.right() - self.s(MARGIN);
        // Where the digits have their middle.
        let level = cy - (style.px / DIGITS_HIGH_OF_MIDDLE).round() as i32;
        // Wi-Fi no taller than the battery.
        let tall = icons::ink(icons::battery(FULL, false), side).h;
        let wifi = side * tall / icons::ink(Icon(&icons::WIFI), side).h.max(1);
        // Every state of Wi-Fi is put where the whole sign would be.
        let arcs = icons::ink(Icon(&icons::WIFI), wifi);
        let put_wifi = |b: &mut Self, canvas: &mut Canvas, end: i32| {
            let y = level - arcs.y - arcs.h / 2;
            b.icons
                .draw(canvas, status.wifi, end - arcs.x - arcs.w, y, wifi);
        };
        // Where the battery is not known, Wi-Fi takes its place.
        if status.battery.is_empty() {
            put_wifi(self, canvas, right);
            return;
        }
        // All levels of the battery have the case of the full one.
        let case = icons::ink(icons::battery(FULL, false), side);
        let start = right - case.w;
        self.icons.draw(
            canvas,
            status.battery_icon,
            start - case.x,
            level - case.y - case.h / 2,
            side,
        );
        let width = self.width_of(&status.battery, style);
        let x = start - self.s(BEFORE_BATTERY) - width;
        self.line(canvas, &status.battery, style, x, cy, width + 1);
        put_wifi(self, canvas, x - self.s(AFTER_WIFI));
    }

    /// Icons and values only: the share read at the right end, the rest from the
    /// left, over a full-width bar.
    pub(super) fn reading_line(&mut self, canvas: &mut Canvas, a: Rect, line: &ReadingLine) {
        let plain = self.screen_size.text(LINE_TEXT);
        let mut parts: Vec<Figure> = Vec::new();
        let mut put = |icon, text, style| parts.push(Figure { icon, text, style });
        if let Some(clock) = &line.clock {
            put(Some(Icon(&icons::TINY_CLOCK)), clock.clone(), plain);
        }
        if let Some(chapter) = &line.chapter {
            put(Some(Icon(&icons::TINY_PAGE)), chapter.clone(), plain);
        }
        if let Some(book) = &line.book {
            put(Some(Icon(&icons::TINY_BOOK)), book.clone(), plain);
        }
        if let Some(battery) = line.battery {
            let icon = icons::small_battery(battery);
            put(Some(icon), format!("{battery}%"), plain);
        }
        let (side, gap, between) = (
            self.s(LINE_ICON),
            self.s(space::XS),
            self.s(BETWEEN_FIGURES),
        );
        let cy = a.bottom() - self.s(ABOVE_BAR) - side / 2;
        let inset = line.inset.max(self.s(space::XL));
        let mut end = a.right() - inset;
        // The share read stands alone at the right.
        if let Some(percent) = line.percent {
            let text = format!("{percent}%");
            let width = self.width_of(&text, plain.bold());
            self.line(canvas, &text, plain.bold(), end - width, cy, width);
            end -= width + between;
        }
        let mut x = a.x + inset;
        for figure in &parts {
            let icon = figure.icon.map_or(0, |_| side + gap);
            let room = end - x - icon;
            if room <= 0 {
                break;
            }
            if let Some(shape) = figure.icon {
                self.icon(canvas, shape, side, x, cy);
            }
            // Cut with an ellipsis where the room ends.
            let width = self.width_of(&figure.text, figure.style).min(room);
            self.line(canvas, &figure.text, figure.style, x + icon, cy, width);
            x += icon + width + between;
        }
        if let Some(percent) = line.bar {
            let height = self.s(BAR_HIGH).max(BAR_LEAST_PIXELS);
            let y = a.bottom() - height;
            canvas.fill(Rect::new(a.x, y, a.w, height), PALE);
            let done = (i64::from(a.w) * percent.clamp(0, FULL) / FULL) as i32;
            let done = done.max(a.w * LEAST_DONE.0 / LEAST_DONE.1);
            canvas.fill(Rect::new(a.x, y, done, height), BLACK);
        }
    }
}
