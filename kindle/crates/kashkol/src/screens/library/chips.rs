//! The row of subjects and the order, above the books.

use ui::icons::{self, Icon};
use ui::widgets::{Kind, Node};

use super::areas::CHIPS;
use super::{Chip, LibraryScreen, theirs, words};
use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::screens::{Context, components, draw_with_ui};
use crate::view::{Filter, Language, SORTS, Show, SubjectFilter};

impl LibraryScreen {
    /// The words of a chip, cut short with "…" if it would be too wide.
    fn chip_words(context: &mut Context, text: &str) -> String {
        let most = context.metrics.scale(220) as f32;
        let style = context.style(34).bold();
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
        let style = context.style(34).bold();
        let text = context.fonts.single(text, style).width.ceil() as i32;
        let arrow = if more { s(8 + 24) } else { 0 };
        (text + arrow + s(34)).max(s(92))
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
        let pill = Rect::new(area.x, area.y + (area.h - s(104)) / 2, area.w, s(104));
        let arrow = if more { s(8 + 24) } else { 0 };
        let text = if more { "" } else { label };
        let kind = if chosen {
            Kind::Chosen(text.to_owned())
        } else {
            Kind::Chip(text.to_owned())
        };
        components(canvas, context, vec![Node::new(theirs(pill), kind)]);
        if more {
            // Words and a small arrow share the pill.
            let style = context.style(34).ink(ink);
            let style = if chosen { style.bold() } else { style };
            let room = pill.w - arrow - s(34);
            let wide = (context.fonts.single(label, style).width.ceil() as i32).min(room);
            let x = pill.x + (pill.w - wide - arrow) / 2;
            words(canvas, context, label, style, x, pill);
            let (x, y) = ((x + wide + s(8)) as f32, (pill.y + pill.h / 2) as f32);
            let u = |v: i32| s(v) as f32;
            let points = [
                (x + u(5), y - u(3)),
                (x + u(12), y + u(4)),
                (x + u(19), y - u(3)),
            ];
            draw_with_ui(canvas, context.fonts, |c, _| {
                icons::Painter::default().line_in(c, &points, u(3).max(1.0), ink)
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
        // In a folder, only the subjects of the books in it.
        let books = &context.covers.books;
        let folder = context.covers.library.folder().join(&filter.folder);
        let within = !filter.folder.as_os_str().is_empty();
        let names: Vec<String> = library
            .subjects
            .subjects()
            .into_iter()
            .filter(|c| {
                !within
                    || c.books.iter().any(|&b| {
                        books
                            .get(b as usize)
                            .is_some_and(|p| p.starts_with(&folder))
                    })
            })
            .map(|c| c.name)
            .collect();
        let height = s(CHIPS);
        // The order: its word and the sign.
        let style = context.style(36);
        let wide = context.fonts.single(sort, style).width.ceil() as i32;
        let side = s(56);
        let area = Rect::new(
            right - wide - s(12) - side,
            top,
            wide + s(12) + side,
            height,
        );
        words(canvas, context, sort, style, area.x, area);
        draw_with_ui(canvas, context.fonts, |c, _| {
            let y = area.y + (area.h - side) / 2;
            icons::Painter::default().draw(c, Icon(&icons::SORT), right - side, y, side);
        });
        self.chips.push((area, Chip::Sort));
        let end = area.x - s(18);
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
        let (room, between) = (end - more_width - s(10), s(10));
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

/// What is picked besides a subject, for the chip that says so.
fn picked(filter: &Filter) -> Option<String> {
    let show = match filter.show {
        Show::All => None,
        Show::Unread => Some("Unread"),
        Show::Reading => Some("Reading"),
        Show::Finished => Some("Finished"),
    };
    let language = match filter.language {
        Language::All => None,
        Language::English => Some("English"),
        Language::Bangla => Some("বাংলা"),
        Language::Urdu => Some("اردو"),
    };
    filter
        .author
        .clone()
        .or_else(|| filter.series.clone())
        .or_else(|| show.or(language).map(str::to_owned))
}
