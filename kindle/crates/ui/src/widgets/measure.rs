//! What text takes: the heights of lines, the parts of a row and the button
//! in one.

use super::{Kind, Node, Row, ScreenSize, Tail};
use crate::canvas::Rect;
use crate::icons::Icon;
use crate::parts::sign;
use crate::text::{Fonts, Line};

/// How a row's parts share its width.
pub struct RowText {
    pub title: Vec<Line>,
    pub sub: Vec<Line>,
    pub value: Option<Line>,
    pub text_x: i32,
    pub title_height: f32,
    pub sub_height: f32,
}

/// A line's share of a block whose lines are `each` apart. Nastaliq says itself
/// that it needs more.
pub fn line_height(line: &Line, each: f32) -> f32 {
    if line.ascent * 1.4 > line.height + 0.5 {
        line.height.max(each)
    } else {
        each
    }
}

pub fn height_of(lines: &[Line], each: f32) -> f32 {
    lines.iter().map(|l| line_height(l, each)).sum()
}

/// The room over a found result's words and under its place, and between the two.
pub(super) const ABOVE: i32 = 14;
pub(super) const BETWEEN: i32 = 10;

/// The height a row needs for two lines of words in the script of `sample`, and
/// the place under them.
pub fn excerpt_row(screen_size: ScreenSize, fonts: &mut Fonts, sample: &str, width: i32) -> i32 {
    let style = screen_size.text(36);
    let lines = fonts.wrap(sample, style, width as f32, 1);
    let each = 1.35 * style.px;
    let line = lines.first().map_or(each, |l| line_height(l, each));
    // The place names a chapter, which may be in the same script.
    let small = screen_size.text(32);
    let lines = fonts.wrap(sample, small, width as f32, 1);
    let each = 1.35 * small.px;
    let place = lines.first().map_or(each, |l| line_height(l, each));
    (2.0 * line + place).ceil() as i32 + screen_size.s(2 * ABOVE + BETWEEN)
}

/// Lays out a row's texts for a row `width` wide.
pub fn row_text(screen_size: ScreenSize, fonts: &mut Fonts, row: &Row, width: i32) -> RowText {
    let text_x = if row.icon.is_some() {
        screen_size.s(64 + 28)
    } else {
        0
    };
    let mut free = width - text_x;
    free -= screen_size.s(row.reserve);
    if row.chevron {
        free -= screen_size.s(40 + 28);
    }
    free -= match row.tail {
        Tail::None => 0,
        Tail::Switch(_) => screen_size.s(128 + 28),
        Tail::Radio(_) => screen_size.s(52 + 28),
        Tail::Lock => screen_size.s(44 + 28),
    };
    let value = if row.value.is_empty() {
        None
    } else {
        let px = if row.quiet { 32 } else { 38 };
        let mut lines = fonts.wrap(&row.value, screen_size.text(px), free as f32 * 0.6, 1);
        lines.pop()
    };
    if let Some(line) = &value {
        free -= line.width.ceil() as i32 + screen_size.s(28);
    }
    let mut title_style = screen_size.text(40);
    if row.bold {
        title_style = title_style.bold();
    }
    let most = if row.one_line { 1 } else { 2 };
    let title = fonts.wrap(&row.title, title_style, free.max(1) as f32, most);
    let sub = fonts.wrap(&row.sub, screen_size.text(32), free.max(1) as f32, 2);
    let title_height = height_of(&title, 1.35 * title_style.px);
    let sub_height = height_of(&sub, 1.3 * screen_size.text(32).px);
    RowText {
        title,
        sub,
        value,
        text_x,
        title_height,
        sub_height,
    }
}

/// The part of a [`Kind::RowButton`]'s area that shows.
pub fn row_button_box(screen_size: ScreenSize, area: Rect, width: i32) -> Rect {
    let tall = screen_size.s(60).min(area.h);
    let width = width.min(area.w);
    Rect::new(
        area.x + (area.w - width) / 2,
        area.y + (area.h - tall) / 2,
        width,
        tall,
    )
}

/// A row button whose visible right edge is at `right`, in a row from `top`
/// that is `height` high. Give it its act.
pub fn row_button(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    label: &str,
    icon: Option<Icon>,
    (right, top, height): (i32, i32, i32),
) -> Node {
    let icon = icon.or_else(|| sign(label));
    let words = fonts.single(label, screen_size.text(32)).width.ceil() as i32;
    let picture = icon.map_or(0, |_| screen_size.s(40 + 10));
    let width = (words + picture + 2 * screen_size.s(22)).max(screen_size.s(90));
    let area = Rect::new(right - width, top, width, height);
    let kind = Kind::RowButton {
        label: label.into(),
        icon,
        width,
    };
    Node::new(area, kind)
}
