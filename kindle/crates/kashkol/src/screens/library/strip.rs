//! The strip of the book being read, above the chips.

use std::path::PathBuf;

use kashkol_services::stats::partial_md5;
use ui::widgets::{Kind, Node};

use super::areas::{cover_size, strip_button, strip_cover, strip_lines};
use super::covers::draw_cover;
use super::{LibraryScreen, Script, Wanted, rounded, script, set_lines, theirs, words};
use crate::canvas::{BLACK, Canvas, LIGHT, Rect};
use crate::cover_cache::BookPreview;
use crate::screens::{Context, components};

/// "5h left", or minutes under an hour.
fn left_words(seconds: u64) -> String {
    let minutes = (seconds + 30) / 60;
    if minutes < 60 {
        format!("{}m left", minutes.max(1))
    } else {
        format!("{}h left", (minutes + 30) / 60)
    }
}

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
        let (title, authors) = (book.title.to_string(), book.authors.to_string());
        let (permille, read, path) = (book.permille, book.read, book.path.clone());
        self.ask_left(context, index, (path.clone(), read, permille));
        let left = context.covers.library.time_left(&path);
        let go = strip_button(&metrics);
        let kind = Kind::Strong {
            label: "Continue".into(),
            filled: false,
            px: 32,
        };
        components(canvas, context, vec![Node::new(theirs(go), kind)]);
        // Urdu is set smaller, on taller lines, and its title keeps to one.
        let (px, tall, most) = match script(&title) {
            Script::Latin => (40, 46, 2),
            Script::Bangla => (38, 48, 2),
            Script::Urdu => (34, 64, 1),
        };
        let (author_px, under) = match script(&authors) {
            Script::Urdu => (28, 52),
            _ => (32, 40),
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
        let percent = format!("{}%", ((permille + 5) / 10).max(1));
        let style = context.style(32);
        // The bar keeps the room of the longest words after it, so that
        // nothing moves when the time comes.
        let longest = context.fonts.single("99% · 999h left", style).width;
        let room = longest.ceil() as i32;
        let text = match left {
            Some(seconds) => format!("{percent} · {}", left_words(seconds)),
            None => percent,
        };
        let line = lines[lines.len() - 1];
        let bar = Rect::new(
            x,
            line.y + (line.h - s(10)) / 2,
            width - room - s(22),
            s(10),
        );
        words(canvas, context, &text, style, bar.x + bar.w + s(22), line);
        let done = (bar.w * i32::from(permille) / 1000).max(bar.h).min(bar.w);
        rounded(canvas, context, bar, bar.h / 2, LIGHT);
        let done = Rect::new(bar.x, bar.y, done, bar.h);
        rounded(canvas, context, done, bar.h / 2, BLACK);
    }

    /// Has the time left in the book in the strip worked out, once for each
    /// state of the book.
    fn ask_left(&mut self, context: &mut Context, index: usize, state: (PathBuf, i64, u16)) {
        let Some(workers) = &context.shared.workers else {
            return;
        };
        if self.asked.as_ref() == Some(&state) {
            return;
        }
        let Some(file) = context.covers.books.get(index).cloned() else {
            return;
        };
        let permille = state.2;
        let task = workers.statistics.run(move |recording, _| {
            let md5 = partial_md5(&file).ok()?;
            recording.statistics.left_of(&md5, permille).ok().flatten()
        });
        self.left = Some((state.0.clone(), task));
        self.asked = Some(state);
    }
}
