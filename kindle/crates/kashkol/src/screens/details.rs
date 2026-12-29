//! One book: cover, title, author, description, a few facts, and what can be
//! done with it.

use std::path::{Path, PathBuf};

use reading_data::RecordFolders;
use ui::canvas::PALE;
use ui::icons::{self, Icon};
use ui::rich::{self, Paragraph};
use ui::screens::Block;
use ui::widgets::{Act, Kind, Node, Row, ScreenSize, corner};

use crate::canvas::{BLACK, Canvas, Rect};
use crate::catalogue::{Book, ReadingStatus};
use crate::cover_cache::{BookPreview, TitleAndAuthors};
use crate::description;
use crate::layout::ScreenMetrics;
use crate::screens::highlights;
use crate::screens::library::draw_cover;
use crate::screens::nodes;
use crate::screens::settings::clock_and_date;
use crate::screens::words::highlights::DrawnHighlights;
use crate::screens::{
    Context, PAGE_TOP, Refresh, STATUS, Screen, ScreenName, ScreenRequest, button_node, components,
    draw_with_ui, head_back_area, page_head,
};
use crate::text::Placing;

/// Lines of the description before "Read more".
const SHORT: usize = 6;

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
        metrics.scale(PAGE_TOP + 16),
        metrics.scale(260),
        metrics.scale(390),
    )
}

/// Where the column beside the cover starts.
fn beside(metrics: &ScreenMetrics) -> i32 {
    let cover = cover_area(metrics);
    cover.x + cover.w + metrics.scale(40)
}

fn size_of(path: &Path) -> Option<String> {
    let bytes = std::fs::metadata(path).ok()?.len();
    let tenths = (bytes * 10 + (1 << 19)) >> 20;
    let kind = path.extension()?.to_string_lossy().to_uppercase();
    Some(format!("{kind} · {}.{} MB", tenths / 10, tenths % 10))
}

/// "3 Jun", from a file's time; nothing for a time that was never set.
fn day_of(time: i64) -> Option<String> {
    let (_, date) = clock_and_date(time, &Default::default());
    let (_, day) = date.split_once(' ')?;
    Some(day.to_owned())
}

fn language_name(code: &str) -> &str {
    match code.get(..2).unwrap_or("") {
        "en" => "English",
        "bn" => "বাংলা",
        "ur" => "اردو",
        "ar" => "العربية",
        _ => code,
    }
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
        let index = context.covers.books.iter().position(|b| *b == self.book)?;
        self.book.is_file().then_some(index)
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
        let style = context.style(48).bold();
        let mut y = context.fonts.paragraph_lines(
            canvas,
            &preview.titles.title,
            style,
            (x, cover.y),
            (width, 2),
            false,
        );
        let series = if book.series_index > 0.0 {
            format!("Book {} of {}", book.series_index, book.series)
        } else {
            book.series.to_string()
        };
        for (text, px, target) in [
            (preview.titles.authors.as_str(), 40, Head::Author),
            (&series, 36, Head::Series),
        ] {
            if text.is_empty() {
                continue;
            }
            let row = Rect::new(x, y, width, s(100));
            let style = context.style(px);
            let top = row.y + (row.h - (style.px * 1.35) as i32) / 2;
            context
                .fonts
                .paragraph_lines(canvas, text, style, (x, top), (width - s(60), 1), false);
            chevron(canvas, context, row, x + width - s(40));
            self.head.push((row, target));
            y += row.h;
        }
        let label = match book.status {
            ReadingStatus::Reading | ReadingStatus::SetAside => "Continue",
            _ => "Read",
        };
        // As small as the one on the library's page.
        let style = context.style(40).bold();
        let wide = context.fonts.single(label, style).width as i32 + s(92);
        let go = Rect::new(x, y + s(12), wide.max(s(300)), s(80));
        components(canvas, context, vec![button_node(go, label, true)]);
        self.head.push((go, Head::Read));
        y = go.y + go.h;
        if book.status != ReadingStatus::Unread {
            let text = match book.status {
                ReadingStatus::Finished => "Finished".to_owned(),
                _ => format!("{}%", ((book.permille + 5) / 10).max(1)),
            };
            let style = context.style(36);
            y = context.fonts.paragraph_lines(
                canvas,
                &text,
                style,
                (x, y + s(12)),
                (width, 1),
                false,
            );
        }
        self.head_height = y.max(cover.y + cover.h) + s(30) - body(&metrics).y;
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
            let area = ui::canvas::Rect::new(x, s(20), s(260), s(80));
            let kind = Kind::Button {
                label: "Read more".into(),
                filled: false,
                icon: None,
            };
            let block = Block {
                height: s(124),
                nodes: vec![Node::new(area, kind)],
            };
            blocks.push((block, Some(Action::More)));
        }
        let gap = Block {
            height: s(24),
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
                    px: 36,
                    bold: false,
                    centred: false,
                    lines: 1,
                };
                Node::new(ui::canvas::Rect::new(at, s(3), wide, s(81)), kind)
            };
            let line = ui::canvas::Rect::new(x, 0, width, s(3).max(1));
            let mut row = Row::new("");
            row.value = value;
            row.rule = false;
            row.one_line = true;
            Block {
                height: s(84),
                nodes: vec![
                    Node::new(line, Kind::Fill(PALE)),
                    text(name.into(), x, width / 3),
                    Node::new(ui::canvas::Rect::new(x, s(3), width, s(81)), Kind::Row(row)),
                ],
            }
        };
        if !subjects.is_empty() {
            let labels: Vec<String> = subjects.iter().map(|c| format!("{c}  ›")).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            let (left, room) = (x + s(240), width - s(240));
            let mut block =
                ui::book::chips(screen, context.fonts, &labels, left, room, false, Act::Back);
            // To the right edge, and centred in the row.
            let end = block.nodes.iter().map(|n| n.area.right()).max();
            let shift = x + width - end.unwrap_or(x + width);
            for node in &mut block.nodes {
                node.area.x += shift;
                node.area.y += s(4);
            }
            let row = fact("Subjects", String::new());
            block.nodes.extend(row.nodes);
            block.height = s(108);
            blocks.push((block, None));
        }
        if !book.language.is_empty() {
            let name = language_name(&book.language).to_owned();
            blocks.push((fact("Language", name), None));
        }
        if let Some(file) = size_of(&self.book) {
            blocks.push((fact("File", file), None));
        }
        if let Some(added) = day_of(book.modified) {
            blocks.push((fact("Added", added), None));
        }
        let rule = ui::canvas::Rect::new(x, s(26), width, s(4).max(1));
        let gap = Block {
            height: s(30),
            nodes: vec![Node::new(rule, Kind::Fill(BLACK))],
        };
        blocks.push((gap, None));
        let row = |title: &str, value: String, chevron| {
            let mut row = Row::new(title);
            row.value = value;
            row.chevron = chevron;
            row.one_line = true;
            Block {
                height: s(110),
                nodes: vec![Node::new(
                    ui::canvas::Rect::new(x, 0, width, s(110)),
                    Kind::Row(row),
                )],
            }
        };
        if marked > 0 {
            let block = row("Highlights", marked.to_string(), true);
            blocks.push((block, Some(Action::Highlights)));
        }
        let data = context.shared.sources.data.as_deref();
        let names = data
            .zip(self.book.to_str())
            .map_or_else(Vec::new, |(d, b)| reading_data::collections(d, b));
        if !names.is_empty() {
            blocks.push((row("Collections", names.join(", "), false), None));
        }
        if context.shared.sources.data.is_some() {
            let label = if book.status == ReadingStatus::Finished {
                "Mark as not finished"
            } else {
                "Mark as finished"
            };
            blocks.push((row(label, String::new(), false), Some(Action::Finished)));
        }
        blocks.push((
            row("Delete from this Kindle", String::new(), true),
            Some(Action::Delete),
        ));
        if let Some(failed) = self.failed {
            blocks.push((row(failed, String::new(), false), None));
        }
        blocks
    }

    /// How many highlights the book has.
    fn marked(&self, context: &Context) -> usize {
        let data = context.shared.sources.data.as_deref();
        data.zip(self.book.to_str())
            .and_then(|(data, path)| RecordFolders::own(data).open(path).ok())
            .map_or(0, |kept| DrawnHighlights::read(&kept).list().len())
    }

    fn finish(&mut self, context: &mut Context) {
        let Some(index) = self.index(context) else {
            return;
        };
        let finished =
            context.covers.library.catalogue.books[index].status != ReadingStatus::Finished;
        let data = context.shared.sources.data.as_deref();
        let saved = data.zip(self.book.to_str()).is_some_and(|(data, path)| {
            let now = std::time::UNIX_EPOCH
                .elapsed()
                .map_or(0, |d| d.as_secs() as i64);
            let today = reading_data::format_datetime(now, 0);
            RecordFolders::own(data).open(path).is_ok_and(|mut kept| {
                let status = if finished {
                    reading_data::ReadingStatus::Finished
                } else {
                    reading_data::ReadingStatus::Reading
                };
                kept.set_status(status, today.get(..10).unwrap_or(&today));
                // Finished anew: it gives way until it is read again.
                (!finished || reading_data::set_read_again(data, path, false).is_ok())
                    && kept.save().is_ok()
            })
        });
        if saved {
            let status = if finished {
                ReadingStatus::Finished
            } else {
                ReadingStatus::Reading
            };
            context.covers.library.set_status(index, status);
            self.failed = None;
        } else {
            self.failed = Some("This could not be saved.");
        }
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
            let style = context.style(36);
            context.fonts.label_centred(
                canvas,
                "This book is no longer there.",
                style,
                metrics.screen.width / 2,
                metrics.screen.height * 2 / 5,
            );
            return;
        };
        if self.about.is_none() {
            let html = context.covers.description_html(index);
            self.about = Some(html.map_or_else(Vec::new, |h| description::paragraphs(&h)));
        }
        let library = &context.covers.library;
        let book = library.catalogue.books[index].clone();
        let subjects: Vec<String> = library
            .subjects
            .subjects()
            .into_iter()
            .filter(|c| c.books.contains(&(index as u64)))
            .map(|c| c.name)
            .collect();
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
        let marked = self.marked(context);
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
        let column = ui::canvas::Rect::new(screen.width - screen.s(70), area.y, wide, area.h);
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
            let mut filter = crate::view::Filter::default();
            if target == Head::Author {
                filter.author = book.authors.split(", ").next().map(str::to_owned);
            } else {
                filter.series = Some(book.series.to_string());
            }
            let library = &mut context.covers.library;
            library.filter = filter;
            library.arrange();
            return ScreenRequest::Home;
        }
        let pill = self.pills.iter().find(|p| p.0.contains(x, y));
        if let Some((_, name)) = pill {
            // The books of that subject.
            let library = &mut context.covers.library;
            library.filter = crate::view::Filter {
                subject: crate::view::SubjectFilter::Named(name.clone()),
                ..Default::default()
            };
            library.arrange();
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
}

impl Delete {
    pub fn new(book: PathBuf, title: TitleAndAuthors) -> Self {
        Delete {
            book,
            title,
            failed: false,
        }
    }

    pub fn whole(metrics: &ScreenMetrics) -> Rect {
        Rect::new(
            (metrics.screen.width - metrics.scale(800)) / 2,
            metrics.scale(460),
            metrics.scale(800),
            metrics.scale(582),
        )
    }

    pub fn cancel_area(metrics: &ScreenMetrics) -> Rect {
        let whole = Self::whole(metrics);
        Rect::new(
            whole.x + metrics.scale(60),
            whole.y + metrics.scale(316),
            whole.w - metrics.scale(120),
            metrics.scale(106),
        )
    }

    pub fn delete_area(metrics: &ScreenMetrics) -> Rect {
        let mut area = Self::cancel_area(metrics);
        area.y += metrics.scale(126);
        area.h = metrics.scale(116);
        area
    }
}

impl Screen for Delete {
    fn area(&self, metrics: &ScreenMetrics) -> Option<Rect> {
        Some(Self::whole(metrics))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let whole = Self::whole(&metrics);
        let panel = Kind::Box {
            radius: s(corner::BOX),
            border: s(4).max(1),
            ink: BLACK,
        };
        let area = ui::canvas::Rect::new(whole.x, whole.y, whole.w, whole.h);
        components(canvas, context, vec![Node::new(area, panel)]);
        let style = context.style(48).bold();
        let question = format!("Delete “{}” from this Kindle?", self.title.title);
        context.fonts.paragraph_lines(
            canvas,
            &question,
            style,
            (whole.x + s(50), whole.y + s(44)),
            (whole.w - s(100), 2),
            true,
        );
        let after = if self.failed {
            "It could not be removed."
        } else {
            "The file is removed. This cannot be undone."
        };
        context.fonts.paragraph_lines(
            canvas,
            after,
            context.style(40),
            (whole.x + s(60), whole.y + s(188)),
            (whole.w - s(120), 2),
            true,
        );
        let delete = Self::delete_area(&metrics);
        let buttons = vec![
            button_node(Self::cancel_area(&metrics), "Cancel", true),
            // The second choice of a question is not bold.
            Node::new(
                ui::canvas::Rect::new(delete.x, delete.y, delete.w, delete.h),
                Kind::Plain {
                    label: "Delete".into(),
                    bold: false,
                    centred: true,
                },
            ),
        ];
        components(canvas, context, buttons);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let metrics = context.metrics;
        if Self::delete_area(&metrics).contains(x, y) {
            if context.covers.delete(&self.book) {
                return ScreenRequest::Home;
            }
            self.failed = true;
            return ScreenRequest::Update(Refresh::Partial);
        }
        if Self::cancel_area(&metrics).contains(x, y) || !Self::whole(&metrics).contains(x, y) {
            return ScreenRequest::Back;
        }
        ScreenRequest::Nothing
    }
}

/// The chevron of a row that leads on, from `x`.
fn chevron(canvas: &mut Canvas, context: &mut Context, row: Rect, x: i32) {
    let side = context.metrics.scale(40);
    let y = row.y + (row.h - side) / 2;
    draw_with_ui(canvas, context.fonts, |c, _| {
        icons::Painter::default().draw(c, Icon(&icons::NEXTP), x, y, side);
    });
}

#[cfg(test)]
mod tests;
