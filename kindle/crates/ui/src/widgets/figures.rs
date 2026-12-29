//! Drawing words, pictures and what shows how far something is.

use std::ops::Range;

use super::paint::centre;
use super::{DESIGN_DPI, Painting};
use crate::canvas::{BLACK, Canvas, DARK, PALE, Rect, WHITE};
use crate::data::{Data, Language, Picture};
use crate::icons::{self, Icon};
use crate::rich::Flat;
use crate::size::{icon, line, text};
use crate::text::Fonts;

const NOTE_LINES: usize = 3;
/// The bar of the place in a book: its height, its thumb and the thumb's
/// corners.
const TRACK_HIGH: i32 = 12;
const THUMB_WIDE: i32 = 18;
const THUMB_HIGH: i32 = 52;
const THUMB_CORNER: i32 = 5;
/// All of a book, and the most chapters that still get marks of their own.
const WHOLE: u16 = 1000;
const MOST_MARKS: usize = 40;
/// A scroll arrow: half its width and height, its rounding and the least
/// thickness of its outline.
const ARROW_HALF: f32 = 13.0;
const ARROW_HIGH: f32 = 9.0;
const ARROW_ROUND: f32 = 3.0;
const OUTLINE_LEAST: f32 = 1.5;
const STARS: u8 = 5;
const COVER_CORNER: i32 = 8;

impl Painting<'_> {
    pub(super) fn panel(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        radius: i32,
        border: i32,
        ink: u8,
    ) {
        canvas.round(a, radius, WHITE);
        canvas.round_frame(a, radius, border, ink);
    }

    pub(super) fn tinted(&mut self, canvas: &mut Canvas, a: Rect, icon: Icon, side: i32, ink: u8) {
        let (cx, cy) = centre(a);
        let (x, y) = (cx - side / 2, cy - side / 2);
        self.icons.draw_in(canvas, icon, x, y, side, ink);
    }

    pub(super) fn text(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        text: &str,
        (px, bold): (i32, bool),
        centred: bool,
        lines: usize,
    ) {
        let mut style = self.screen_size.text(px);
        if bold {
            style = style.bold();
        }
        let shaped = self.fonts.wrap(text, style, a.w as f32, lines);
        self.block(
            canvas,
            &shaped,
            style,
            a,
            text::LINE_APART * style.px,
            centred,
        );
    }

    pub(super) fn note(&mut self, canvas: &mut Canvas, a: Rect, text: &str, centred: bool) {
        let style = self.screen_size.text(text::NOTE).ink(DARK);
        let shaped = self.fonts.wrap(text, style, a.w as f32, NOTE_LINES);
        self.block(
            canvas,
            &shaped,
            style,
            a,
            text::LINE_APART * style.px,
            centred,
        );
    }

    pub(super) fn rich(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        flat: &Flat,
        range: &Range<usize>,
        (px, bold): (i32, bool),
        rtl: bool,
    ) {
        let cy = a.y + a.h / 2;
        let mut style = self.screen_size.text(px);
        if bold {
            style = style.bold();
        }
        let line = self
            .fonts
            .flat_line(&flat.text, &flat.spans, range.clone(), style);
        let x = if rtl {
            a.right() as f32 - line.width
        } else {
            a.x as f32
        };
        let base = Fonts::middle(&line, cy as f32, style);
        self.fonts.draw(canvas, &line, x, base, style);
    }

    pub(super) fn position(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        at: Option<u16>,
        chapters: &[u16],
        rtl: bool,
    ) {
        let cy = a.y + a.h / 2;
        // Measured from the end where the book begins.
        let from = |offset: i32, wide: i32| {
            if rtl {
                a.right() - offset - wide
            } else {
                a.x + offset
            }
        };
        let high = self.s(TRACK_HIGH);
        let top = cy - high / 2;
        canvas.fill(Rect::new(a.x, top, a.w, high), PALE);
        let along =
            |p: u16, over: i32| (i32::from(p) * over + i32::from(WHOLE) / 2) / i32::from(WHOLE);
        if let Some(at) = at {
            let done = along(at, a.w);
            canvas.fill(Rect::new(from(0, done), top, done, high), BLACK);
        }
        if chapters.len() <= MOST_MARKS {
            let gap = self.s(line::RULE).max(1);
            for &start in chapters.iter().filter(|&&c| c > 0 && c < WHOLE) {
                let x = from(along(start, a.w) - gap / 2, gap);
                canvas.fill(Rect::new(x, top, gap, high), WHITE);
            }
        }
        if let Some(at) = at {
            let (wide, tall) = (self.s(THUMB_WIDE), self.s(THUMB_HIGH));
            let x = from(along(at, a.w - wide), wide);
            let block = Rect::new(x, cy - tall / 2, wide, tall);
            canvas.round(block, self.s(THUMB_CORNER), BLACK);
        }
    }

    pub(super) fn arrow(&mut self, canvas: &mut Canvas, a: Rect, up: bool, on: bool) {
        let (cx, cy) = centre(a);
        let screen_size = self.screen_size;
        let unit = |v: f32| v * screen_size.dpi as f32 / DESIGN_DPI as f32;
        let (x, y) = (cx as f32, cy as f32);
        let (half, high) = (unit(ARROW_HALF), unit(ARROW_HIGH));
        let (tip, base) = if up {
            (y - high, y + high)
        } else {
            (y + high, y - high)
        };
        let corners = [(x, tip), (x + half, base), (x - half, base)];
        let outline = (!on).then_some(unit(ARROW_ROUND).max(OUTLINE_LEAST));
        canvas.triangle(corners, unit(ARROW_ROUND).max(1.0), outline);
    }

    pub(super) fn stars(&mut self, canvas: &mut Canvas, a: Rect, halves: u8) {
        let cy = a.y + a.h / 2;
        let side = a.h.min(a.w / i32::from(STARS));
        for i in 0..STARS {
            let icon = match halves.saturating_sub(2 * i) {
                0 => &icons::STAR,
                1 => &icons::STAR_HALF,
                _ => &icons::STAR_FULL,
            };
            let x = a.x + i32::from(i) * side;
            self.icon(canvas, Icon(icon), side, x, cy);
        }
    }

    pub(super) fn cover(&mut self, canvas: &mut Canvas, a: Rect, index: usize, data: &dyn Data) {
        let (cx, cy) = centre(a);
        let border = self.s(line::RULE).max(1);
        if let Some(grey) = data.picture(Picture::Cover(index), a.w as usize, a.h as usize) {
            canvas.image(a.x, a.y, a.w as u32, grey);
        } else {
            let side = self.s(icon::ARROW);
            self.icon(canvas, Icon(&icons::CLOSEDBOOK), side, cx - side / 2, cy);
        }
        canvas.round_frame(a, self.s(COVER_CORNER), border, BLACK);
    }

    pub(super) fn sample(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        language: Language,
        i: usize,
        data: &dyn Data,
    ) {
        let which = Picture::FontSample(language, i);
        if let Some(grey) = data.picture(which, a.w as usize, a.h as usize) {
            canvas.image(a.x, a.y, a.w as u32, grey);
        }
    }
}

/// A scroll bar: the whole way, and where the view is in it.
pub(super) fn scroll_bar(canvas: &mut Canvas, a: Rect, thumb: (i32, i32)) {
    let (top, end) = (a.y + thumb.0, a.y + thumb.1);
    let half = a.w as f32 / 2.0;
    // The whole way, and on it the thumb.
    for (from, to, grey) in [(a.y, a.bottom(), PALE), (top, end, BLACK)] {
        let bar = Rect::new(a.x, from, a.w, to - from);
        canvas.hard(bar, grey, |x, y| {
            let middle = y.max(from as f32 + half).min(to as f32 - half);
            (x - a.x as f32 - half).hypot(y - middle) <= half
        });
    }
}
