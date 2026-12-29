//! Drawing what is tapped or typed into: buttons, segments, chips, keys and
//! fields.

use super::paint::centre;
use super::{NO_CURSOR, Painting, corner, row_button_box};
use crate::canvas::{BLACK, Canvas, MID, Rect, WHITE};
use crate::icons::Icon;
use crate::text::Fonts;

impl Painting<'_> {
    pub(super) fn segment(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        label: &str,
        selected: bool,
        first: bool,
        last: bool,
    ) {
        let (cx, cy) = centre(a);
        let border = self.s(4).max(1);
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
            canvas.fill(Rect::new(a.x, a.y, self.s(3).max(1), a.h), BLACK);
        }
        let style = self
            .screen_size
            .text(38)
            .ink(if selected { WHITE } else { BLACK });
        let width = self.width_of(label, style).min(a.w - 2 * border);
        self.line(canvas, label, style, cx - width / 2, cy, width + 1);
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
        let (cx, cy) = centre(a);
        let border = self.s(4).max(1);
        let radius = self.s(corner::BUTTON);
        canvas.round(a, radius, if filled { BLACK } else { WHITE });
        canvas.round_frame(a, radius, border, BLACK);
        let style = self
            .screen_size
            .text(42)
            .ink(if filled { WHITE } else { BLACK });
        let side = if icon.is_some() { self.s(48) } else { 0 };
        let gap = if icon.is_some() { self.s(10) } else { 0 };
        let width = self
            .width_of(label, style)
            .min(a.w - 2 * border - side - gap);
        let x = cx - (width + side + gap) / 2;
        if let Some(icon) = icon {
            self.icon(canvas, icon, side, x, cy);
        }
        self.line(canvas, label, style, x + side + gap, cy, width + 1);
    }

    pub(super) fn strong(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        label: &str,
        filled: bool,
        px: i32,
    ) {
        let (cx, cy) = centre(a);
        let border = self.s(4).max(1);
        let radius = self.s(corner::BUTTON);
        canvas.round(a, radius, if filled { BLACK } else { WHITE });
        canvas.round_frame(a, radius, border, BLACK);
        let style = self.screen_size.text(px).bold();
        let style = style.ink(if filled { WHITE } else { BLACK });
        let width = self.width_of(label, style).min(a.w - 2 * border);
        self.line(canvas, label, style, cx - width / 2, cy, width + 1);
    }

    pub(super) fn link(&mut self, canvas: &mut Canvas, a: Rect, label: &str) {
        let (cx, cy) = centre(a);
        let style = self.screen_size.text(32);
        let width = self.width_of(label, style).min(a.w);
        let x = cx - width / 2;
        let line = self.fonts.single(label, style);
        let base = Fonts::middle(&line, cy as f32, style);
        self.fonts.draw(canvas, &line, x as f32, base, style);
        // Solid and on whole pixels, just under the words.
        let under = base.round() as i32 + self.s(7);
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
        let style = self.screen_size.text(32);
        let side = if icon.is_some() { self.s(40) } else { 0 };
        let gap = if icon.is_some() { self.s(10) } else { 0 };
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
        label: &str,
        bold: bool,
        centred: bool,
    ) {
        let (cx, cy) = centre(a);
        let mut style = self.screen_size.text(if centred { 44 } else { 40 });
        if bold {
            style = style.bold();
        }
        let pad = self.s(if centred { 20 } else { 40 });
        let width = self.width_of(label, style).min(a.w - 2 * pad);
        let x = if centred { cx - width / 2 } else { a.x + pad };
        self.line(canvas, label, style, x, cy, width + 1);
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
        let radius = self.s(54);
        let middle = a.y + radius;
        canvas.disc(cx, middle, radius, BLACK);
        if !on {
            canvas.disc(cx, middle, radius - self.s(3).max(1), WHITE);
        }
        let side = self.s(56);
        let ink = match (on, faint) {
            (true, _) => WHITE,
            (_, true) => MID,
            _ => BLACK,
        };
        self.icons
            .draw_in(canvas, icon, cx - side / 2, middle - side / 2, side, ink);
        let mut style = self.screen_size.text(32);
        if on {
            style = style.bold();
        }
        let width = self.width_of(label, style).min(a.w);
        let y = a.y + self.s(134);
        self.line(canvas, label, style, cx - width / 2, y, width + 1);
    }

    pub(super) fn chip(&mut self, canvas: &mut Canvas, a: Rect, label: &str) {
        let (cx, cy) = centre(a);
        let border = self.s(4).max(1);
        let shape = Rect::new(a.x, a.y + self.s(12), a.w, a.h - self.s(24));
        canvas.round_frame(shape, self.s(corner::BUTTON), border, BLACK);
        let style = self.screen_size.text(34);
        // A long label is cut, with room left beside it.
        let width = self.width_of(label, style).min(a.w - 2 * self.s(17));
        self.line(canvas, label, style, cx - width / 2, cy, width + 1);
    }

    pub(super) fn chosen(&mut self, canvas: &mut Canvas, a: Rect, label: &str) {
        let (cx, cy) = centre(a);
        let border = self.s(4).max(1);
        let shape = Rect::new(a.x, a.y + self.s(12), a.w, a.h - self.s(24));
        canvas.round(shape, self.s(corner::BUTTON), BLACK);
        let style = self.screen_size.text(34).bold().ink(WHITE);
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
        let (half, deep) = (self.s(16), self.s(8));
        let width = self.s(5).max(2) as f32;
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
        let border = self.s(4).max(1);
        canvas.set_hard(true);
        let radius = self.s(corner::SMALL);
        canvas.round(a, radius, if dark { BLACK } else { WHITE });
        canvas.round_frame(a, radius, self.s(2).max(1), BLACK);
        let ink = if dark { WHITE } else { BLACK };
        let mut style = self.screen_size.text(if small { 34 } else { 44 }).ink(ink);
        if dark {
            style = style.bold();
        }
        let side = match icon {
            Some(_) if label.is_empty() => self.s(56),
            Some(_) => self.s(40),
            None => 0,
        };
        let gap = if side > 0 && !label.is_empty() {
            self.s(10)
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
        let style = self.screen_size.text(40);
        let line = self.fonts.single(text, style);
        let base = Fonts::middle(&line, cy as f32, style);
        self.fonts
            .draw(canvas, &line, (a.x + start) as f32, base, style);
        let thick = self.s(4).max(1);
        if cursor != NO_CURSOR {
            let x = (a.x + cursor - thick / 2).clamp(a.x, a.right() - thick);
            canvas.fill(Rect::new(x, cy - self.s(26), thick, self.s(52)), BLACK);
        }
        canvas.set_hard(false);
    }
}
