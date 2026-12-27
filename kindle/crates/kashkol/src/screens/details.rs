//! One book: cover, title, author, description, a few facts, and what can be
//! done with it.

use std::path::{Path, PathBuf};

use reading_data::{Locations, ReadingStatus};
use ui::rich::{self, Paragraph};
use ui::screens::Block;
use ui::widgets::{Kind, Look, Node, Row};

use crate::canvas::{BLACK, Canvas, DARK, Rect, WHITE};
use crate::catalog::{Book, Progress};
use crate::description;
use crate::layout::Layout;
use crate::library::{Card, Info};
use crate::screens::library::{draw_cover, rounded};
use crate::screens::nodes;
use crate::screens::{
    Context, Outcome, Refresh, Screen, back_area, back_arrow, boxed, exit_area, header,
};

/// Lines of the description before "Read more".
const SHORT: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    More,
    Finished,
    Delete,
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
    /// Said under the actions when one failed.
    failed: Option<&'static str>,
}

fn body(layout: &Layout) -> Rect {
    let top = layout.header();
    Rect::new(0, top, layout.key.width, layout.key.height - top)
}

fn cover_area(layout: &Layout) -> Rect {
    Rect::new(
        layout.margin(),
        layout.header() + layout.scale(30),
        layout.scale(260),
        layout.scale(390),
    )
}

/// The button that opens the book.
pub fn read_area(layout: &Layout) -> Rect {
    let cover = cover_area(layout);
    Rect::new(
        cover.x + cover.w + layout.scale(40),
        // Below the series line, however long the title is.
        cover.y + cover.h - layout.scale(100),
        layout.scale(300),
        layout.scale(100),
    )
}

/// The author's line.
fn author_area(layout: &Layout) -> Rect {
    let cover = cover_area(layout);
    let x = cover.x + cover.w + layout.scale(40);
    Rect::new(
        x,
        cover.y + layout.scale(140),
        layout.key.width - layout.margin() - x,
        layout.scale(70),
    )
}

fn size_of(path: &Path) -> Option<String> {
    let bytes = std::fs::metadata(path).ok()?.len();
    let tenths = (bytes * 10 + (1 << 19)) >> 20;
    let kind = path.extension()?.to_string_lossy().to_uppercase();
    Some(format!("{kind} · {}.{} MB", tenths / 10, tenths % 10))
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
            failed: None,
        }
    }

    fn index(&self, context: &Context) -> Option<usize> {
        let index = context.library.books.iter().position(|b| *b == self.book)?;
        self.book.is_file().then_some(index)
    }

    fn draw_head(&mut self, canvas: &mut Canvas, context: &mut Context, book: &Book, card: &Card) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let cover = cover_area(&layout);
        draw_cover(canvas, context, cover, card, true);
        let x = cover.x + cover.w + s(40);
        let width = layout.key.width - s(100) - x;
        let style = context.style(48).bold();
        context.fonts.paragraph_lines(
            canvas,
            &card.info.title,
            style,
            (x, cover.y),
            width,
            2,
            false,
        );
        let author = author_area(&layout);
        let style = context.style(36);
        context.fonts.paragraph_lines(
            canvas,
            &card.info.authors,
            style,
            (x, author.y + s(8)),
            width,
            1,
            false,
        );
        if !book.series.is_empty() {
            let series = if book.series_index > 0.0 {
                format!("Book {} of {}", book.series_index, book.series)
            } else {
                book.series.to_string()
            };
            let style = context.style(32).ink(DARK);
            context.fonts.paragraph_lines(
                canvas,
                &series,
                style,
                (x, author.y + author.h + s(4)),
                width,
                1,
                false,
            );
        }
        let read = read_area(&layout);
        rounded(canvas, context, read, s(24), BLACK);
        let label = match book.progress {
            Progress::Reading | Progress::OnHold => "Continue",
            _ => "Read",
        };
        let style = context.style(40).bold().ink(WHITE);
        context
            .fonts
            .label_centred(canvas, label, style, read.x + read.w / 2, read.y + s(64));
        if book.progress != Progress::Unread {
            let text = match book.progress {
                Progress::Read => "Finished".to_owned(),
                _ => format!("{}%", (book.permille + 5) / 10),
            };
            let style = context.style(34);
            let after = read.x + read.w + s(32);
            context
                .fonts
                .label(canvas, &text, style, after, read.y + s(62));
        }
    }

    /// Everything that scrolls, as blocks; the first is the head, which is
    /// drawn apart. With each block, what a tap on it does.
    fn blocks(
        &mut self,
        context: &mut Context,
        book: &Book,
        categories: String,
    ) -> Vec<(Block, Option<Action>)> {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let look = Look::new(layout.key.width, layout.key.height, layout.key.dpi);
        let (x, width) = (layout.margin(), layout.key.width - layout.margin() - s(100));
        let mut blocks = vec![(
            Block {
                height: s(470),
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
                let area = ui::canvas::Rect::new(x, s(16), s(300), s(100));
                let kind = Kind::Button {
                    label: "Read more".into(),
                    filled: false,
                    icon: None,
                };
                let block = Block {
                    height: s(132),
                    nodes: vec![Node::new(area, kind)],
                };
                blocks.push((block, Some(Action::More)));
            }
        }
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
        if !categories.is_empty() {
            blocks.push((row("Categories", categories, false), None));
        }
        if !book.language.is_empty() {
            let name = language_name(&book.language).to_owned();
            blocks.push((row("Language", name, false), None));
        }
        if let Some(file) = size_of(&self.book) {
            blocks.push((row("File", file, false), None));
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
                kept.save().is_ok()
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
        header(canvas, context, "", 0);
        back_arrow(canvas, context);
        self.pending = false;
        self.taps.clear();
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
        let mut blocks = self.blocks(context, &book, categories.join(", "));
        self.heights = blocks.iter().map(|b| b.0.height).collect();
        let area = body(&layout);
        self.top = self.top.min(ui::scroll::last_top(&self.heights, area.h));
        let count = ui::scroll::shown(&self.heights, area.h, self.top);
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
        let mut y = area.y;
        let mut nodes = Vec::new();
        for (block, action) in blocks.drain(..).skip(self.top).take(count) {
            if let Some(action) = action {
                self.taps
                    .push((Rect::new(0, y, layout.key.width, block.height), action));
            }
            for mut node in block.nodes {
                node.area.y += y;
                nodes.push(node);
            }
            y += block.height;
        }
        let look = Look::new(layout.key.width, layout.key.height, layout.key.dpi);
        let wide = look.s(100);
        let column = ui::canvas::Rect::new(look.width - wide, area.y, wide, area.h);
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
        if exit_area(&layout).contains(x, y) {
            return Outcome::Exit;
        }
        if back_area(&layout).contains(x, y) {
            return Outcome::Back;
        }
        let Some(index) = self.index(context) else {
            return Outcome::Nothing;
        };
        if self.top == 0 {
            if read_area(&layout).contains(x, y) {
                return Outcome::Read(self.book.clone());
            }
            // All of this author's books.
            let authors = &context.library.shelf.catalog.books[index].authors;
            if author_area(&layout).contains(x, y) && !authors.is_empty() {
                let author = authors.split(", ").next().map(str::to_owned);
                let shelf = &mut context.library.shelf;
                shelf.filter = crate::view::Filter {
                    author,
                    ..Default::default()
                };
                shelf.arrange();
                return Outcome::Back;
            }
        }
        match self.taps.iter().find(|t| t.0.contains(x, y)).map(|t| t.1) {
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
            layout.scale(608),
        )
    }

    pub fn cancel_area(layout: &Layout) -> Rect {
        let whole = Self::whole(layout);
        Rect::new(
            whole.x + layout.scale(60),
            whole.y + layout.scale(360),
            whole.w - layout.scale(120),
            layout.scale(106),
        )
    }

    pub fn delete_area(layout: &Layout) -> Rect {
        let mut area = Self::cancel_area(layout);
        area.y += layout.scale(126);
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
        boxed(canvas, context, whole);
        let middle = whole.x + whole.w / 2;
        let style = context.style(44).bold();
        let question = format!("Delete “{}” from this Kindle?", self.title.title);
        context.fonts.paragraph_lines(
            canvas,
            &question,
            style,
            (whole.x + s(50), whole.y + s(50)),
            whole.w - s(100),
            3,
            true,
        );
        let style = context.style(34);
        let after = if self.failed {
            "It could not be removed."
        } else {
            "The file is removed. This cannot be undone."
        };
        context
            .fonts
            .label_centred(canvas, after, style, middle, whole.y + s(310));
        let cancel = Self::cancel_area(&layout);
        rounded(canvas, context, cancel, s(24), BLACK);
        let style = context.style(40).bold().ink(WHITE);
        context
            .fonts
            .label_centred(canvas, "Cancel", style, middle, cancel.y + s(68));
        let delete = Self::delete_area(&layout);
        let style = context.style(40);
        context
            .fonts
            .label_centred(canvas, "Delete", style, middle, delete.y + s(68));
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
