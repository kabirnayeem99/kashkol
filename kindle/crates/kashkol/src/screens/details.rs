//! One book: cover, title, author, description, a few facts, and what can be
//! done with it.

use std::path::{Path, PathBuf};

use reading_data::{Locations, ReadingStatus};
use ui::canvas::PALE;
use ui::icons::{self, Icon};
use ui::rich::{self, Paragraph};
use ui::screens::Block;
use ui::widgets::{Act, Kind, Look, Node, Row};

use crate::canvas::{BLACK, Canvas, Rect};
use crate::catalog::{Book, Progress};
use crate::description;
use crate::layout::Layout;
use crate::library::{Card, Info};
use crate::screens::highlights;
use crate::screens::library::draw_cover;
use crate::screens::nodes;
use crate::screens::settings::clock_and_date;
use crate::screens::words::marks::Marks;
use crate::screens::{
    Context, Outcome, PAGE_TOP, Place, Refresh, STATUS, Screen, button_node, components,
    head_back_area, page_head,
};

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

pub struct Details {
    book: PathBuf,
    /// The cover is still to be read.
    pending: bool,
    about: Option<Vec<Paragraph>>,
    /// The whole description is shown.
    whole: bool,
    top: usize,
    heights: Vec<i32>,
    taps: Vec<(Rect, Action)>,
    /// What can be tapped beside the cover, and the height of it all.
    head: Vec<(Rect, Head)>,
    head_height: i32,
    /// The category pills as last drawn.
    pills: Vec<(Rect, String)>,
    /// Said under the actions when one failed.
    failed: Option<&'static str>,
}

fn body(layout: &Layout) -> Rect {
    let top = layout.scale(PAGE_TOP);
    Rect::new(0, top, layout.key.width, layout.key.height - top)
}

pub(crate) fn cover_area(layout: &Layout) -> Rect {
    Rect::new(
        layout.margin(),
        layout.scale(PAGE_TOP + 16),
        layout.scale(260),
        layout.scale(390),
    )
}

/// Where the column beside the cover starts.
fn beside(layout: &Layout) -> i32 {
    let cover = cover_area(layout);
    cover.x + cover.w + layout.scale(40)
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

impl Details {
    pub fn new(book: PathBuf) -> Self {
        Details {
            book,
            pending: false,
            about: None,
            whole: false,
            top: 0,
            heights: Vec::new(),
            taps: Vec::new(),
            head: Vec::new(),
            head_height: 0,
            pills: Vec::new(),
            failed: None,
        }
    }

    fn index(&self, context: &Context) -> Option<usize> {
        let index = context.library.books.iter().position(|b| *b == self.book)?;
        self.book.is_file().then_some(index)
    }

    /// The cover and, beside it, the title, who wrote it, its series and the
    /// button, one under the other.
    fn draw_head(&mut self, canvas: &mut Canvas, context: &mut Context, book: &Book, card: &Card) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let cover = cover_area(&layout);
        draw_cover(canvas, context, cover, card, true);
        self.head.clear();
        let x = beside(&layout);
        let width = layout.key.width - layout.margin() - x;
        let style = context.style(48).bold();
        let mut y = context.fonts.paragraph_lines(
            canvas,
            &card.info.title,
            style,
            (x, cover.y),
            width,
            2,
            false,
        );
        let series = if book.series_index > 0.0 {
            format!("Book {} of {}", book.series_index, book.series)
        } else {
            book.series.to_string()
        };
        for (text, px, target) in [
            (card.info.authors.as_str(), 40, Head::Author),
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
                .paragraph_lines(canvas, text, style, (x, top), width - s(60), 1, false);
            chevron(canvas, context, row, x + width - s(40));
            self.head.push((row, target));
            y += row.h;
        }
        let label = match book.progress {
            Progress::Reading | Progress::OnHold => "Continue",
            _ => "Read",
        };
        // As small as the one on the library's page.
        let style = context.style(40).bold();
        let wide = context.fonts.single(label, style).width as i32 + s(92);
        let go = Rect::new(x, y + s(12), wide.max(s(300)), s(80));
        components(canvas, context, vec![button_node(go, label, true)]);
        self.head.push((go, Head::Read));
        y = go.y + go.h;
        if book.progress != Progress::Unread {
            let text = match book.progress {
                Progress::Read => "Finished".to_owned(),
                _ => format!("{}%", ((book.permille + 5) / 10).max(1)),
            };
            let style = context.style(36);
            y = context.fonts.paragraph_lines(
                canvas,
                &text,
                style,
                (x, y + s(12)),
                width,
                1,
                false,
            );
        }
        self.head_height = y.max(cover.y + cover.h) + s(30) - body(&layout).y;
    }

    /// Everything that scrolls, as blocks; the first is the head, which is
    /// drawn apart. With each block, what a tap on it does.
    fn blocks(
        &mut self,
        context: &mut Context,
        book: &Book,
        categories: &[String],
        marked: usize,
    ) -> Vec<(Block, Option<Action>)> {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let look = Look::new(layout.key.width, layout.key.height, layout.key.dpi);
        let (x, width) = (layout.margin(), layout.key.width - 2 * layout.margin());
        let mut blocks = vec![(
            Block {
                height: self.head_height,
                nodes: Vec::new(),
            },
            None,
        )];
        let about = self.about.get_or_insert_with(Vec::new);
        if !about.is_empty() {
            let limit = (!self.whole).then_some(SHORT);
            let mut cut = false;
            context.shared.with_ui(&mut Canvas::new(0, 0), |_, fonts| {
                let (lines, more) = rich::blocks(look, fonts, about, x, width, limit);
                cut = more;
                blocks.extend(lines.into_iter().map(|b| (b, None)));
            });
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
        }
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
        if !categories.is_empty() {
            let labels: Vec<String> = categories.iter().map(|c| format!("{c}  ›")).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            let (left, room) = (x + s(240), width - s(240));
            let mut chips = None;
            context.shared.with_ui(&mut Canvas::new(0, 0), |_, fonts| {
                let more = Act::Back;
                chips = Some(ui::book::chips(
                    look, fonts, &labels, left, room, false, more,
                ));
            });
            if let Some(mut block) = chips {
                // To the right edge, and centred in the row.
                let end = block.nodes.iter().map(|n| n.area.right()).max();
                let shift = x + width - end.unwrap_or(x + width);
                for node in &mut block.nodes {
                    node.area.x += shift;
                    node.area.y += s(4);
                }
                let row = fact("Categories", String::new());
                block.nodes.extend(row.nodes);
                block.height = s(108);
                blocks.push((block, None));
            }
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
            let label = if book.progress == Progress::Read {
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
            .and_then(|(data, path)| Locations::own(data).open(path).ok())
            .map_or(0, |kept| Marks::read(&kept).list().len())
    }

    fn finish(&mut self, context: &mut Context) {
        let Some(index) = self.index(context) else {
            return;
        };
        let finished = context.library.shelf.catalog.books[index].progress != Progress::Read;
        let data = context.shared.sources.data.as_deref();
        let saved = data.zip(self.book.to_str()).is_some_and(|(data, path)| {
            let now = std::time::UNIX_EPOCH
                .elapsed()
                .map_or(0, |d| d.as_secs() as i64);
            let today = reading_data::format_datetime(now, 0);
            Locations::own(data).open(path).is_ok_and(|mut kept| {
                let status = if finished {
                    ReadingStatus::Finished
                } else {
                    ReadingStatus::Reading
                };
                kept.set_status(status, today.get(..10).unwrap_or(&today));
                // Finished anew: it gives way until it is read again.
                (!finished || reading_data::set_read_again(data, path, false).is_ok())
                    && kept.save().is_ok()
            })
        });
        if saved {
            let progress = if finished {
                Progress::Read
            } else {
                Progress::Reading
            };
            context.library.shelf.mark(index, progress);
            self.failed = None;
        } else {
            self.failed = Some("This could not be saved.");
        }
    }
}

impl Screen for Details {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        page_head(canvas, context, "Book details");
        self.pending = false;
        self.taps.clear();
        self.pills.clear();
        let Some(index) = self.index(context) else {
            let style = context.style(36);
            context.fonts.label_centred(
                canvas,
                "This book is no longer there.",
                style,
                layout.key.width / 2,
                layout.key.height * 2 / 5,
            );
            return;
        };
        if self.about.is_none() {
            let html = context.library.description_html(index);
            self.about = Some(html.map_or_else(Vec::new, |h| description::paragraphs(&h)));
        }
        let shelf = &context.library.shelf;
        let book = shelf.catalog.books[index].clone();
        let categories: Vec<String> = shelf
            .categories
            .categories()
            .into_iter()
            .filter(|c| c.books.contains(&(index as u64)))
            .map(|c| c.name)
            .collect();
        // Its height is known once it has been drawn.
        if self.top == 0 {
            let size = cover_size(&layout);
            let card = context.library.cached(index, size).unwrap_or_else(|| {
                self.pending = true;
                Card {
                    info: context.library.name_only(index),
                    cover: None,
                }
            });
            self.draw_head(canvas, context, &book, &card);
        }
        let marked = self.marked(context);
        let mut blocks = self.blocks(context, &book, &categories, marked);
        self.heights = blocks.iter().map(|b| b.0.height).collect();
        let area = body(&layout);
        self.top = self.top.min(ui::scroll::last_top(&self.heights, area.h));
        let count = ui::scroll::shown(&self.heights, area.h, self.top);
        let mut y = area.y;
        let mut nodes = Vec::new();
        for (block, action) in blocks.drain(..).skip(self.top).take(count) {
            if let Some(action) = action {
                self.taps
                    .push((Rect::new(0, y, layout.key.width, block.height), action));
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
        let look = Look::new(layout.key.width, layout.key.height, layout.key.dpi);
        let wide = look.s(100);
        let column = ui::canvas::Rect::new(look.width - look.s(70), area.y, wide, area.h);
        nodes.extend(ui::scroll::nodes(
            look,
            column,
            &self.heights,
            area.h,
            self.top,
            false,
        ));
        nodes::render(&mut Default::default(), canvas, context.shared, look, nodes);
    }

    fn busy(&self) -> bool {
        self.pending
    }

    fn work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.pending = false;
        let size = cover_size(&context.layout);
        if let Some(index) = self.index(context)
            && let Some(card) = context.library.card(index, size)
        {
            draw_cover(canvas, context, cover_area(&context.layout), &card, true);
        }
        vec![context.whole()]
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        if head_back_area(&layout).contains(x, y) {
            return Outcome::Back;
        }
        if y < layout.scale(STATUS) {
            return Outcome::Open(Place::QuickPanel);
        }
        let Some(index) = self.index(context) else {
            return Outcome::Nothing;
        };
        let head = self.head.iter().find(|h| h.0.contains(x, y)).map(|h| h.1);
        if let Some(target) = head.filter(|_| self.top == 0) {
            if target == Head::Read {
                return Outcome::Read(self.book.clone());
            }
            // All of this author's books, or of this series.
            let book = &context.library.shelf.catalog.books[index];
            let mut filter = crate::view::Filter::default();
            if target == Head::Author {
                filter.author = book.authors.split(", ").next().map(str::to_owned);
            } else {
                filter.series = Some(book.series.to_string());
            }
            let shelf = &mut context.library.shelf;
            shelf.filter = filter;
            shelf.arrange();
            return Outcome::Home;
        }
        let pill = self.pills.iter().find(|p| p.0.contains(x, y));
        if let Some((_, name)) = pill {
            // The books of that category.
            let shelf = &mut context.library.shelf;
            shelf.filter = crate::view::Filter {
                category: crate::view::Category::Named(name.clone()),
                ..Default::default()
            };
            shelf.arrange();
            return Outcome::Home;
        }
        match self.taps.iter().find(|t| t.0.contains(x, y)).map(|t| t.1) {
            Some(Action::Highlights) => {
                return Outcome::Push(highlights::of(self.book.clone()));
            }
            Some(Action::More) => self.whole = true,
            Some(Action::Finished) => self.finish(context),
            Some(Action::Delete) => {
                let title = context.library.name_only(index);
                return Outcome::Push(Box::new(Delete::new(self.book.clone(), title)));
            }
            None => return Outcome::Nothing,
        }
        Outcome::Redraw(Refresh::Partial)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        let height = body(&context.layout).h;
        let top = if dy < 0 {
            ui::scroll::down(&self.heights, height, self.top)
        } else {
            ui::scroll::up(&self.heights, height, self.top)
        };
        if top == self.top {
            return Outcome::Nothing;
        }
        self.top = top;
        Outcome::Redraw(Refresh::Partial)
    }
}

fn cover_size(layout: &Layout) -> (usize, usize) {
    let area = cover_area(layout);
    (area.w as usize, area.h as usize)
}

/// Asks before a book's file is removed.
pub struct Delete {
    book: PathBuf,
    title: Info,
    failed: bool,
}

impl Delete {
    pub fn new(book: PathBuf, title: Info) -> Self {
        Delete {
            book,
            title,
            failed: false,
        }
    }

    pub fn whole(layout: &Layout) -> Rect {
        Rect::new(
            (layout.key.width - layout.scale(800)) / 2,
            layout.scale(460),
            layout.scale(800),
            layout.scale(582),
        )
    }

    pub fn cancel_area(layout: &Layout) -> Rect {
        let whole = Self::whole(layout);
        Rect::new(
            whole.x + layout.scale(60),
            whole.y + layout.scale(316),
            whole.w - layout.scale(120),
            layout.scale(106),
        )
    }

    pub fn delete_area(layout: &Layout) -> Rect {
        let mut area = Self::cancel_area(layout);
        area.y += layout.scale(126);
        area.h = layout.scale(116);
        area
    }
}

impl Screen for Delete {
    fn area(&self, layout: &Layout) -> Option<Rect> {
        Some(Self::whole(layout))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let whole = Self::whole(&layout);
        let panel = Kind::Panel {
            radius: s(36),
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
            whole.w - s(100),
            2,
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
            whole.w - s(120),
            2,
            true,
        );
        let delete = Self::delete_area(&layout);
        let buttons = vec![
            button_node(Self::cancel_area(&layout), "Cancel", true),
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

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        if Self::delete_area(&layout).contains(x, y) {
            if context.library.delete(&self.book) {
                return Outcome::Home;
            }
            self.failed = true;
            return Outcome::Update(Refresh::Partial);
        }
        if Self::cancel_area(&layout).contains(x, y) || !Self::whole(&layout).contains(x, y) {
            return Outcome::Back;
        }
        Outcome::Nothing
    }
}

/// The chevron of a row that leads on, from `x`.
fn chevron(canvas: &mut Canvas, context: &mut Context, row: Rect, x: i32) {
    let side = context.layout.scale(40);
    let y = row.y + (row.h - side) / 2;
    context.shared.with_ui(canvas, |c, _| {
        icons::Painter::default().draw(c, Icon(&icons::NEXTP), x, y, side);
    });
}
