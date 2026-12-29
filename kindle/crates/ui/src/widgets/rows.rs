//! A list's row and its switch, a found result and a line of the credits.

use std::ops::Range;

use super::measure::{
    ABOVE, BESIDE, BETWEEN, CHEVRON, LOCK, RADIO, ROW_ICON, SUB_APART, SWITCH_WIDE, VALUE,
};
use super::{Painting, Row, Tail, height_of, line_height, row_text};
use crate::canvas::{BLACK, Canvas, DARK, MID, PALE, Rect, WHITE};
use crate::icons::{self, Icon};
use crate::rich::BOLD;
use crate::size::{line, text};
use crate::text::Fonts;

/// A line of the credits: the room after its name, the size of its address and
/// the room before it.
const CREDIT_GAP: i32 = 18;
const ADDRESS: i32 = 22;
const ADDRESS_GAP: i32 = 24;
const EXCERPT_LINES: usize = 2;
/// The ring of a chosen radio button, so thick that a dot is left.
const DOT_RING: i32 = 17;
/// A switch's height and its knob.
const SWITCH_HIGH: i32 = 68;
const KNOB: i32 = 52;

impl Painting<'_> {
    pub(super) fn credit(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        name: &str,
        line: &str,
        address: &str,
    ) {
        let cy = a.y + a.h / 2;
        let bold = self.screen_size.text(text::NOTE).bold();
        let width = self.width_of(name, bold);
        self.line(canvas, name, bold, a.x, cy, width);
        let grey = self.screen_size.text(text::SMALL).ink(DARK);
        let x = a.x + width + self.s(CREDIT_GAP);
        let width = self.width_of(line, grey).min(a.right() - x);
        self.line(canvas, line, grey, x, cy, width);
        let small = self.screen_size.text(ADDRESS).ink(DARK);
        let wide = self.width_of(address, small);
        if wide <= a.right() - x - width - self.s(ADDRESS_GAP) {
            self.line(canvas, address, small, a.right() - wide, cy, wide);
        }
    }

    /// Two lines of running text with some words in bold, from the side its
    /// language starts on.
    pub(super) fn excerpt(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        words: &str,
        strong: Range<usize>,
        place: &str,
    ) {
        let style = self.screen_size.text(text::MINOR);
        let spans = [(strong.start, 0), (strong.end, BOLD), (words.len(), 0)];
        let mut lines = self.fonts.wrap_flat(words, &spans, style, a.w as f32);
        // Bold words further on are brought into the two lines.
        lines.truncate(EXCERPT_LINES);
        let each = text::LINE_APART * style.px;
        let mut y = (a.y + self.s(ABOVE)) as f32;
        for line in &lines {
            let height = line_height(line, each);
            let x = if line.rtl {
                a.right() as f32 - line.width
            } else {
                a.x as f32
            };
            let base = Fonts::middle(line, y + height / 2.0, style);
            self.fonts.draw(canvas, line, x, base, style);
            y += height;
        }
        // Right after the words, however many lines they took.
        let small = self.screen_size.text(text::NOTE).ink(DARK);
        let shaped = self.fonts.wrap(place, small, a.w as f32, 1);
        let under = y as i32 + self.s(BETWEEN);
        let area = Rect::new(a.x, under, a.w, a.bottom() - under);
        let tall = height_of(&shaped, text::LINE_APART * small.px).ceil() as i32;
        let area = Rect::new(area.x, area.y, area.w, tall.min(area.h.max(0)));
        self.block(
            canvas,
            &shaped,
            small,
            area,
            text::LINE_APART * small.px,
            false,
        );
    }

    pub(super) fn row(&mut self, canvas: &mut Canvas, a: Rect, row: &Row) {
        let rule = if row.rule {
            self.s(line::RULE).max(1)
        } else {
            0
        };
        canvas.fill(Rect::new(a.x, a.bottom() - rule, a.w, rule), PALE);
        let text = row_text(self.screen_size, self.fonts, row, a.w);
        let cy = a.y + (a.h - rule) / 2;
        let mut right = a.right();
        if row.chevron {
            let side = self.s(CHEVRON);
            right -= side;
            self.icon(canvas, Icon(&icons::NEXTP), side, right, cy);
            right -= self.s(BESIDE);
        }
        match row.tail {
            Tail::None => {}
            Tail::Lock => {
                let side = self.s(LOCK);
                right -= side;
                self.icon(canvas, Icon(&icons::LOCK), side, right, cy);
                right -= self.s(BESIDE);
            }
            Tail::Switch(on) => {
                right -= self.s(SWITCH_WIDE);
                self.switch(canvas, right, cy, on);
                right -= self.s(BESIDE);
            }
            Tail::Radio(on) => {
                right -= self.s(RADIO);
                self.radio(canvas, right, cy, on);
                right -= self.s(BESIDE);
            }
        }
        if let Some(line) = &text.value {
            let mut style = self.screen_size.text(VALUE);
            if row.quiet {
                style = self.screen_size.text(text::NOTE).ink(DARK);
            }
            let x = if row.rtl {
                a.x as f32
            } else {
                right as f32 - line.width
            };
            let base = Fonts::middle(line, cy as f32, style);
            self.fonts.draw(canvas, line, x, base, style);
        }
        if let Some(icon) = row.icon {
            self.icon(canvas, icon, self.s(ROW_ICON), a.x, cy);
        }
        let mut title_style = self.screen_size.text(text::BODY);
        if row.bold {
            title_style = title_style.bold();
        }
        let mut sub_style = self.screen_size.text(text::NOTE);
        if row.quiet {
            sub_style = sub_style.ink(DARK);
        }
        if row.off {
            title_style = title_style.ink(MID);
            sub_style = sub_style.ink(MID);
        }
        let total = text.title_height + text.sub_height;
        let top = (cy as f32 - total / 2.0).round() as i32;
        if row.rtl {
            let mut y = top as f32;
            let lines = text
                .title
                .iter()
                .map(|l| (l, title_style, text::LINE_APART));
            let under = text.sub.iter().map(|l| (l, sub_style, SUB_APART));
            for (line, style, spacing) in lines.chain(under) {
                let height = line_height(line, spacing * style.px);
                let base = Fonts::middle(line, y + height / 2.0, style);
                let x = a.right() as f32 - line.width;
                self.fonts.draw(canvas, line, x, base, style);
                y += height;
            }
            return;
        }
        let x = a.x + text.text_x;
        let title = Rect::new(x, top, right - x, text.title_height.round() as i32);
        self.block(
            canvas,
            &text.title,
            title_style,
            title,
            text::LINE_APART * title_style.px,
            false,
        );
        let sub = Rect::new(x, title.bottom(), right - x, text.sub_height.round() as i32);
        self.block(
            canvas,
            &text.sub,
            sub_style,
            sub,
            SUB_APART * sub_style.px,
            false,
        );
    }

    fn radio(&mut self, canvas: &mut Canvas, x: i32, cy: i32, on: bool) {
        let side = self.s(RADIO);
        let ring = Rect::new(x, cy - side / 2, side, side);
        let thick = if on {
            self.s(DOT_RING)
        } else {
            self.s(line::RULE).max(1)
        };
        canvas.round_frame(ring, side / 2, thick, BLACK);
    }

    fn switch(&mut self, canvas: &mut Canvas, x: i32, cy: i32, on: bool) {
        let (w, h, knob) = (self.s(SWITCH_WIDE), self.s(SWITCH_HIGH), self.s(KNOB));
        let edge = self.s(line::RULE).max(1);
        let track = Rect::new(x, cy - h / 2, w, h);
        canvas.round(track, h / 2, if on { BLACK } else { WHITE });
        canvas.round_frame(track, h / 2, edge, BLACK);
        let inset = (h - knob) / 2;
        let left = if on { x + w - inset - knob } else { x + inset };
        let circle = Rect::new(left, track.y + inset, knob, knob);
        if on {
            canvas.round(circle, knob / 2, WHITE);
        } else {
            canvas.round(circle, knob / 2, PALE);
            canvas.round_frame(circle, knob / 2, edge, BLACK);
        }
    }
}
