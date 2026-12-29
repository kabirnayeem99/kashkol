//! Drawing what is tapped or typed into: buttons, segments, chips, keys and
//! fields.

use super::measure::BUTTON_ICON;
use super::paint::{Label, centre};
use super::{NO_CURSOR, Painting, corner, row_button_box};
use crate::canvas::{BLACK, Canvas, MID, Rect, WHITE};
use crate::icons::Icon;
use crate::size::{icon, line, space, text};
use crate::text::{Fonts, Style};

/// The words of a segment, of a button and of a centred row or a key.
const SEGMENT: i32 = 38;
const BUTTON: i32 = 42;
const CENTRED: i32 = 44;
/// The room beside centred words.
const CENTRED_PAD: i32 = 20;
/// Between two segments.
const DIVIDER: i32 = 3;
/// How far under a link's baseline its line is.
const UNDERLINE_DOWN: i32 = 7;
/// A quick setting: its circle, the circle's ring and where its words are.
const QUICK_ROUND: i32 = 54;
const QUICK_RING: i32 = 3;
const QUICK_WORDS: i32 = 134;
/// A chip stands this far inside its area, over and under, and its words this
/// far inside it.
const CHIP_AWAY: i32 = 12;
const CHIP_PAD: i32 = 17;
/// The strokes of a tab's chevron, and the least in pixels.
const CHEVRON_THICK: i32 = 5;
const CHEVRON_LEAST: i32 = 2;
/// The cursor of a field.
const CURSOR_HIGH: i32 = 52;

impl Painting<'_> {
    pub(super) fn segment(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        (label, icon): (&str, Option<Icon>),
        selected: bool,
        (first, last): (bool, bool),
    ) {
        let border = self.s(line::RULE).max(1);
        // One rounded box shared by the segments: each draws the part of
        // it that falls inside its own area.
        let before = canvas.clip();
        canvas.set_clip(before.intersect(a));
        let radius = self.s(corner::BUTTON);
        let mut whole = a;
        if !first {
            whole.x -= 2 * radius;
            whole.w += 2 * radius;
        }
        if !last {
            whole.w += 2 * radius;
        }
        canvas.round(whole, radius, if selected { BLACK } else { WHITE });
        canvas.round_frame(whole, radius, border, BLACK);
        if !first {
            canvas.fill(Rect::new(a.x, a.y, self.s(DIVIDER).max(1), a.h), BLACK);
        }
        let style = self
            .screen_size
            .text(SEGMENT)
            .ink(if selected { WHITE } else { BLACK });
        let look = Label {
            icon,
            px: text::BODY,
            centred: true,
            pad: border,
        };
        self.labelled(canvas, a, label, style, look);
        canvas.set_clip(before);
    }

    pub(super) fn button(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        label: &str,
        filled: bool,
        icon: Option<Icon>,
    ) {
        let style = self.screen_size.text(BUTTON);
        self.framed(canvas, a, label, style, filled, icon);
    }

    pub(super) fn strong(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        (label, icon): (&str, Option<Icon>),
        filled: bool,
        px: i32,
    ) {
        let style = self.screen_size.text(px).bold();
        self.framed(canvas, a, label, style, filled, icon);
    }

    /// The box of a button and its words, white on black if `filled`.
    fn framed(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        label: &str,
        style: Style,
        filled: bool,
        icon: Option<Icon>,
    ) {
        let border = self.s(line::RULE).max(1);
        let radius = self.s(corner::BUTTON);
        canvas.round(a, radius, if filled { BLACK } else { WHITE });
        canvas.round_frame(a, radius, border, BLACK);
        let style = style.ink(if filled { WHITE } else { BLACK });
        let look = Label {
            icon,
            px: text::BODY,
            centred: true,
            pad: border,
        };
        self.labelled(canvas, a, label, style, look);
    }

    pub(super) fn link(&mut self, canvas: &mut Canvas, a: Rect, label: &str) {
        let (cx, cy) = centre(a);
        let style = self.screen_size.text(text::NOTE);
        let width = self.width_of(label, style).min(a.w);
        let x = cx - width / 2;
        let line = self.fonts.single(label, style);
        let base = Fonts::middle(&line, cy as f32, style);
        self.fonts.draw(canvas, &line, x as f32, base, style);
        // Solid and on whole pixels, just under the words.
        let under = base.round() as i32 + self.s(UNDERLINE_DOWN);
        canvas.fill(Rect::new(x, under, width, self.s(2).max(1)), BLACK);
    }

    pub(super) fn row_button(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        label: &str,
        icon: Option<Icon>,
        width: i32,
    ) {
        let (cx, cy) = centre(a);
        let shape = row_button_box(self.screen_size, a, width);
        let radius = self.s(corner::SMALL);
        canvas.round(shape, radius, WHITE);
        canvas.round_frame(shape, radius, self.s(2).max(1), BLACK);
        let style = self.screen_size.text(text::NOTE);
        let side = if icon.is_some() {
            self.s(BUTTON_ICON)
        } else {
            0
        };
        let gap = if icon.is_some() { self.s(icon::GAP) } else { 0 };
        let words = self.width_of(label, style).min(a.w - side - gap);
        let x = cx - (words + side + gap) / 2;
        if let Some(icon) = icon {
            self.icon(canvas, icon, side, x, cy);
        }
        self.line(canvas, label, style, x + side + gap, cy, words + 1);
    }

    pub(super) fn plain(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        (label, icon): (&str, Option<Icon>),
        bold: bool,
        centred: bool,
    ) {
        let px = if centred { CENTRED } else { text::BODY };
        let mut style = self.screen_size.text(px);
        if bold {
            style = style.bold();
        }
        let look = Label {
            icon,
            px: text::BODY,
            centred,
            pad: self.s(if centred { CENTRED_PAD } else { space::XL }),
        };
        self.labelled(canvas, a, label, style, look);
    }

    pub(super) fn quick(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        icon: Icon,
        label: &str,
        on: bool,
        faint: bool,
    ) {
        let cx = a.x + a.w / 2;
        let radius = self.s(QUICK_ROUND);
        let middle = a.y + radius;
        canvas.disc(cx, middle, radius, BLACK);
        if !on {
            canvas.disc(cx, middle, radius - self.s(QUICK_RING).max(1), WHITE);
        }
        let side = self.s(icon::CONTROL);
        let ink = match (on, faint) {
            (true, _) => WHITE,
            (_, true) => MID,
            _ => BLACK,
        };
        self.icons
            .draw_in(canvas, icon, cx - side / 2, middle - side / 2, side, ink);
        let mut style = self.screen_size.text(text::NOTE);
        if on {
            style = style.bold();
        }
        let width = self.width_of(label, style).min(a.w);
        let y = a.y + self.s(QUICK_WORDS);
        self.line(canvas, label, style, cx - width / 2, y, width + 1);
    }

    pub(super) fn chip(&mut self, canvas: &mut Canvas, a: Rect, label: &str) {
        let (cx, cy) = centre(a);
        let border = self.s(line::RULE).max(1);
        let shape = Rect::new(
            a.x,
            a.y + self.s(CHIP_AWAY),
            a.w,
            a.h - self.s(2 * CHIP_AWAY),
        );
        canvas.round_frame(shape, self.s(corner::BUTTON), border, BLACK);
        let style = self.screen_size.text(text::CHIP);
        // A long label is cut, with room left beside it.
        let width = self.width_of(label, style).min(a.w - 2 * self.s(CHIP_PAD));
        self.line(canvas, label, style, cx - width / 2, cy, width + 1);
    }

    pub(super) fn chosen(&mut self, canvas: &mut Canvas, a: Rect, label: &str) {
        let (cx, cy) = centre(a);
        let border = self.s(line::RULE).max(1);
        let shape = Rect::new(
            a.x,
            a.y + self.s(CHIP_AWAY),
            a.w,
            a.h - self.s(2 * CHIP_AWAY),
        );
        canvas.round(shape, self.s(corner::BUTTON), BLACK);
        let style = self.screen_size.text(text::CHIP).bold().ink(WHITE);
        let width = self.width_of(label, style).min(a.w - 2 * border);
        self.line(canvas, label, style, cx - width / 2, cy, width + 1);
    }

    pub(super) fn tab(&mut self, canvas: &mut Canvas, a: Rect) {
        let (cx, cy) = centre(a);
        canvas.set_hard(true);
        let radius = self.s(corner::BUTTON);
        let thick = self.s(2).max(1);
        canvas.fill(a, WHITE);
        // The lower corners fall outside and are cut off.
        let shape = Rect::new(a.x, a.y, a.w, a.h + radius + thick);
        canvas.round_frame(shape, radius, thick, BLACK);
        canvas.set_hard(false);
        let (half, deep) = (self.s(space::S), self.s(space::XS));
        let width = self.s(CHEVRON_THICK).max(CHEVRON_LEAST) as f32;
        let y = (cy - deep) as f32;
        let tip = (cx as f32, (cy + deep) as f32);
        let chevron = [((cx - half) as f32, y), tip, ((cx + half) as f32, y)];
        self.icons.line(canvas, &chevron, width);
    }

    pub(super) fn key(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        label: &str,
        icon: Option<Icon>,
        small: bool,
        dark: bool,
    ) {
        let (cx, cy) = centre(a);
        let border = self.s(line::RULE).max(1);
        canvas.set_hard(true);
        let radius = self.s(corner::SMALL);
        canvas.round(a, radius, if dark { BLACK } else { WHITE });
        canvas.round_frame(a, radius, self.s(2).max(1), BLACK);
        let ink = if dark { WHITE } else { BLACK };
        let mut style = self
            .screen_size
            .text(if small { text::CHIP } else { CENTRED })
            .ink(ink);
        if dark {
            style = style.bold();
        }
        let side = match icon {
            Some(_) if label.is_empty() => self.s(icon::CONTROL),
            Some(_) => self.s(BUTTON_ICON),
            None => 0,
        };
        let gap = if side > 0 && !label.is_empty() {
            self.s(icon::GAP)
        } else {
            0
        };
        let width = if label.is_empty() {
            0
        } else {
            self.width_of(label, style)
                .min(a.w - 2 * border - side - gap)
        };
        let x = cx - (side + gap + width) / 2;
        if let Some(icon) = icon {
            self.icons
                .draw_in(canvas, icon, x, cy - side / 2, side, ink);
        }
        if !label.is_empty() {
            self.line(canvas, label, style, x + side + gap, cy, width + 1);
        }
        canvas.set_hard(false);
    }

    pub(super) fn field(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        text: &str,
        start: i32,
        cursor: i32,
    ) {
        let cy = a.y + a.h / 2;
        // Black and white only, so that typing can use the fast mode.
        canvas.set_hard(true);
        let style = self.screen_size.text(text::BODY);
        let line = self.fonts.single(text, style);
        let base = Fonts::middle(&line, cy as f32, style);
        self.fonts
            .draw(canvas, &line, (a.x + start) as f32, base, style);
        let thick = self.s(line::RULE).max(1);
        if cursor != NO_CURSOR {
            let x = (a.x + cursor - thick / 2).clamp(a.x, a.right() - thick);
            let tall = self.s(CURSOR_HIGH);
            canvas.fill(Rect::new(x, cy - tall / 2, thick, tall), BLACK);
        }
        canvas.set_hard(false);
    }
}
