//! Drawing a node, and the steps the drawings share.

use super::figures::scroll_bar;
use super::{Kind, Node};
use super::{ScreenSize, height_of, line_height};
use crate::canvas::{BLACK, Canvas, Rect};
use crate::data::Data;
use crate::icons::{Icon, Painter};
use crate::size::icon;
use crate::text::{Fonts, Line, Style};

mod drawing {
    include!(concat!(env!("OUT_DIR"), "/drawing.rs"));
    pub static DRAWING: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/drawing.grey"));
}

/// How words with an icon before them stand.
pub(super) struct Label {
    pub icon: Option<Icon>,
    /// The design size the icon goes with.
    pub px: i32,
    pub centred: bool,
    pub pad: i32,
}

/// The middle of an area, across and down.
pub(super) fn centre(a: Rect) -> (i32, i32) {
    (a.x + a.w / 2, a.y + a.h / 2)
}

/// Everything needed to measure and draw nodes.
pub struct Painting<'a> {
    pub screen_size: ScreenSize,
    pub fonts: &'a mut Fonts,
    pub icons: &'a mut Painter,
}

impl Painting<'_> {
    pub(super) fn s(&self, v: i32) -> i32 {
        self.screen_size.s(v)
    }

    /// One line, at most `width` wide, its middle at height `y`.
    pub(super) fn line(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        style: Style,
        x: i32,
        y: i32,
        width: i32,
    ) {
        if let Some(line) = self.fonts.wrap(text, style, width.max(1) as f32, 1).pop() {
            let base = Fonts::middle(&line, y as f32, style);
            self.fonts.draw(canvas, &line, x as f32, base, style);
        }
    }

    pub(super) fn width_of(&mut self, text: &str, style: Style) -> i32 {
        self.fonts.single(text, style).width.ceil() as i32
    }

    /// Lines centred both ways in `area`, or starting at its left.
    pub(super) fn block(
        &mut self,
        canvas: &mut Canvas,
        lines: &[Line],
        style: Style,
        area: Rect,
        each: f32,
        centred: bool,
    ) {
        let mut top = area.y as f32 + (area.h as f32 - height_of(lines, each)) / 2.0;
        for line in lines {
            let height = line_height(line, each);
            let x = if centred {
                area.x as f32 + (area.w as f32 - line.width) / 2.0
            } else {
                area.x as f32
            };
            let base = Fonts::middle(line, top + height / 2.0, style);
            self.fonts.draw(canvas, line, x, base, style);
            top += height;
        }
    }

    pub(super) fn icon(&mut self, canvas: &mut Canvas, icon: Icon, side: i32, x: i32, middle: i32) {
        self.icons.draw(canvas, icon, x, middle - side / 2, side);
    }

    /// One line of words in `area`, an icon before it: the only rule of where
    /// an icon stands beside words. `pad` is kept free at both ends.
    pub(super) fn labelled(
        &mut self,
        canvas: &mut Canvas,
        area: Rect,
        words: &str,
        style: Style,
        look: Label,
    ) {
        let (cx, cy) = centre(area);
        let room = (area.w - 2 * look.pad).max(1);
        let mut side = look.icon.map_or(0, |_| self.s(icon::beside(look.px)));
        let gap = if side > 0 { self.s(icon::GAP) } else { 0 };
        let natural = self.width_of(words, style);
        // A word is never cut to make room for the sign before it.
        let fits = side + gap + natural <= room;
        side = if fits { side } else { 0 };
        let beside = if side > 0 { side + gap } else { 0 };
        let width = natural.min(room - beside);
        let x = if look.centred {
            cx - (width + beside) / 2
        } else {
            area.x + look.pad
        };
        let Some(line) = self
            .fonts
            .wrap(words, style, (width + 1).max(1) as f32, 1)
            .pop()
        else {
            return;
        };
        let (icon_at, words_at) = order(x, width, side, beside - side, line.rtl);
        let base = Fonts::middle(&line, cy as f32, style);
        self.fonts.draw(canvas, &line, words_at as f32, base, style);
        if let Some(picture) = look.icon.filter(|_| side > 0) {
            let top = cy - side / 2;
            if style.ink == BLACK {
                self.icons.draw(canvas, picture, icon_at, top, side);
            } else {
                self.icons
                    .draw_in(canvas, picture, icon_at, top, side, style.ink);
            }
        }
    }

    /// The words of a [`Kind::Text`]; with an icon before them they are one
    /// line.
    fn words(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        text: &str,
        (px, bold, centred, lines): (i32, bool, bool, usize),
        icon: Option<Icon>,
    ) {
        if icon.is_none() {
            return self.text(canvas, a, text, (px, bold), centred, lines);
        }
        let mut style = self.screen_size.text(px);
        if bold {
            style = style.bold();
        }
        let look = Label {
            icon,
            px,
            centred,
            pad: 0,
        };
        self.labelled(canvas, a, text, style, look);
    }

    pub fn node(&mut self, canvas: &mut Canvas, node: &Node, data: &dyn Data) {
        let a = node.area;
        let (cx, cy) = centre(a);
        match &node.kind {
            Kind::Hit => {}
            Kind::Fill(grey) => canvas.fill(a, *grey),
            Kind::Box {
                radius,
                border,
                ink,
            } => self.panel(canvas, a, *radius, *border, *ink),
            Kind::Text {
                text,
                px,
                bold,
                centred,
                lines,
            } => self.words(canvas, a, text, (*px, *bold, *centred, *lines), node.icon),
            Kind::Icon(icon, side) => {
                self.icon(canvas, *icon, *side, cx - side / 2, cy);
            }
            Kind::Status(status) => self.status(canvas, a, status),
            Kind::Row(row) => self.row(canvas, a, row),
            Kind::Segment {
                label,
                selected,
                first,
                last,
            } => self.segment(canvas, a, (label, node.icon), *selected, (*first, *last)),
            Kind::Button {
                label,
                filled,
                icon,
            } => self.button(canvas, a, label, *filled, node.icon.or(*icon)),
            Kind::Strong { label, filled, px } => {
                self.strong(canvas, a, (label, node.icon), *filled, *px)
            }
            Kind::Link(label) => self.link(canvas, a, label),
            Kind::RowButton { label, icon, width } => {
                self.row_button(canvas, a, label, *icon, *width)
            }
            Kind::Plain {
                label,
                bold,
                centred,
            } => self.plain(canvas, a, (label, node.icon), *bold, *centred),
            Kind::Quick {
                icon,
                label,
                on,
                faint,
            } => self.quick(canvas, a, *icon, label, *on, *faint),
            Kind::Handle { up } => self.handle(canvas, cx, cy, self.s(HANDLE_WIDE), *up),
            Kind::ScrollBar { thumb } => scroll_bar(canvas, a, *thumb),
            Kind::Arrow { up, on, .. } => self.arrow(canvas, a, *up, *on),
            Kind::Field {
                text,
                start,
                cursor,
                ..
            } => self.field(canvas, a, text, *start, *cursor),
            Kind::Rich {
                flat,
                range,
                px,
                bold,
                rtl,
            } => self.rich(canvas, a, flat, range, (*px, *bold), *rtl),
            Kind::Tinted(icon, side, ink) => self.tinted(canvas, a, *icon, *side, *ink),
            Kind::Position { at, chapters, rtl } => self.position(canvas, a, *at, chapters, *rtl),
            Kind::Tab => self.tab(canvas, a),
            Kind::Chip(label) => self.chip(canvas, a, label),
            Kind::Chosen(label) => self.chosen(canvas, a, label),
            Kind::CoverBadge(badge) => crate::badges::draw(canvas, self.screen_size, a, *badge),
            Kind::Stack => crate::badges::folder(canvas, self.screen_size, a),
            Kind::Stars(halves) => self.stars(canvas, a, *halves),
            Kind::Key {
                label,
                icon,
                small,
                dark,
            } => self.key(canvas, a, label, *icon, *small, *dark),
            Kind::Cover(index) => self.cover(canvas, a, *index, data),
            Kind::Excerpt {
                text,
                strong,
                place,
            } => self.excerpt(canvas, a, text, strong.clone(), place),
            Kind::Credit {
                name,
                line,
                address,
            } => self.credit(canvas, a, name, line, address),
            Kind::Note { text, centred } => self.note(canvas, a, text, *centred),
            Kind::Sample(language, i) => self.sample(canvas, a, *language, *i, data),
            Kind::Art => art(canvas, a),
            Kind::ReadingLine(line) => self.reading_line(canvas, a, line),
        }
    }

    pub(super) fn handle(&mut self, canvas: &mut Canvas, cx: i32, cy: i32, width: i32, up: bool) {
        let (cx, cy) = (cx as f32, cy as f32);
        let half = width as f32 / 2.0 - self.s(HANDLE_INSIDE) as f32;
        let rise = width as f32 / HANDLE_SLOPE - self.s(2) as f32;
        let tip = if up { -rise } else { rise };
        let points = [(cx - half, cy - tip), (cx, cy + tip), (cx + half, cy - tip)];
        self.icons.line(
            canvas,
            &points,
            self.s(HANDLE_THICK).max(HANDLE_LEAST) as f32,
        );
    }
}

/// The handle that pulls a panel: its width, how far its ends stand inside
/// that, its width against its rise, and its stroke, at least in pixels.
const HANDLE_WIDE: i32 = 110;
const HANDLE_INSIDE: i32 = 3;
const HANDLE_SLOPE: f32 = 10.0;
const HANDLE_THICK: i32 = 5;
const HANDLE_LEAST: i32 = 2;
/// The drawing's corners, in percent of its side, and its frame as a part of
/// its width.
const ART_CORNER_PERCENT: i32 = 11;
const PERCENT: i32 = 100;
const ART_FRAME: (i32, i32) = (7, 400);

/// The drawing, shrunk to the area by averaging, in a frame with slightly
/// rounded corners.
fn art(canvas: &mut Canvas, a: Rect) {
    let side = drawing::DRAWING_SIDE;
    let (w, h) = (a.w.max(1) as usize, a.h.max(1) as usize);
    let radius = a.w.min(a.h) * ART_CORNER_PERCENT / PERCENT;
    // Nothing of the picture shows outside the corners.
    let inside = |x: i32, y: i32| {
        let dx = (radius - x).max(x - (a.w - 1 - radius)).max(0);
        let dy = (radius - y).max(y - (a.h - 1 - radius)).max(0);
        dx * dx + dy * dy <= radius * radius
    };
    for y in 0..h {
        let (y0, y1) = (y * side / h, ((y + 1) * side / h).max(y * side / h + 1));
        for x in 0..w {
            let (x0, x1) = (x * side / w, ((x + 1) * side / w).max(x * side / w + 1));
            let mut sum = 0;
            for row in y0..y1 {
                let line = &drawing::DRAWING[row * side + x0..row * side + x1];
                sum += line.iter().map(|&p| usize::from(p)).sum::<usize>();
            }
            let grey = (sum / ((x1 - x0) * (y1 - y0))) as u8;
            if inside(x as i32, y as i32) {
                canvas.blend(a.x + x as i32, a.y + y as i32, grey, u8::MAX);
            }
        }
    }
    // As thick against the drawing as its own lines.
    canvas.round_frame(a, radius, (a.w * ART_FRAME.0 / ART_FRAME.1).max(1), BLACK);
}

/// Where the icon and the words go from `x`: the icon is before the words as
/// they are read, so at the right of right-to-left ones.
fn order(x: i32, width: i32, side: i32, gap: i32, rtl: bool) -> (i32, i32) {
    if rtl {
        (x + width + gap, x)
    } else {
        (x, x + side + gap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_stands_before_the_words_as_they_are_read() {
        assert_eq!(order(100, 300, 48, 10, false), (100, 158));
        assert_eq!(order(100, 300, 48, 10, true), (410, 100));
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let mut fonts = Fonts::open(&folder).unwrap();
        let style = ScreenSize::PW4.text(crate::size::text::BODY);
        for (words, rtl) in [("اردو", true), ("বাংলা", false), ("Copy", false)] {
            let line = fonts.wrap(words, style, 500.0, 1).pop().unwrap();
            assert_eq!(line.rtl, rtl, "{words}");
        }
    }
}
