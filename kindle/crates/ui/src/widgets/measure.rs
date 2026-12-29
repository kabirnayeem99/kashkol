//! What text takes: the heights of lines, the parts of a row and the button
//! in one.

use super::{Kind, Node, Row, ScreenSize, Tail};
use crate::canvas::Rect;
use crate::icons::Icon;
use crate::parts::sign;
use crate::size::{icon, text};
use crate::text::{Fonts, Line};

/// A line whose letters rise this much against its height, by more than half a
/// pixel, is of a script that needs its own room.
const TALL_SCRIPT: f32 = 1.4;
const HALF_PIXEL: f32 = 0.5;

/// The parts of a row: its icon, the room beside each part, and what stands at
/// its end.
pub(super) const ROW_ICON: i32 = crate::size::icon::ARROW;
pub(super) const BESIDE: i32 = 28;
pub(super) const CHEVRON: i32 = 40;
pub(super) const SWITCH_WIDE: i32 = 128;
pub(super) const RADIO: i32 = 52;
pub(super) const LOCK: i32 = 44;
/// The value at a row's end, and the share of the free width it may take.
pub(super) const VALUE: i32 = 38;
const VALUE_SHARE: f32 = 0.6;
/// The second line of a row: its lines and how far apart they are.
const SUB_LINES: usize = 2;
pub(super) const SUB_APART: f32 = 1.3;

/// A row button: its height, its icon, the room beside its words and the least
/// it is wide.
const BUTTON_HIGH: i32 = 60;
pub(super) const BUTTON_ICON: i32 = 40;
const BUTTON_PAD: i32 = 22;
const BUTTON_LEAST: i32 = 90;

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
    if line.ascent * TALL_SCRIPT > line.height + HALF_PIXEL {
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
    let style = screen_size.text(text::MINOR);
    let lines = fonts.wrap(sample, style, width as f32, 1);
    let each = text::LINE_APART * style.px;
    let line = lines.first().map_or(each, |l| line_height(l, each));
    // The place names a chapter, which may be in the same script.
    let small = screen_size.text(text::NOTE);
    let lines = fonts.wrap(sample, small, width as f32, 1);
    let each = text::LINE_APART * small.px;
    let place = lines.first().map_or(each, |l| line_height(l, each));
    (2.0 * line + place).ceil() as i32 + screen_size.s(2 * ABOVE + BETWEEN)
}

/// Lays out a row's texts for a row `width` wide.
pub fn row_text(screen_size: ScreenSize, fonts: &mut Fonts, row: &Row, width: i32) -> RowText {
    let text_x = if row.icon.is_some() {
        screen_size.s(ROW_ICON + BESIDE)
    } else {
        0
    };
    let mut free = width - text_x;
    free -= screen_size.s(row.reserve);
    if row.chevron {
        free -= screen_size.s(CHEVRON + BESIDE);
    }
    free -= match row.tail {
        Tail::None => 0,
        Tail::Switch(_) => screen_size.s(SWITCH_WIDE + BESIDE),
        Tail::Radio(_) => screen_size.s(RADIO + BESIDE),
        Tail::Lock => screen_size.s(LOCK + BESIDE),
    };
    let value = if row.value.is_empty() {
        None
    } else {
        let px = if row.quiet { text::NOTE } else { VALUE };
        let mut lines = fonts.wrap(
            &row.value,
            screen_size.text(px),
            free as f32 * VALUE_SHARE,
            1,
        );
        lines.pop()
    };
    if let Some(line) = &value {
        free -= line.width.ceil() as i32 + screen_size.s(BESIDE);
    }
    let mut title_style = screen_size.text(text::BODY);
    if row.bold {
        title_style = title_style.bold();
    }
    let most = if row.one_line { 1 } else { 2 };
    let title = fonts.wrap(&row.title, title_style, free.max(1) as f32, most);
    let sub = fonts.wrap(
        &row.sub,
        screen_size.text(text::NOTE),
        free.max(1) as f32,
        SUB_LINES,
    );
    let title_height = height_of(&title, text::LINE_APART * title_style.px);
    let sub_height = height_of(&sub, SUB_APART * screen_size.text(text::NOTE).px);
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
    let tall = screen_size.s(BUTTON_HIGH).min(area.h);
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
    let words = fonts
        .single(label, screen_size.text(text::NOTE))
        .width
        .ceil() as i32;
    let picture = icon.map_or(0, |_| screen_size.s(BUTTON_ICON + icon::GAP));
    let width = (words + picture + 2 * screen_size.s(BUTTON_PAD)).max(screen_size.s(BUTTON_LEAST));
    let area = Rect::new(right - width, top, width, height);
    let kind = Kind::RowButton {
        label: label.into(),
        icon,
        width,
    };
    Node::new(area, kind)
}
