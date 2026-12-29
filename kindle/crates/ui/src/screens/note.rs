//! The page a note is typed on: Cancel and Save, the words it is about, and a
//! box of several lines over the keyboard.

use std::ops::Range;

use super::{Build, State};
use crate::canvas::{BLACK, Rect};
use crate::data::{Action, Key, Purpose};
use crate::parts::sign;
use crate::size::{height, line, space, text};
use crate::text::Fonts;
use crate::widgets::{Act, Kind, NO_CURSOR, Node, corner};

/// The most letters a note takes.
pub(crate) const MOST: usize = 5000;

/// The two buttons at the top: their width, and how far down they stand.
const BUTTON_WIDE: i32 = 260;
const BUTTON_TOP: i32 = 92;
/// The room left and right of the buttons and the box.
const SIDE: i32 = space::XL;
const TITLE_PX: i32 = 46;
/// The marked words: how far down, how high and how far inside the sides.
const QUOTE_TOP: i32 = 212;
const QUOTE_HIGH: i32 = 96;
const QUOTE_INSET: i32 = 20;
/// The box the note is typed in, and its room above the keyboard.
const BOX_TOP: i32 = 320;
const ABOVE_KEYBOARD: i32 = 12;
/// The room inside the box: around the lines, left of them, and right of them
/// for the scroll bar.
const LINES_INSET: i32 = 14;
const LINES_LEFT: i32 = 28;
const SCROLL_ROOM: i32 = 80;
/// The height of a line, and of one in Nastaliq, which hangs far below it.
const LINE_HIGH: i32 = 66;
const NASTALIQ_HIGH: i32 = 92;
/// The scroll bar's column: how far inside the box it starts, and its width.
const SCROLL_IN: i32 = 90;
const SCROLL_WIDE: i32 = 100;

/// The lines of `text` no wider than `width`, as byte ranges that together hold
/// all but the line ends. `measure` gives the width of some of it.
fn lines(text: &str, width: f32, mut measure: impl FnMut(&str) -> f32) -> Vec<Range<usize>> {
    let mut all = Vec::new();
    let mut offset = 0;
    for paragraph in text.split('\n') {
        let (mut start, mut at, mut used) = (0, 0, 0.0);
        for word in paragraph.split_inclusive(' ') {
            let bare = measure(word.trim_end_matches(' '));
            if at > start && used + bare > width {
                all.push(offset + start..offset + at);
                (start, used) = (at, 0.0);
            }
            if bare > width {
                // A word too long for a line is cut where it fills one.
                for (i, c) in word.char_indices() {
                    let end = at + i + c.len_utf8();
                    if at + i > start && measure(&paragraph[start..end]) > width {
                        all.push(offset + start..offset + at + i);
                        start = at + i;
                    }
                }
                used = measure(&paragraph[start..at + word.len()]);
            } else {
                used += measure(word);
            }
            at += word.len();
        }
        all.push(offset + start..offset + paragraph.len());
        offset += paragraph.len() + 1;
    }
    all
}

/// The line the cursor is in: where one line wraps into the next, the next.
fn line_of(lines: &[Range<usize>], cursor: usize) -> usize {
    lines
        .iter()
        .rposition(|l| l.start <= cursor)
        .unwrap_or_default()
}

impl Build<'_> {
    pub(super) fn note_entry(&mut self, state: &State) {
        let bar = Rect::new(0, 0, self.screen_width(), self.scaled(height::STATUS));
        self.head_status(bar);
        let button = |x, wide: i32, y| Rect::new(x, y, wide, self.scaled(height::TOUCH));
        let (side, high) = (self.scaled(SIDE), self.scaled(BUTTON_TOP));
        let wide = self.scaled(BUTTON_WIDE);
        let cancel = button(side, wide, high);
        let save = button(self.screen_width() - side - wide, wide, high);
        for (area, label, filled, act) in [
            (cancel, "Cancel", false, Action::NoteCancel),
            (save, "Save", true, Action::Entered(Purpose::Note)),
        ] {
            let kind = Kind::Button {
                label: label.into(),
                filled,
                icon: None,
            };
            let mut node = Node::new(area, kind).act(Act::Do(act));
            node.icon = sign(label);
            self.built.fixed.push(node);
        }
        let title = Rect::new(cancel.right(), high, save.x - cancel.right(), cancel.h);
        let words = |text: &str, px, bold, centred, lines| Kind::Text {
            text: text.into(),
            px,
            bold,
            centred,
            lines,
        };
        let name = words("Note", TITLE_PX, true, true, 1);
        self.built.fixed.push(Node::new(title, name));
        let about = self.data.get(Key::ActionName).text();
        let quote = Rect::new(
            side + self.scaled(QUOTE_INSET),
            self.scaled(QUOTE_TOP),
            self.screen_width() - 2 * self.scaled(SIDE + QUOTE_INSET),
            self.scaled(QUOTE_HIGH),
        );
        let about = words(about, text::CHIP, false, false, 2);
        self.built.fixed.push(Node::new(quote, about));
        let above = if state.hidden {
            self.screen_size.height
        } else {
            self.keyboard(state.board, "New line", Purpose::Note)
        };
        let top = self.scaled(BOX_TOP);
        // Clear of the tab that puts the keyboard away.
        let bottom = above - self.scaled(ABOVE_KEYBOARD);
        let boxed = Rect::new(
            side,
            top,
            self.screen_width() - 2 * side,
            (bottom - top).max(0),
        );
        let frame = Kind::Box {
            radius: self.scaled(corner::BOX),
            border: self.scaled(line::RULE).max(1),
            ink: BLACK,
        };
        self.built.fixed.push(Node::new(boxed, frame));
        self.note_lines(boxed, state);
        self.built.body = Rect::default();
    }

    fn note_lines(&mut self, boxed: Rect, state: &State) {
        let text = self.data.get(Key::Entry).text();
        let cursor = state.cursor.unwrap_or(text.len()).min(text.len());
        let cursor = (0..=cursor)
            .rev()
            .find(|&i| text.is_char_boundary(i))
            .unwrap_or(0);
        let style = self.screen_size.text(text::BODY);
        let left = boxed.x + self.scaled(LINES_LEFT);
        let width = boxed.w - self.scaled(LINES_LEFT + SCROLL_ROOM);
        let edge = self.scaled(line::RULE).max(1);
        let fonts = &mut *self.fonts;
        let room = (width - 2 * edge) as f32;
        let mut widths = state.widths.borrow_mut();
        let lines = lines(text, room, |t| match widths.get(t) {
            Some(&width) => width,
            None => {
                let width = fonts.single(t, style).width;
                widths.insert(t.to_owned(), width);
                width
            }
        });
        let urdu = text.chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c));
        let high = self.scaled(if urdu { NASTALIQ_HIGH } else { LINE_HIGH });
        let inner = boxed.inset(self.scaled(LINES_INSET));
        let view = (inner.h / high).max(1) as usize;
        let at = line_of(&lines, cursor);
        let mut top = state.note_top.get().min(lines.len().saturating_sub(view));
        if !state.scrolled {
            top = top.clamp(at.saturating_sub(view - 1), at);
        }
        state.note_top.set(top);
        for (n, range) in lines.iter().enumerate().skip(top).take(view) {
            let row = Rect::new(left, inner.y + (n - top) as i32 * high, width, high);
            let shown = &text[range.clone()];
            let line = self.fonts.single(shown, style);
            let mut stops = Fonts::stops(shown, &line);
            let wraps = lines.get(n + 1).is_some_and(|next| next.start == range.end);
            if wraps && shown.ends_with(' ') {
                stops.retain(|s| s.1 < shown.len());
            }
            let start = if line.rtl {
                width - line.width.ceil() as i32 - edge
            } else {
                edge
            };
            let cursor = if n == at {
                let want = cursor - range.start;
                let before = Fonts::stops(shown, &line);
                let x = before.iter().rfind(|s| s.1 <= want).map_or(0.0, |s| s.0);
                start + x.round() as i32
            } else {
                NO_CURSOR
            };
            let kind = Kind::Field {
                text: shown.to_owned(),
                start,
                cursor,
                stops: stops
                    .into_iter()
                    .map(|s| (start + s.0.round() as i32, range.start + s.1))
                    .collect(),
            };
            self.built.fixed.push(Node::new(row, kind).act(Act::Cursor));
        }
        // Under the text, a tap goes to its end.
        let used = lines.len().saturating_sub(top).min(view) as i32 * high;
        if used < inner.h {
            let rest = Rect::new(left, inner.y + used, width, inner.h - used);
            let kind = Kind::Field {
                text: String::new(),
                start: 0,
                cursor: NO_CURSOR,
                stops: vec![(0, text.len())],
            };
            self.built
                .fixed
                .push(Node::new(rest, kind).act(Act::Cursor));
        }
        if lines.len() > view {
            let column = Rect::new(
                boxed.right() - self.scaled(SCROLL_IN),
                inner.y,
                self.scaled(SCROLL_WIDE),
                inner.h,
            );
            let steps = vec![1; lines.len()];
            let bar = crate::scroll::nodes(self.screen_size, column, &steps, view as i32, top);
            self.built.fixed.extend(bar);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten to a letter.
    fn wide(text: &str) -> f32 {
        text.chars().count() as f32 * 10.0
    }

    #[test]
    fn lines_break_at_spaces_and_cut_what_is_longer_than_a_line() {
        let of = |text: &'static str| -> Vec<&'static str> {
            let all = lines(text, 100.0, wide);
            all.into_iter().map(|r| &text[r]).collect()
        };
        assert_eq!(of(""), [""]);
        assert_eq!(of("one two three"), ["one two ", "three"]);
        assert_eq!(of("a\n\nb"), ["a", "", "b"]);
        assert_eq!(of("abcdefghijklmn op"), ["abcdefghij", "klmn op"]);
        let ranges = lines("one two three\nfour", 100.0, wide);
        assert_eq!(line_of(&ranges, 0), 0);
        assert_eq!(line_of(&ranges, 8), 1, "where it wraps, the next line");
        assert_eq!(line_of(&ranges, 13), 1, "the end of a paragraph");
        assert_eq!(line_of(&ranges, 14), 2);
    }
}
