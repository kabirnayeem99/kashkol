//! The row of subjects and the order, above the books.

use ui::icons::{self, Icon};
use ui::widgets::{Kind, Node};

use super::areas::CHIPS;
use super::{Chip, LibraryScreen, theirs, words};
use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::library_filter::{picked, subjects_in};
use crate::screens::{Context, components, draw_with_ui};
use crate::view::{SORTS, SubjectFilter};
use ui::size::{self, space, text};

/// The most a chip's words take, the room round them and its least width.
const CHIP_MOST: i32 = 220;
const CHIP_PAD: i32 = 34;
const CHIP_LEAST: i32 = 92;
/// A chip's height with the room round it.
const CHIP_HIGH: i32 = 104;
/// The small arrow of "More": the room before it and its width.
const ARROW_GAP: i32 = space::XS;
const ARROW_WIDE: i32 = 24;
/// Its three points from its left end and the middle of the line, and how
/// thick it is drawn.
const ARROW_POINTS: [(i32, i32); 3] = [(5, -3), (12, 4), (19, -3)];
const ARROW_STROKE: i32 = 3;
/// Between the word of the order and its sign, and left of the word.
const SORT_GAP: i32 = 12;
const SORT_APART: i32 = 18;
/// Between two chips.
const BETWEEN: i32 = 10;

impl LibraryScreen {
    /// The words of a chip, cut short with "…" if it would be too wide.
    fn chip_words(context: &mut Context, text: &str) -> String {
        let most = context.metrics.scale(CHIP_MOST) as f32;
        let style = context.style(text::CHIP).bold();
        let mut words = text.to_owned();
        let mut kept = text.chars().count();
        while kept > 1 && context.fonts.single(&words, style).width > most {
            kept -= 1;
            let start: String = text.chars().take(kept).collect();
            words = format!("{}…", start.trim_end());
        }
        words
    }

    /// How wide a chip with these words is, `more` with its small arrow.
    fn chip_width(context: &mut Context, text: &str, more: bool) -> i32 {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let style = context.style(text::CHIP).bold();
        let text = context.fonts.single(text, style).width.ceil() as i32;
        let arrow = if more { s(ARROW_GAP + ARROW_WIDE) } else { 0 };
        (text + arrow + s(CHIP_PAD)).max(s(CHIP_LEAST))
    }

    fn draw_chip(
        &mut self,
        canvas: &mut Canvas,
        context: &mut Context,
        area: Rect,
        (label, chosen, more): (&str, bool, bool),
        chip: Chip,
    ) {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let ink = if chosen { WHITE } else { BLACK };
        // The node's pill is inset by 12 above and below; 80 of it show.
        let high = s(CHIP_HIGH);
        let pill = Rect::new(area.x, area.y + (area.h - high) / 2, area.w, high);
        let arrow = if more { s(ARROW_GAP + ARROW_WIDE) } else { 0 };
        let text = if more { "" } else { label };
        let kind = if chosen {
            Kind::Chosen(text.to_owned())
        } else {
            Kind::Chip(text.to_owned())
        };
        components(canvas, context, vec![Node::new(theirs(pill), kind)]);
        if more {
            // Words and a small arrow share the pill.
            let style = context.style(text::CHIP).ink(ink);
            let style = if chosen { style.bold() } else { style };
            let room = pill.w - arrow - s(CHIP_PAD);
            let wide = (context.fonts.single(label, style).width.ceil() as i32).min(room);
            let x = pill.x + (pill.w - wide - arrow) / 2;
            words(canvas, context, label, style, x, pill);
            let (x, y) = (
                (x + wide + s(ARROW_GAP)) as f32,
                (pill.y + pill.h / 2) as f32,
            );
            let u = |v: i32| s(v) as f32;
            let points = ARROW_POINTS.map(|(dx, dy)| (x + u(dx), y + u(dy)));
            draw_with_ui(canvas, context.fonts, |c, _| {
                icons::Painter::default().line_in(c, &points, u(ARROW_STROKE).max(1.0), ink)
            });
        }
        self.chips.push((area, chip));
    }

    /// The row of subjects and the order.
    pub(super) fn draw_chips(&mut self, canvas: &mut Canvas, context: &mut Context, top: i32) {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        self.chips.clear();
        let library = &context.covers.library;
        let filter = library.filter.clone();
        let (left, right) = (metrics.margin(), metrics.screen.width - metrics.margin());
        let sort = SORTS
            .iter()
            .find(|s| s.0 == library.sort)
            .map_or("", |s| s.2);
        let within = !filter.folder.as_os_str().is_empty();
        let names = subjects_in(library, &context.covers.books);
        let height = s(CHIPS);
        // The order: its word and the sign.
        let style = context.style(text::MINOR);
        let wide = context.fonts.single(sort, style).width.ceil() as i32;
        let side = s(size::icon::CONTROL);
        let area = Rect::new(
            right - wide - s(SORT_GAP) - side,
            top,
            wide + s(SORT_GAP) + side,
            height,
        );
        words(canvas, context, sort, style, area.x, area);
        draw_with_ui(canvas, context.fonts, |c, _| {
            let y = area.y + (area.h - side) / 2;
            icons::Painter::default().draw(c, Icon(&icons::SORT), right - side, y, side);
        });
        self.chips.push((area, Chip::Sort));
        let end = area.x - s(SORT_APART);
        let other = picked(&filter).map(|o| Self::chip_words(context, &o));
        // With one subject there is nothing to choose.
        if names.len() < 2 && other.is_none() && filter.subject == SubjectFilter::All {
            return;
        }
        let more = other.as_deref().unwrap_or("More");
        let more_width = Self::chip_width(context, more, true);
        let mut list = vec![("All".to_owned(), SubjectFilter::All)];
        list.extend(
            names
                .into_iter()
                .map(|n| (Self::chip_words(context, &n), SubjectFilter::Named(n))),
        );
        if filter.subject == SubjectFilter::Without {
            list.push(("No subject".to_owned(), SubjectFilter::Without));
        }
        // The chosen one comes right after All if it would not be seen.
        let chosen = list.iter().position(|c| c.1 == filter.subject);
        let (room, between) = (end - more_width - s(BETWEEN), s(BETWEEN));
        if let Some(at) = chosen.filter(|&at| at > 1) {
            let upto: i32 = list[..=at]
                .iter()
                .map(|c| Self::chip_width(context, &c.0, false) + between)
                .sum();
            if left + upto - between > room {
                let item = list.remove(at);
                list.insert(1, item);
            }
        }
        let mut x = left;
        for (label, subject) in list {
            let w = Self::chip_width(context, &label, false);
            if x + w > room {
                break;
            }
            let area = Rect::new(x, top, w, height);
            let chosen = filter.subject == subject && other.is_none();
            self.draw_chip(
                canvas,
                context,
                area,
                (&label, chosen, false),
                Chip::Subject(subject),
            );
            x += w + between;
        }
        // A folder has no sheet behind it.
        if within {
            return;
        }
        let area = Rect::new(x, top, more_width, height);
        let label = (more, other.is_some(), true);
        self.draw_chip(canvas, context, area, label, Chip::More);
    }
}
