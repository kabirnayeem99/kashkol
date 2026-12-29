//! One book: cover, title, author, description, a few facts, and what can be
//! done with it.

use std::path::PathBuf;

use ui::canvas::PALE;
use ui::icons::{self, Icon};
use ui::parts::{Arrange, Choice, DialogLayout, dialog, sign};
use ui::rich::{self, Paragraph};
use ui::screens::Block;
use ui::size::{height, line, text};
use ui::widgets::{Act, Kind, Node, Row, ScreenSize};

use crate::book_details::{
    by_author, collections_of, description_of, facts, finished_label, highlight_count, in_series,
    index_of, of_subject, open_label, progress_of, series_of, subjects_of, toggle_finished,
};
use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::catalogue::Book;
use crate::cover_cache::BookPreview;
use crate::device::refresh::Refresh;
use crate::file_details::TitleAndAuthors;
use crate::layout::ScreenMetrics;
use crate::library_filter::show_only;
use crate::screens::highlights;
use crate::screens::library::draw_cover;
use crate::screens::nodes;
use crate::screens::{
    Context, PAGE_TOP, STATUS, Screen, ScreenName, ScreenRequest, button_node, components,
    draw_with_ui, head_back_area, page_head,
};
use crate::text::{Fonts, Placing};

/// The question before a book is removed: its width and top as the shared
/// dialog has them, and its height with the longest title.
const ASK_WIDE: i32 = 800;
const ASK_TOP: i32 = 440;
const ASK_HIGH: i32 = 700;

/// Lines of the description before "Read more".
const SHORT: usize = 6;

/// The cover: under the title bar, at the left.
const COVER_DOWN: i32 = 16;
const COVER_WIDE: i32 = 260;
const COVER_HIGH: i32 = 390;
/// Between the cover and the column beside it.
const BESIDE: i32 = 40;
/// A row beside the cover that leads on, its arrow and the room kept for it.
const HEAD_ROW: i32 = 100;
const ARROW_SIDE: i32 = 40;
const ARROW_ROOM: i32 = 60;
/// The button that opens the book: its least width, its height and the room
/// for the icon and round the word.
const GO_LEAST: i32 = 300;
const GO_HIGH: i32 = 80;
const GO_ROUND: i32 = 92;
/// Above the button and the line of progress, and under the whole head.
const HEAD_GAP: i32 = 12;
const HEAD_FOOT: i32 = 30;
/// "Read more": its place and the height of its block.
const MORE_DOWN: i32 = 20;
const MORE_WIDE: i32 = 260;
const MORE_HIGH: i32 = 80;
const MORE_BLOCK: i32 = 124;
const AFTER_ABOUT: i32 = 24;
/// A fact: its block, the line over it and the words under the line.
const FACT_HIGH: i32 = 84;
const FACT_LINE: i32 = 3;
const FACT_WORDS: i32 = FACT_HIGH - FACT_LINE;
/// The name of a fact takes this part of the width.
const NAME_PART: i32 = 3;
/// The subjects stand right of their name, a little lower than the fact's
/// words, in a taller block.
const SUBJECTS_LEFT: i32 = 240;
const SUBJECTS_DOWN: i32 = 4;
const SUBJECTS_HIGH: i32 = 108;
/// The black rule between the facts and what can be done, and its block.
const RULE_DOWN: i32 = 26;
const RULE_BLOCK: i32 = 30;
/// Where the scroll bar's column starts, from the right edge.
const BAR_FROM_RIGHT: i32 = 70;
/// Where the line that says the book is gone stands, in fifths of the height.
const GONE_AT: (i32, i32) = (2, 5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Highlights,
    More,
    Finished,
    Delete,
}

/// What a tap beside the cover does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    Read,
    Author,
    Series,
}

pub struct BookDetailsScreen {
    book: PathBuf,
    /// The cover is still to be read.
    pending: bool,
    about: Option<Vec<Paragraph>>,
    /// The whole description is shown.
    whole: bool,
    top: usize,
    /// The description's lines, laid out once for the width given, and
    /// whether "Read more" goes under them.
    laid: Option<(i32, Vec<Block>, bool)>,
    heights: Vec<i32>,
    taps: Vec<(Rect, Action)>,
    /// The triangles of the scroll bar, and the block each moves to the top.
    arrows: Vec<(Rect, usize)>,
    /// What can be tapped beside the cover, and the height of it all.
    head: Vec<(Rect, Head)>,
    head_height: i32,
    /// The subject pills as last drawn.
    pills: Vec<(Rect, String)>,
    /// Said under the actions when one failed.
    failed: Option<&'static str>,
}

fn body(metrics: &ScreenMetrics) -> Rect {
    let top = metrics.scale(PAGE_TOP);
    Rect::new(0, top, metrics.screen.width, metrics.screen.height - top)
}

pub(crate) fn cover_area(metrics: &ScreenMetrics) -> Rect {
    Rect::new(
        metrics.margin(),
        metrics.scale(PAGE_TOP + COVER_DOWN),
        metrics.scale(COVER_WIDE),
        metrics.scale(COVER_HIGH),
    )
}

/// Where the column beside the cover starts.
fn beside(metrics: &ScreenMetrics) -> i32 {
    let cover = cover_area(metrics);
    cover.x + cover.w + metrics.scale(BESIDE)
}

impl BookDetailsScreen {
    pub fn new(book: PathBuf) -> Self {
        BookDetailsScreen {
            book,
            pending: false,
            about: None,
            whole: false,
            top: 0,
            laid: None,
            heights: Vec::new(),
            taps: Vec::new(),
            arrows: Vec::new(),
            head: Vec::new(),
            head_height: 0,
            pills: Vec::new(),
            failed: None,
        }
    }

    fn index(&self, context: &Context) -> Option<usize> {
        index_of(&context.covers.books, &self.book)
    }

    /// The cover and, beside it, the title, who wrote it, its series and the
    /// button, one under the other.
    fn draw_head(
        &mut self,
        canvas: &mut Canvas,
        context: &mut Context,
        book: &Book,
        preview: &BookPreview,
    ) {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let cover = cover_area(&metrics);
        draw_cover(canvas, context, cover, preview, true);
        self.head.clear();
        let x = beside(&metrics);
        let width = metrics.screen.width - metrics.margin() - x;
        let style = context.style(text::TITLE).bold();
        let mut y = context.fonts.paragraph_lines(
            canvas,
            &preview.titles.title,
            style,
            (x, cover.y),
            (width, 2),
            false,
        );
        let series = series_of(book);
        for (text, px, target) in [
            (preview.titles.authors.as_str(), text::BODY, Head::Author),
            (&series, text::MINOR, Head::Series),
        ] {
            if text.is_empty() {
                continue;
            }
            let row = Rect::new(x, y, width, s(HEAD_ROW));
            let style = context.style(px);
            let top = row.y + (row.h - (style.px * text::LINE_APART) as i32) / 2;
            context.fonts.paragraph_lines(
                canvas,
                text,
                style,
                (x, top),
                (width - s(ARROW_ROOM), 1),
                false,
            );
            chevron(canvas, context, row, x + width - s(ARROW_SIDE));
            self.head.push((row, target));
            y += row.h;
        }
        let label = open_label(book.status);
        // As small as the one on the library's page.
        let style = context.style(text::BODY).bold();
        let wide = context.fonts.single(label, style).width as i32 + s(GO_ROUND);
        let go = Rect::new(x, y + s(HEAD_GAP), wide.max(s(GO_LEAST)), s(GO_HIGH));
        let mut button = button_node(go, label, true);
        button.icon = Some(Icon(&icons::READ));
        components(canvas, context, vec![button]);
        self.head.push((go, Head::Read));
        y = go.y + go.h;
        if let Some(text) = progress_of(book) {
            let style = context.style(text::MINOR);
            y = context.fonts.paragraph_lines(
                canvas,
                &text,
                style,
                (x, y + s(HEAD_GAP)),
                (width, 1),
                false,
            );
        }
        self.head_height = y.max(cover.y + cover.h) + s(HEAD_FOOT) - body(&metrics).y;
    }

    /// The description's blocks, "Read more" under them if it is cut, and
    /// the space after; nothing if the book has none.
    fn description(
        &mut self,
        context: &mut Context,
        screen: ScreenSize,
        x: i32,
        width: i32,
    ) -> Vec<(Block, Option<Action>)> {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let mut blocks = Vec::new();
        let about = self.about.get_or_insert_with(Vec::new);
        if about.is_empty() {
            return blocks;
        }
        let limit = (!self.whole).then_some(SHORT);
        let laid = self.laid.get_or_insert_with(|| {
            let (lines, cut) = rich::blocks(screen, context.fonts, about, x, width, limit);
            (width, lines, cut)
        });
        let (lines, cut) = (&laid.1, laid.2);
        // Only their places: what is drawn of them is copied when seen.
        blocks.extend(lines.iter().map(|line| {
            let place = Block {
                height: line.height,
                nodes: Vec::new(),
            };
            (place, None)
        }));
        if cut {
            let area = ui::canvas::Rect::new(x, s(MORE_DOWN), s(MORE_WIDE), s(MORE_HIGH));
            let kind = Kind::Button {
                label: "Read more".into(),
                filled: false,
                icon: sign("Read more"),
            };
            let block = Block {
                height: s(MORE_BLOCK),
                nodes: vec![Node::new(area, kind)],
            };
            blocks.push((block, Some(Action::More)));
        }
        let gap = Block {
            height: s(AFTER_ABOUT),
            nodes: Vec::new(),
        };
        blocks.push((gap, None));
        blocks
    }

    /// Everything that scrolls, as blocks; the first is the head, which is
    /// drawn apart. With each block, what a tap on it does.
    fn blocks(
        &mut self,
        context: &mut Context,
        book: &Book,
        subjects: &[String],
        marked: usize,
    ) -> Vec<(Block, Option<Action>)> {
        let (metrics, shape) = (context.metrics, context.metrics.screen);
        let s = |v| metrics.scale(v);
        let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
        let (x, width) = (metrics.margin(), shape.width - 2 * metrics.margin());
        let mut blocks = vec![(
            Block {
                height: self.head_height,
                nodes: Vec::new(),
            },
            None,
        )];
        blocks.extend(self.description(context, screen, x, width));
        // A fact: its name and what it is, under a pale line.
        let fact = |name: &str, value: String| {
            let text = |text: String, at: i32, wide: i32| {
                let kind = Kind::Text {
                    text,
                    px: text::MINOR,
                    bold: false,
                    centred: false,
                    lines: 1,
                };
                let area = ui::canvas::Rect::new(at, s(FACT_LINE), wide, s(FACT_WORDS));
                Node::new(area, kind)
            };
            let line = ui::canvas::Rect::new(x, 0, width, s(FACT_LINE).max(1));
            let under = ui::canvas::Rect::new(x, s(FACT_LINE), width, s(FACT_WORDS));
            let mut row = Row::new("");
            row.value = value;
            row.rule = false;
            row.one_line = true;
            Block {
                height: s(FACT_HIGH),
                nodes: vec![
                    Node::new(line, Kind::Fill(PALE)),
                    text(name.into(), x, width / NAME_PART),
                    Node::new(under, Kind::Row(row)),
                ],
            }
        };
        if !subjects.is_empty() {
            let labels: Vec<String> = subjects.iter().map(|c| format!("{c}  ›")).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            let (left, room) = (x + s(SUBJECTS_LEFT), width - s(SUBJECTS_LEFT));
            let mut block =
                ui::book::chips(screen, context.fonts, &labels, left, room, false, Act::Back);
            // To the right edge, and centred in the row.
            let end = block.nodes.iter().map(|n| n.area.right()).max();
            let shift = x + width - end.unwrap_or(x + width);
            for node in &mut block.nodes {
                node.area.x += shift;
                node.area.y += s(SUBJECTS_DOWN);
            }
            let row = fact("Subjects", String::new());
            block.nodes.extend(row.nodes);
            block.height = s(SUBJECTS_HIGH);
            blocks.push((block, None));
        }
        for (name, value) in facts(book, &self.book, &context.shared.settings) {
            blocks.push((fact(name, value), None));
        }
        let rule = ui::canvas::Rect::new(x, s(RULE_DOWN), width, s(line::RULE).max(1));
        let gap = Block {
            height: s(RULE_BLOCK),
            nodes: vec![Node::new(rule, Kind::Fill(BLACK))],
        };
        blocks.push((gap, None));
        let row = |title: &str, icon: Option<Icon>, value: String, chevron| {
            let mut row = Row::new(title);
            row.icon = icon;
            row.value = value;
            row.chevron = chevron;
            row.one_line = true;
            Block {
                height: s(height::ROW),
                nodes: vec![Node::new(
                    ui::canvas::Rect::new(x, 0, width, s(height::ROW)),
                    Kind::Row(row),
                )],
            }
        };
        if marked > 0 {
            let block = row("Highlights", sign("Highlights"), marked.to_string(), true);
            blocks.push((block, Some(Action::Highlights)));
        }
        let data = context.shared.sources.data.as_deref();
        let names = collections_of(data, &self.book);
        if !names.is_empty() {
            let icon = Some(Icon(&icons::BOOKS));
            blocks.push((row("Collections", icon, names.join(", "), false), None));
        }
        if context.shared.sources.data.is_some() {
            let label = finished_label(book.status);
            let block = row(label, Some(Icon(&icons::CHECK)), String::new(), false);
            blocks.push((block, Some(Action::Finished)));
        }
        blocks.push((
            row(
                "Delete from this Kindle",
                sign("Delete"),
                String::new(),
                true,
            ),
            Some(Action::Delete),
        ));
        if let Some(failed) = self.failed {
            blocks.push((row(failed, None, String::new(), false), None));
        }
        blocks
    }

    fn finish(&mut self, context: &mut Context) {
        let Some(index) = self.index(context) else {
            return;
        };
        let data = context.shared.sources.data.as_deref();
        let saved = toggle_finished(context.covers, data, &self.book, index);
        self.failed = (!saved).then_some("This could not be saved.");
    }
}

impl Screen for BookDetailsScreen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        page_head(canvas, context, "Book details");
        self.pending = false;
        self.taps.clear();
        self.arrows.clear();
        self.pills.clear();
        let Some(index) = self.index(context) else {
            let style = context.style(text::MINOR);
            context.fonts.label_centred(
                canvas,
                "This book is no longer there.",
                style,
                metrics.screen.width / 2,
                metrics.screen.height * GONE_AT.0 / GONE_AT.1,
            );
            return;
        };
        if self.about.is_none() {
            self.about = Some(description_of(context.covers, index));
        }
        let library = &context.covers.library;
        let book = library.catalogue.books[index].clone();
        let subjects = subjects_of(&library.subjects, index);
        // Its height is known once it has been drawn.
        if self.top == 0 {
            let size = cover_size(&metrics);
            let preview = context.covers.cached(index, size).unwrap_or_else(|| {
                self.pending = true;
                BookPreview {
                    titles: context.covers.name_only(index),
                    cover: None,
                }
            });
            self.draw_head(canvas, context, &book, &preview);
        }
        let marked = highlight_count(context.shared.sources.data.as_deref(), &self.book);
        let mut blocks = self.blocks(context, &book, &subjects, marked);
        self.heights = blocks.iter().map(|b| b.0.height).collect();
        let area = body(&metrics);
        self.top = self.top.min(ui::scroll::last_top(&self.heights, area.h));
        let count = ui::scroll::shown(&self.heights, area.h, self.top);
        let mut y = area.y;
        let mut nodes = Vec::new();
        let screen = ScreenSize::new(
            metrics.screen.width,
            metrics.screen.height,
            metrics.screen.dpi,
        );
        // Rows end where the column of the triangles begins.
        let scrolls = self.heights.iter().sum::<i32>() > area.h;
        let reach = if scrolls {
            screen.s(ui::scroll::REACH)
        } else {
            0
        };
        let across = screen.width - reach;
        let lines = self.laid.as_ref().map_or(&[][..], |laid| &laid.1[..]);
        for (at, (mut block, action)) in blocks.drain(..).enumerate().skip(self.top).take(count) {
            if let Some(action) = action {
                self.taps
                    .push((Rect::new(0, y, across, block.height), action));
            }
            // The description's lines follow the head.
            if let Some(line) = at.checked_sub(1).and_then(|at| lines.get(at)) {
                block.nodes.clone_from(&line.nodes);
            }
            for mut node in block.nodes {
                node.area.y += y;
                if let Kind::Chip(label) = &node.kind {
                    let area = Rect::new(node.area.x, node.area.y, node.area.w, node.area.h);
                    let name = label.trim_end_matches("  ›").to_owned();
                    self.pills.push((area, name));
                }
                nodes.push(node);
            }
            y += block.height;
        }
        let wide = screen.s(ui::scroll::REACH);
        let column = ui::canvas::Rect::new(
            screen.width - screen.s(BAR_FROM_RIGHT),
            area.y,
            wide,
            area.h,
        );
        let bar = ui::scroll::nodes(screen, column, &self.heights, area.h, self.top);
        let arrows = bar.iter().filter_map(|n| ui::scroll::reach(screen, n));
        self.arrows.clear();
        self.arrows
            .extend(arrows.map(|(a, to)| (Rect::new(a.x, a.y, a.w, a.h), to)));
        nodes.extend(bar);
        nodes::render(
            &mut Default::default(),
            canvas,
            context.fonts,
            screen,
            nodes,
        );
    }

    fn has_idle_work(&self) -> bool {
        self.pending
    }

    fn do_idle_work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.pending = false;
        let size = cover_size(&context.metrics);
        if let Some(index) = self.index(context)
            && let Some(preview) = context.covers.preview(index, size)
        {
            draw_cover(
                canvas,
                context,
                cover_area(&context.metrics),
                &preview,
                true,
            );
        }
        vec![context.whole()]
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let metrics = context.metrics;
        if head_back_area(&metrics).contains(x, y) {
            return ScreenRequest::Back;
        }
        if y < metrics.scale(STATUS) {
            return ScreenRequest::Open(ScreenName::QuickPanel);
        }
        // Before all that may lie under them.
        if let Some(&(_, to)) = self.arrows.iter().find(|a| a.0.contains(x, y)) {
            self.top = to;
            return ScreenRequest::Redraw(Refresh::Partial);
        }
        let Some(index) = self.index(context) else {
            return ScreenRequest::Nothing;
        };
        let head = self.head.iter().find(|h| h.0.contains(x, y)).map(|h| h.1);
        if let Some(target) = head.filter(|_| self.top == 0) {
            if target == Head::Read {
                return ScreenRequest::Read(self.book.clone());
            }
            // All of this author's books, or of this series.
            let book = &context.covers.library.catalogue.books[index];
            let filter = if target == Head::Author {
                by_author(book)
            } else {
                in_series(book)
            };
            show_only(&mut context.covers.library, filter);
            return ScreenRequest::Home;
        }
        let pill = self.pills.iter().find(|p| p.0.contains(x, y));
        if let Some((_, name)) = pill {
            // The books of that subject.
            show_only(&mut context.covers.library, of_subject(name));
            return ScreenRequest::Home;
        }
        match self.taps.iter().find(|t| t.0.contains(x, y)).map(|t| t.1) {
            Some(Action::Highlights) => {
                return ScreenRequest::Push(highlights::of(self.book.clone()));
            }
            Some(Action::More) => {
                self.whole = true;
                self.laid = None;
            }
            Some(Action::Finished) => self.finish(context),
            Some(Action::Delete) => {
                let title = context.covers.name_only(index);
                return ScreenRequest::Push(Box::new(Delete::new(self.book.clone(), title)));
            }
            None => return ScreenRequest::Nothing,
        }
        ScreenRequest::Redraw(Refresh::Partial)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        let height = body(&context.metrics).h;
        let top = if dy < 0 {
            ui::scroll::down(&self.heights, height, self.top)
        } else {
            ui::scroll::up(&self.heights, height, self.top)
        };
        if top == self.top {
            return ScreenRequest::Nothing;
        }
        self.top = top;
        ScreenRequest::Redraw(Refresh::Partial)
    }
}

fn cover_size(metrics: &ScreenMetrics) -> (usize, usize) {
    let area = cover_area(metrics);
    (area.w as usize, area.h as usize)
}

/// Asks before a book's file is removed.
pub struct Delete {
    book: PathBuf,
    title: TitleAndAuthors,
    failed: bool,
    /// The box and its two choices, as last drawn.
    drawn: (Rect, Rect, Rect),
}

impl Delete {
    pub fn new(book: PathBuf, title: TitleAndAuthors) -> Self {
        Delete {
            book,
            title,
            failed: false,
            drawn: Default::default(),
        }
    }

    /// Where "Cancel" and "Delete" are, for a book called `title`.
    pub fn choice_areas(metrics: &ScreenMetrics, fonts: &mut Fonts, title: &str) -> [Rect; 2] {
        let asked = Delete::layout(metrics, fonts, title, false);
        [0, 1].map(|at| {
            let a = asked.choices[at].area;
            Rect::new(a.x, a.y, a.w, a.h)
        })
    }

    /// The question about the book called `title`: the box, with "Cancel" and
    /// "Delete" as its choices.
    pub fn layout(
        metrics: &ScreenMetrics,
        fonts: &mut Fonts,
        title: &str,
        failed: bool,
    ) -> DialogLayout {
        let shape = metrics.screen;
        let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
        let question = format!("Delete “{title}” from this Kindle?");
        let after = if failed {
            "It could not be removed."
        } else {
            "The file is removed. This cannot be undone."
        };
        let choices = [("Cancel", true), ("Delete", false)].map(|(label, strong)| Choice {
            label,
            strong,
            icon: sign(label),
        });
        dialog(screen, fonts, &question, after, &choices, Arrange::Stacked)
    }
}

impl Screen for Delete {
    // Room for the tallest the question can be: what is under it is kept
    // before it is drawn.
    fn area(&self, metrics: &ScreenMetrics) -> Option<Rect> {
        let width = metrics.scale(ASK_WIDE);
        Some(Rect::new(
            (metrics.screen.width - width) / 2,
            metrics.scale(ASK_TOP),
            width,
            metrics.scale(ASK_HIGH),
        ))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let title = &self.title.title;
        let laid = Self::layout(&context.metrics, context.fonts, title, self.failed);
        let ours = |a: ui::canvas::Rect| Rect::new(a.x, a.y, a.w, a.h);
        canvas.fill(ours(laid.area), WHITE);
        let [cancel, delete] = [0, 1].map(|i| ours(laid.choices[i].area));
        self.drawn = (ours(laid.area), cancel, delete);
        let nodes = laid.frame.into_iter().chain(laid.choices).collect();
        components(canvas, context, nodes);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let (whole, cancel, delete) = self.drawn;
        if delete.contains(x, y) {
            if context.covers.delete(&self.book) {
                return ScreenRequest::Home;
            }
            self.failed = true;
            // The box grows smaller: what was under it is drawn again.
            return ScreenRequest::Redraw(Refresh::Partial);
        }
        if cancel.contains(x, y) || !whole.contains(x, y) {
            return ScreenRequest::Back;
        }
        ScreenRequest::Nothing
    }
}

/// The chevron of a row that leads on, from `x`.
fn chevron(canvas: &mut Canvas, context: &mut Context, row: Rect, x: i32) {
    let side = context.metrics.scale(ARROW_SIDE);
    let y = row.y + (row.h - side) / 2;
    draw_with_ui(canvas, context.fonts, |c, _| {
        icons::Painter::default().draw(c, Icon(&icons::NEXTP), x, y, side);
    });
}

#[cfg(test)]
mod tests;
