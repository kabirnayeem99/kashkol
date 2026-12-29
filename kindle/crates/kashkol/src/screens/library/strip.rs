//! The strip of the book being read, above the chips.

use ui::size::text;
use ui::widgets::{Kind, Node};

use super::areas::{cover_size, strip_button, strip_cover, strip_lines};
use super::covers::draw_cover;
use super::{LibraryScreen, Script, Wanted, rounded, script, set_lines, theirs, words};
use crate::canvas::{BLACK, Canvas, LIGHT, Rect};
use crate::catalogue::authors_line;
use crate::cover_cache::BookPreview;
use crate::screens::{Context, components};
use crate::statistics_words::time_left_words;
use reading_data::Progress;

/// The size, line height and most lines of the title, by its script: Urdu is
/// set smaller, on taller lines, and its title keeps to one.
const LATIN_TITLE: (i32, i32, usize) = (text::BODY, 46, 2);
const BANGLA_TITLE: (i32, i32, usize) = (38, 48, 2);
const URDU_TITLE: (i32, i32, usize) = (text::CHIP, 64, 1);
/// The size and line height of the author.
const AUTHOR: (i32, i32) = (text::NOTE, 40);
const URDU_AUTHOR: (i32, i32) = (text::SMALL, 52);
/// The bar of progress, and the room between it and the words after it.
const BAR_HIGH: i32 = 10;
const BAR_APART: i32 = 22;

impl LibraryScreen {
    pub(super) fn draw_head(&mut self, canvas: &mut Canvas, context: &mut Context, index: usize) {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let area = strip_cover(&metrics);
        let preview = context.covers.cached(index, cover_size(area));
        let known = preview.is_some();
        let preview = preview.unwrap_or_else(|| BookPreview {
            titles: context.covers.name_only(index),
            cover: None,
        });
        let drawn = draw_cover(canvas, context, area, &preview, false);
        if !known || !drawn {
            self.pending.push(Wanted::Current);
        }
        let Some(book) = context.covers.library.catalogue.books.get(index) else {
            return;
        };
        let (title, authors) = (book.title.to_string(), authors_line(&book.authors));
        let (progress, read, path) = (book.progress, book.read, book.path.clone());
        let workers = context.shared.workers.as_ref();
        let state = (path.clone(), read, progress);
        self.left.ask(workers, &context.covers.books, index, state);
        let left = context.covers.library.time_left(&path);
        let go = strip_button(&metrics);
        let kind = Kind::Strong {
            label: "Continue".into(),
            filled: false,
            px: text::NOTE,
        };
        components(canvas, context, vec![Node::new(theirs(go), kind)]);
        let (px, tall, most) = match script(&title) {
            Script::Latin => LATIN_TITLE,
            Script::Bangla => BANGLA_TITLE,
            Script::Urdu => URDU_TITLE,
        };
        let (author_px, under) = match script(&authors) {
            Script::Urdu => URDU_AUTHOR,
            _ => AUTHOR,
        };
        let under = (!authors.is_empty()).then_some(under);
        let lines = strip_lines(&metrics, tall, under, most);
        let titles = lines.len() - 1 - usize::from(under.is_some());
        let (x, width) = (lines[0].x, lines[0].w);
        let title_style = context.style(px).bold();
        let wrapped = context
            .fonts
            .wrap(&title, title_style, width as f32, titles);
        // A title of one line leaves the second to the others.
        let lines = strip_lines(&metrics, tall, under, wrapped.len().max(1));
        let at = (x, lines[0].y);
        set_lines(canvas, context, &wrapped, title_style, at, s(tall), None);
        if let Some(under) = under {
            let style = context.style(author_px);
            let authors = context.fonts.wrap(&authors, style, width as f32, 1);
            let at = (x, lines[lines.len() - 2].y);
            set_lines(canvas, context, &authors, style, at, s(under), None);
        }
        let percent = format!("{}%", progress.percent_begun());
        let style = context.style(text::NOTE);
        // The bar keeps the room of the longest words after it, so that
        // nothing moves when the time comes.
        let longest = context.fonts.single("99% · 99h 59m left", style).width;
        let room = longest.ceil() as i32;
        let text = match left {
            Some(seconds) => format!("{percent} · {} left", time_left_words(seconds)),
            None => percent,
        };
        let line = lines[lines.len() - 1];
        let bar = Rect::new(
            x,
            line.y + (line.h - s(BAR_HIGH)) / 2,
            width - room - s(BAR_APART),
            s(BAR_HIGH),
        );
        words(
            canvas,
            context,
            &text,
            style,
            bar.x + bar.w + s(BAR_APART),
            line,
        );
        let done = (bar.w * i32::from(progress.0) / i32::from(Progress::FULL.0))
            .max(bar.h)
            .min(bar.w);
        rounded(canvas, context, bar, bar.h / 2, LIGHT);
        let done = Rect::new(bar.x, bar.y, done, bar.h);
        rounded(canvas, context, done, bar.h / 2, BLACK);
    }
}
