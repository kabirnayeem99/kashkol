//! The library: the book being read, the categories, and the folder stacks and
//! books in a grid moved over in whole rows.

use std::any::Any;
use std::path::PathBuf;

use kashkol_services::Task;
use ui::icons::{self, Icon};
use ui::marks::{self, Mark};
use ui::widgets::{Kind, Look, Node};

use crate::canvas::{BLACK, Canvas, DARK, LIGHT, Rect, WHITE};
use crate::catalog::{Book, Progress};
use crate::decorations;
use crate::layout::Layout;
use crate::library::{Card, Info};
use crate::screens::details::Details;
use crate::screens::nodes;
use crate::screens::test_page::TestPage;
use crate::screens::{
    Context, Outcome, Place, Refresh, Screen, ServicesChanged, boxed, exit_area, header,
};
use crate::shelf::Checked;
use crate::statistics::{self, Overview};
use crate::view::{Category, Filter, Grid, Item, Language, Show, Sort, books_count, counted};

/// A full refresh after this many scrolls.
const FULL_EVERY: u32 = 6;

/// A picture still to be read.
#[derive(Clone, Copy, Debug)]
enum Wanted {
    /// The cover in a place of the grid.
    Cell(usize),
    /// The covers on a folder in a place of the grid.
    Stack(usize),
    /// The cover of the book being read.
    Current,
}

#[derive(Default)]
pub struct LibraryScreen {
    top_row: usize,
    /// Whether the rows below the first have been moved to, which hides the
    /// book being read.
    past_head: bool,
    /// The covers still to be read.
    pending: Vec<Wanted>,
    scrolls: u32,
    /// The list's version that was drawn.
    version: u64,
    /// The filter rows were moved over.
    filter: Filter,
    chips: Vec<(Rect, Chip)>,
    pages: Option<Task<Option<Overview>, ()>>,
    today: Option<(u64, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Chip {
    Category(Category),
    More,
    Sort,
    Up,
}

pub fn menu_area(layout: &Layout) -> Rect {
    let exit = exit_area(layout);
    Rect::new(
        exit.x - layout.scale(120),
        exit.y,
        layout.scale(104),
        exit.h,
    )
}

fn search_area(layout: &Layout) -> Rect {
    let menu = menu_area(layout);
    let left = layout.scale(36);
    Rect::new(left, menu.y, menu.x - layout.scale(24) - left, menu.h)
}

/// The design's search box: a pill with a glass and the word.
fn draw_search(canvas: &mut Canvas, context: &mut Context) {
    let layout = context.layout;
    let area = search_area(&layout);
    let (border, side) = (layout.scale(4).max(1), layout.scale(52));
    let left = area.x + layout.scale(32);
    context.shared.with_ui(canvas, |c, _| {
        c.round_frame(theirs(area), area.h / 2, border, BLACK);
        let y = area.y + (area.h - side) / 2;
        icons::Painter::default().draw(c, Icon(&icons::SEARCH), left, y, side);
    });
    let style = context.style(36).ink(DARK);
    let after = left + side + layout.scale(20);
    let baseline = area.y + area.h / 2 + layout.scale(13);
    context
        .fonts
        .label(canvas, "Search", style, after, baseline);
}

/// The rows of the grid are this far apart.
fn row_height(layout: &Layout) -> i32 {
    layout.cover_height + layout.scale(82)
}

/// Where the chips are without the book being read above them.
fn grid_top(layout: &Layout) -> i32 {
    layout.header() + layout.scale(110)
}

/// The height of the book being read and, if `pages` are known, the line about
/// them.
fn head_height(layout: &Layout, pages: bool) -> i32 {
    layout.scale(if pages { 424 } else { 350 })
}

/// Where the cover in place `slot` of the screen goes, without the book being
/// read above the grid.
pub fn cover_area(layout: &Layout, slot: usize) -> Rect {
    cell(layout, grid_top(layout), slot)
}

fn cell(layout: &Layout, top: i32, slot: usize) -> Rect {
    let (column, row) = (slot as i32 % layout.columns, slot as i32 / layout.columns);
    Rect::new(
        layout.margin() + column * (layout.cover_width + layout.gap()),
        top + row * row_height(layout) + layout.scale(4),
        layout.cover_width,
        layout.cover_height,
    )
}

/// The cover of the book being read.
fn current_area(layout: &Layout) -> Rect {
    Rect::new(
        layout.margin(),
        layout.header() + layout.scale(24),
        layout.scale(200),
        layout.scale(300),
    )
}

fn cover_size(area: Rect) -> (usize, usize) {
    (area.w as usize, area.h as usize)
}

fn look(layout: &Layout) -> Look {
    Look::new(layout.key.width, layout.key.height, layout.key.dpi)
}

fn mark_of(book: &Book) -> Option<Mark> {
    match book.progress {
        Progress::Unread => None,
        Progress::Read => Some(Mark::Finished),
        Progress::Reading | Progress::OnHold => Some(Mark::Read(book.permille)),
    }
}

fn theirs(area: Rect) -> ui::canvas::Rect {
    ui::canvas::Rect::new(area.x, area.y, area.w, area.h)
}

fn draw_mark(canvas: &mut Canvas, context: &mut Context, area: Rect, mark: Option<Mark>) {
    let layout = context.layout;
    let s = |v| layout.scale(v);
    match mark {
        None => {}
        Some(Mark::Finished) => {
            let look = look(&layout);
            context.shared.with_ui(canvas, |c, _| {
                marks::draw(c, look, theirs(area), Mark::Finished)
            });
        }
        // The design's bar, with a white line around it and round ends.
        Some(Mark::Read(permille)) => {
            let (edge, tall) = (s(3).max(1), s(8).max(2));
            let outer = Rect::new(
                area.x + s(11),
                area.y + area.h - s(11) - tall - 2 * edge,
                area.w - 2 * s(11),
                tall + 2 * edge,
            );
            rounded(canvas, context, outer, outer.h / 2, WHITE);
            let bar = Rect::new(outer.x + edge, outer.y + edge, outer.w - 2 * edge, tall);
            rounded(canvas, context, bar, tall / 2, LIGHT);
            let done = bar.w * i32::from(permille.min(1000)) / 1000;
            let done = Rect::new(bar.x, bar.y, done.max(tall).min(bar.w), tall);
            rounded(canvas, context, done, tall / 2, BLACK);
        }
    }
}

/// A filled shape with smooth round corners.
pub(super) fn rounded(
    canvas: &mut Canvas,
    context: &mut Context,
    area: Rect,
    radius: i32,
    grey: u8,
) {
    context
        .shared
        .with_ui(canvas, |c, _| c.round(theirs(area), radius, grey));
}

/// The stand-in for a book without a cover: an ornament with the title and
/// author, drawn once and kept in the cache.
pub fn title_cover(canvas: &mut Canvas, context: &mut Context, area: Rect, info: &Info) {
    let size = (area.w.max(0) as usize, area.h.max(0) as usize);
    let cache = context.shared.sources.cache.clone();
    let pixels = decorations::title_cover(
        cache.as_deref(),
        context.fonts,
        &info.title,
        &info.authors,
        size,
    );
    canvas.image(area.x, area.y, size.0 as u32, &pixels);
}

/// A cover, or its stand-in, with a line around it. A stand-in is drawn anew
/// only if `make`: the first screen does not wait for them. False if one is
/// still to be drawn, and the frame is left empty.
pub(super) fn draw_cover(
    canvas: &mut Canvas,
    context: &mut Context,
    area: Rect,
    card: &Card,
    make: bool,
) -> bool {
    canvas.fill(area, WHITE);
    let mut done = true;
    match &card.cover {
        Some(pixels) => canvas.image(area.x, area.y, area.w as u32, pixels),
        None if make => title_cover(canvas, context, area, &card.info),
        None => {
            let size = (area.w.max(0) as usize, area.h.max(0) as usize);
            let cache = context.shared.sources.cache.as_deref();
            let (title, authors) = (&card.info.title, &card.info.authors);
            match decorations::kept_title_cover(cache, title, authors, size) {
                Some(pixels) => canvas.image(area.x, area.y, size.0 as u32, &pixels),
                None => done = false,
            }
        }
    }
    canvas.frame(area, 1, DARK);
    done
}

/// Where the small cover `at` of a folder's four goes.
fn stacked(layout: &Layout, area: Rect, at: usize, of: usize) -> Rect {
    let front = marks::front(look(layout), theirs(area));
    let gap = layout.scale(8);
    let width = ((front.w - 3 * gap) / 2).min((front.h - 3 * gap) / 3);
    let height = width * 3 / 2;
    let (column, row) = (at as i32 % 2, at as i32 / 2);
    let across = if of == 1 { 1 } else { 2 };
    let down = if of > 2 { 2 } else { 1 };
    Rect::new(
        front.x + (front.w - across * width - (across - 1) * gap) / 2 + column * (width + gap),
        front.y + (front.h - down * height - (down - 1) * gap) / 2 + row * (height + gap),
        width,
        height,
    )
}

/// What the grid and the head show, worked out from the list each time.
struct Shown {
    /// The book being read, in the list.
    current: Option<usize>,
    head: bool,
    grid_top: i32,
    grid: Grid,
    /// The top of one more row shows below the whole ones.
    peek: bool,
}

impl Shown {
    /// The items with something on the screen, the first row being `top`.
    fn drawn(&self, top: usize) -> std::ops::Range<usize> {
        let mut drawn = self.grid.visible(top);
        if self.peek {
            drawn.end = (drawn.end + self.grid.columns).min(self.grid.items);
        }
        drawn
    }
}

impl LibraryScreen {
    fn shown(&self, context: &Context) -> Shown {
        let layout = context.layout;
        let shelf = &context.library.shelf;
        let current = shelf
            .catalog
            .current()
            .filter(|_| shelf.filter.folder.as_os_str().is_empty());
        let head = current.is_some() && !self.past_head;
        let mut grid_top = grid_top(&layout);
        if head {
            grid_top += head_height(&layout, self.today.is_some());
        }
        let room = layout.key.height - grid_top;
        // A row may end a little below the screen: only its spacing is lost.
        let rows = ((room + layout.scale(12)) / row_height(&layout)).max(1);
        let peek = room - rows * row_height(&layout) > layout.scale(80);
        let rows = rows as usize;
        Shown {
            peek,
            current,
            head,
            grid_top,
            grid: Grid {
                columns: layout.columns as usize,
                rows,
                items: shelf.items.len(),
            },
        }
    }

    pub fn top_row(&self) -> usize {
        self.top_row
    }

    /// The book of a place in the grid: a folder has none.
    fn book_of(context: &Context, item: usize) -> Option<usize> {
        match context.library.shelf.items.get(item)? {
            Item::Book(index) => Some(*index as usize),
            Item::Folder { .. } => None,
        }
    }

    fn draw_cell(
        canvas: &mut Canvas,
        context: &mut Context,
        area: Rect,
        item: usize,
        card: Option<Card>,
        make: bool,
    ) -> bool {
        let layout = context.layout;
        let below = Rect::new(
            area.x - layout.gap() / 2 + 2,
            area.y + area.h,
            area.w + layout.gap() - 4,
            row_height(&layout) - area.h - layout.scale(4),
        );
        canvas.fill(below, WHITE);
        let mut done = true;
        let caption = match context.library.shelf.items.get(item) {
            Some(Item::Folder {
                name,
                books,
                covers,
                ..
            }) => {
                let text = format!("{name} · {books}");
                let covers = covers.clone();
                Self::draw_stack(canvas, context, area, &covers);
                text
            }
            Some(Item::Book(index)) => {
                let index = *index as usize;
                let card = card.unwrap_or_else(|| Card {
                    info: context.library.name_only(index),
                    cover: None,
                });
                done = draw_cover(canvas, context, area, &card, make);
                let mark = context
                    .library
                    .shelf
                    .catalog
                    .books
                    .get(index)
                    .and_then(mark_of);
                draw_mark(canvas, context, area, mark);
                card.info.title
            }
            None => return done,
        };
        let style = context.style(25);
        context.fonts.paragraph_lines(
            canvas,
            &caption,
            style,
            (below.x, below.y + layout.scale(4)),
            below.w,
            2,
            true,
        );
        done
    }

    /// A folder: two sheets, the front one with up to four of its covers.
    fn draw_stack(canvas: &mut Canvas, context: &mut Context, area: Rect, covers: &[u32]) {
        canvas.fill(area, WHITE);
        let look = look(&context.layout);
        context
            .shared
            .with_ui(canvas, |c, _| marks::folder(c, look, theirs(area)));
        let layout = context.layout;
        for (at, &index) in covers.iter().enumerate() {
            let small = stacked(&layout, area, at, covers.len());
            // Only what takes no work: the rest stays an empty frame.
            let card = context.library.cached(index as usize, cover_size(small));
            if let Some(pixels) = card.and_then(|c| c.cover) {
                canvas.image(small.x, small.y, small.w as u32, &pixels);
            }
            canvas.frame(small, 1, DARK);
        }
    }

    fn draw_head(&mut self, canvas: &mut Canvas, context: &mut Context, index: usize) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let area = current_area(&layout);
        let card = context.library.cached(index, cover_size(area));
        let known = card.is_some();
        let card = card.unwrap_or_else(|| Card {
            info: context.library.name_only(index),
            cover: None,
        });
        let drawn = draw_cover(canvas, context, area, &card, false);
        if !known || !drawn {
            self.pending.push(Wanted::Current);
        }
        let Some(book) = context.library.shelf.catalog.books.get(index) else {
            return;
        };
        let (permille, chapter) = (book.permille, book.chapter.clone());
        let x = area.x + area.w + s(40);
        let width = layout.key.width - layout.margin() - x;
        let style = context.style(44).bold();
        let mut y = context.fonts.paragraph_lines(
            canvas,
            &card.info.title,
            style,
            (x, area.y),
            width,
            2,
            false,
        );
        for (text, px) in [(card.info.authors.as_str(), 32), (&chapter, 28)] {
            let style = context.style(px);
            y = context
                .fonts
                .paragraph_lines(canvas, text, style, (x, y + s(8)), width, 1, false);
        }
        // The button and how far the book is, side by side.
        let go = continue_area(&layout);
        rounded(canvas, context, go, layout.scale(24), BLACK);
        let style = context.style(40).bold().ink(WHITE);
        context
            .fonts
            .label_centred(canvas, "Continue", style, go.x + go.w / 2, go.y + s(50));
        let left = go.x + go.w + s(32);
        let bar = Rect::new(
            left,
            go.y + s(48),
            layout.key.width - layout.margin() - left,
            s(16),
        );
        let done = (bar.w * i32::from(permille) / 1000).max(bar.h).min(bar.w);
        rounded(canvas, context, bar, bar.h / 2, LIGHT);
        let done = Rect::new(bar.x, bar.y, done, bar.h);
        rounded(canvas, context, done, bar.h / 2, BLACK);
        let style = context.style(32).bold();
        let percent = format!("{}%", (permille + 5) / 10);
        context
            .fonts
            .label(canvas, &percent, style, left, go.y + s(30));
    }

    fn draw_today(&self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        let Some((today, week)) = self.today else {
            return;
        };
        let top = layout.header() + s(340);
        let width = layout.key.width - 2 * layout.margin();
        canvas.fill(Rect::new(layout.margin(), top, width, s(3).max(1)), LIGHT);
        let pages = counted(today as usize, "page");
        let text = format!("{pages} today · {week} this week");
        let style = context.style(36);
        context
            .fonts
            .label(canvas, &text, style, layout.margin(), top + s(52));
    }

    fn draw_chip(
        &mut self,
        canvas: &mut Canvas,
        context: &mut Context,
        area: Rect,
        label: &str,
        chosen: bool,
        chip: Chip,
    ) {
        let kind = if chosen {
            Kind::Chosen(label.to_owned())
        } else {
            Kind::Chip(label.to_owned())
        };
        let node = Node::new(theirs(area), kind);
        let look = look(&context.layout);
        nodes::render(
            &mut Default::default(),
            canvas,
            context.shared,
            look,
            vec![node],
        );
        self.chips.push((area, chip));
    }

    /// The row of categories and the order; in a folder, the way back and its
    /// name.
    fn draw_chips(&mut self, canvas: &mut Canvas, context: &mut Context, top: i32) {
        let layout = context.layout;
        let s = |v| layout.scale(v);
        self.chips.clear();
        let shelf = &context.library.shelf;
        let filter = shelf.filter.clone();
        let (left, right) = (layout.margin(), layout.key.width - layout.margin());
        let sort = match shelf.sort {
            Sort::Recent => "Recent",
            Sort::Title => "Title",
            Sort::Author => "Author",
            Sort::Added => "Added",
        };
        let names: Vec<String> = shelf
            .categories
            .categories()
            .into_iter()
            .map(|c| c.name)
            .collect();
        let width = |context: &mut Context, text: &str| {
            let style = context.style(34);
            (context.fonts.single(text, style).width as i32 + s(56)).min(s(320))
        };
        let sort_width = width(context, sort);
        let sort_area = Rect::new(right - sort_width, top, sort_width, s(100));
        self.draw_chip(canvas, context, sort_area, sort, false, Chip::Sort);
        let end = sort_area.x - s(20);
        if !filter.folder.as_os_str().is_empty() {
            let back = Rect::new(left, top, s(160), s(100));
            self.draw_chip(canvas, context, back, "Back", false, Chip::Up);
            let name = filter
                .folder
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let style = context.style(40).bold();
            let x = back.x + back.w + s(20);
            context.fonts.paragraph_lines(
                canvas,
                &name,
                style,
                (x, top + s(24)),
                end - x,
                1,
                false,
            );
            return;
        }
        let other = picked(&filter);
        let more = other.as_deref().unwrap_or("More");
        let more_width = width(context, more);
        let mut list = vec![("All".to_owned(), Category::All)];
        list.extend(names.into_iter().map(|n| (n.clone(), Category::Named(n))));
        if filter.category == Category::Without {
            list.push(("No category".to_owned(), Category::Without));
        }
        // The chosen one comes right after All if it would not be seen.
        let chosen = list.iter().position(|c| c.1 == filter.category);
        let room = end - more_width - s(10);
        if let Some(at) = chosen.filter(|&at| at > 1) {
            let upto: i32 = list[..=at]
                .iter()
                .map(|c| width(context, &c.0) + s(10))
                .sum();
            if left + upto > room {
                let item = list.remove(at);
                list.insert(1, item);
            }
        }
        let mut x = left;
        for (label, category) in list {
            let w = width(context, &label);
            if x + w > room {
                break;
            }
            let area = Rect::new(x, top, w, s(100));
            let chosen = filter.category == category && other.is_none();
            self.draw_chip(
                canvas,
                context,
                area,
                &label,
                chosen,
                Chip::Category(category),
            );
            x += w + s(10);
        }
        let area = Rect::new(x.min(room), top, more_width, s(100));
        self.draw_chip(canvas, context, area, more, other.is_some(), Chip::More);
    }

    fn scroll_bar(&self, canvas: &mut Canvas, layout: &Layout, shown: &Shown) {
        let rows = shown.grid.total_rows();
        if rows <= shown.grid.rows {
            return;
        }
        let top = shown.grid_top + layout.scale(4);
        let track = layout.key.height - top - layout.scale(4);
        let thumb = ((i64::from(track) * shown.grid.rows as i64 / rows as i64) as i32)
            .max(layout.scale(30));
        let last = shown.grid.last_top().max(1) as i64;
        let offset = i64::from(track - thumb) * (self.top_row as i64).min(last) / last;
        let x = layout.key.width - layout.scale(9);
        canvas.fill(Rect::new(x + layout.scale(2), top, 2, track), LIGHT);
        canvas.fill(
            Rect::new(x, top + offset as i32, layout.scale(6).max(2), thumb),
            BLACK,
        );
    }

    /// Moves a screenful of rows, repeating the last one. False at the end.
    fn step(&mut self, context: &Context, down: bool) -> bool {
        let shown = self.shown(context);
        let grid = shown.grid;
        if down {
            if grid.total_rows() <= self.top_row + grid.rows {
                return false;
            }
            // With a row glimpsed below, that one is next; else the last
            // row is shown again.
            let step = grid.rows - usize::from(!shown.peek && grid.rows > 1);
            if shown.head {
                self.past_head = true;
                self.top_row = step;
            } else {
                self.top_row += step.max(1);
            }
            let after = self.shown(context).grid;
            self.top_row = self.top_row.min(after.last_top());
        } else if self.top_row == 0 {
            if !self.past_head || shown.current.is_none() {
                return false;
            }
            self.past_head = false;
        } else {
            let step = grid.rows - usize::from(!shown.peek && grid.rows > 1);
            self.top_row = self.top_row.saturating_sub(step);
        }
        true
    }

    /// The item of the grid at a point.
    fn item_at(&self, x: i32, y: i32, context: &Context) -> Option<usize> {
        let layout = context.layout;
        let shown = self.shown(context);
        shown
            .drawn(self.top_row)
            .enumerate()
            .find(|&(slot, _)| {
                let mut area = cell(&layout, shown.grid_top, slot);
                area.h = row_height(&layout) - layout.scale(8);
                area.contains(x, y)
            })
            .map(|(_, item)| item)
    }

    /// The book being read, or the one in the grid, at a point.
    fn book_at(&self, x: i32, y: i32, context: &Context) -> Option<PathBuf> {
        let shown = self.shown(context);
        let index = match shown.current {
            Some(current) if shown.head && current_area(&context.layout).contains(x, y) => current,
            _ => Self::book_of(context, self.item_at(x, y, context)?)?,
        };
        context.library.books.get(index).cloned()
    }

    /// Asks the statistics for the pages read, off the event loop.
    fn ask_pages(&mut self, context: &mut Context) {
        let Some(services) = &context.shared.services else {
            return;
        };
        let now = std::time::UNIX_EPOCH
            .elapsed()
            .map_or(0, |d| d.as_secs() as i64);
        self.pages = Some(
            services
                .statistics
                .run(move |recording, _| statistics::overview(&recording.statistics, now).ok()),
        );
    }

    fn redraw(&mut self) -> Outcome {
        Outcome::Redraw(Refresh::Partial)
    }
}

/// The button that goes on with the book being read.
fn continue_area(layout: &Layout) -> Rect {
    let cover = current_area(layout);
    Rect::new(
        cover.x + cover.w + layout.scale(40),
        cover.y + cover.h - layout.scale(72),
        layout.scale(250),
        layout.scale(72),
    )
}

/// What is picked besides a category, for the chip that says so.
fn picked(filter: &Filter) -> Option<String> {
    let show = match filter.show {
        Show::All => None,
        Show::Unread => Some("Unread"),
        Show::Reading => Some("Reading"),
        Show::Read => Some("Read"),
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

impl Screen for LibraryScreen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        context.library.shelf.notice_reading();
        if context.library.shelf.wants_check() {
            let post = context.shared.post.clone();
            context.library.shelf.start(move || post.send(Checked));
            self.ask_pages(context);
        }
        if self.filter != context.library.shelf.filter {
            // Another list starts at its top.
            self.filter = context.library.shelf.filter.clone();
            (self.top_row, self.past_head) = (0, false);
        }
        self.version = context.library.shelf.version;
        let shown = self.shown(context);
        self.top_row = self.top_row.min(shown.grid.last_top());
        self.pending.clear();
        header(canvas, context, "", 0);
        let books = context.library.books.len();
        if HIDDEN.contains(&Place::Search) {
            let style = context.style(44).bold();
            let name = context.fonts.single("Kashkol", style);
            let (x, baseline) = (layout.scale(36), layout.scale(70));
            context
                .fonts
                .draw(canvas, &name, x as f32, baseline as f32, style);
            let style = context.style(28).ink(DARK);
            let after = x + name.width as i32 + layout.scale(36);
            context
                .fonts
                .label(canvas, &books_count(books), style, after, baseline);
        } else {
            draw_search(canvas, context);
        }
        let menu = menu_area(&layout);
        boxed(canvas, context, menu);
        for at in -1..=1 {
            let (x, y) = (
                menu.x + menu.w / 2 + at * layout.scale(24),
                menu.y + menu.h / 2,
            );
            let radius = layout.scale(6).max(1);
            let dot = Rect::new(x - radius, y - radius, 2 * radius, 2 * radius);
            rounded(canvas, context, dot, radius, BLACK);
        }
        if books == 0 {
            let message = context.library.error.unwrap_or("There are no books here.");
            let style = context.style(36);
            context.fonts.label_centred(
                canvas,
                message,
                style,
                layout.key.width / 2,
                layout.key.height * 2 / 5,
            );
            return;
        }
        if let Some(current) = shown.current.filter(|_| shown.head) {
            self.draw_head(canvas, context, current);
            self.draw_today(canvas, context);
        }
        self.draw_chips(canvas, context, shown.grid_top - layout.scale(108));
        for (slot, item) in shown.drawn(self.top_row).enumerate() {
            let area = cell(&layout, shown.grid_top, slot);
            let book = Self::book_of(context, item);
            let card = book.and_then(|index| context.library.cached(index, cover_size(area)));
            let unread = book.is_some() && card.is_none();
            if let Some(Item::Folder { covers, .. }) = context.library.shelf.items.get(item) {
                let size = cover_size(stacked(&layout, area, 0, 1));
                let missing = |&i: &u32| context.library.cached(i as usize, size).is_none();
                if covers.iter().any(missing) {
                    self.pending.push(Wanted::Stack(slot));
                }
            }
            if !Self::draw_cell(canvas, context, area, item, card, false) || unread {
                self.pending.push(Wanted::Cell(slot));
            }
        }
        if context.library.shelf.items.is_empty() {
            let style = context.style(36);
            context.fonts.label_centred(
                canvas,
                &format!("{} here.", books_count(0)),
                style,
                layout.key.width / 2,
                shown.grid_top + layout.scale(100),
            );
        }
        self.scroll_bar(canvas, &layout, &shown);
    }

    fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    fn work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let layout = context.layout;
        if self.pending.is_empty() {
            return Vec::new();
        }
        let shown = self.shown(context);
        match self.pending.remove(0) {
            Wanted::Current => {
                let area = current_area(&layout);
                if let Some(index) = shown.current
                    && let Some(card) = context.library.card(index, cover_size(area))
                {
                    draw_cover(canvas, context, area, &card, true);
                }
            }
            Wanted::Stack(slot) => {
                let item = shown.drawn(self.top_row).start + slot;
                let area = cell(&layout, shown.grid_top, slot);
                if let Some(Item::Folder { covers, .. }) = context.library.shelf.items.get(item) {
                    let size = cover_size(stacked(&layout, area, 0, 1));
                    for index in covers.clone() {
                        context.library.card(index as usize, size);
                    }
                    Self::draw_cell(canvas, context, area, item, None, true);
                }
            }
            Wanted::Cell(slot) => {
                let item = shown.drawn(self.top_row).start + slot;
                let area = cell(&layout, shown.grid_top, slot);
                if let Some(index) = Self::book_of(context, item) {
                    let card = context.library.card(index, cover_size(area));
                    Self::draw_cell(canvas, context, area, item, card, true);
                }
            }
        }
        vec![context.whole()]
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        context.library.shelf.gate.touched();
        let layout = context.layout;
        if exit_area(&layout).contains(x, y) {
            return Outcome::Exit;
        }
        if menu_area(&layout).contains(x, y) {
            return Outcome::Push(Box::new(Menu));
        }
        if !HIDDEN.contains(&Place::Search) && search_area(&layout).contains(x, y) {
            return Outcome::Open(Place::Search);
        }
        let shown = self.shown(context);
        if shown.head
            && continue_area(&layout).contains(x, y)
            && let Some(book) = shown.current.and_then(|i| context.library.books.get(i))
        {
            return Outcome::Read(book.clone());
        }
        let chip = self
            .chips
            .iter()
            .find(|c| c.0.contains(x, y))
            .map(|c| c.1.clone());
        if let Some(chip) = chip {
            let shelf = &mut context.library.shelf;
            match chip {
                Chip::Category(category) => {
                    shelf.filter = Filter {
                        category,
                        ..Filter::default()
                    };
                }
                Chip::Up => {
                    shelf.filter.folder.pop();
                }
                Chip::More => return Outcome::Open(Place::Collections),
                Chip::Sort => {
                    shelf.sort = match shelf.sort {
                        Sort::Recent => Sort::Title,
                        Sort::Title => Sort::Author,
                        Sort::Author => Sort::Added,
                        Sort::Added => Sort::Recent,
                    };
                    (self.top_row, self.past_head) = (0, false);
                }
            }
            shelf.arrange();
            return self.redraw();
        }
        if let Some(item) = self.item_at(x, y, context)
            && let Some(Item::Folder { path, .. }) = context.library.shelf.items.get(item)
        {
            context.library.shelf.filter.folder = path.clone();
            context.library.shelf.arrange();
            return self.redraw();
        }
        self.book_at(x, y, context)
            .map_or(Outcome::Nothing, Outcome::Read)
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        context.library.shelf.gate.touched();
        let index = self
            .book_at(x, y, context)
            .and_then(|path| context.library.books.iter().position(|b| *b == path));
        index.map_or(Outcome::Nothing, |index| {
            Outcome::Push(Box::new(Details::new(context.library.books[index].clone())))
        })
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        context.library.shelf.gate.touched();
        if !self.step(context, dy < 0) {
            return Outcome::Nothing;
        }
        self.scrolls += 1;
        Outcome::Redraw(if self.scrolls.is_multiple_of(FULL_EVERY) {
            Refresh::Full
        } else {
            Refresh::Partial
        })
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> Outcome {
        if event.is::<Checked>() && context.library.take_check() {
            return self.redraw();
        }
        if event.is::<ServicesChanged>()
            && let Some(overview) = self.pages.as_ref().and_then(Task::try_take)
        {
            self.pages = None;
            let today = overview.filter(|o| !o.empty).map(|o| {
                let week = o.week.iter().map(|d| d.1.pages).sum();
                (o.today.pages, week)
            });
            if today != self.today {
                self.today = today;
                return self.redraw();
            }
        }
        Outcome::Nothing
    }
}

/// The places reached from the library, under its ⋯ button.
struct Menu;

/// The places whose screens are not made yet: nothing leads to them.
const HIDDEN: [Place; 0] = [];

/// What the menu has; no place is the test page.
const MENU: [(&str, Option<Place>); 5] = [
    ("Get books from calibre", Some(Place::Calibre)),
    ("Collections", Some(Place::Collections)),
    ("Statistics", Some(Place::Statistics)),
    ("Settings", Some(Place::Settings)),
    ("Test page", None),
];

/// The entries of the menu that are shown.
pub fn menu_entries() -> impl Iterator<Item = (&'static str, Option<Place>)> {
    MENU.into_iter()
        .filter(|(_, place)| place.is_none_or(|p| !HIDDEN.contains(&p)))
}

/// Where the entry `at` of those shown is.
pub fn menu_row(layout: &Layout, at: usize) -> Rect {
    let width = layout.scale(640);
    Rect::new(
        layout.key.width - width - layout.scale(24),
        layout.header() + at as i32 * layout.scale(112),
        width,
        layout.scale(112),
    )
}

impl Menu {
    fn whole(layout: &Layout) -> Rect {
        let mut area = menu_row(layout, 0);
        area.h *= menu_entries().count() as i32;
        area
    }
}

impl Screen for Menu {
    fn area(&self, layout: &Layout) -> Option<Rect> {
        Some(Self::whole(layout))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let whole = Self::whole(&layout);
        let radius = layout.scale(24);
        let border = layout.scale(4).max(1);
        context.shared.with_ui(canvas, |c, _| {
            c.round(theirs(whole), radius, WHITE);
            c.round_frame(theirs(whole), radius, border, BLACK);
        });
        for (at, (label, _)) in menu_entries().enumerate() {
            let row = menu_row(&layout, at);
            let style = context.style(40);
            context.fonts.label(
                canvas,
                label,
                style,
                row.x + layout.scale(40),
                row.y + layout.scale(70),
            );
            if at > 0 {
                let line = Rect::new(row.x + border, row.y, row.w - 2 * border, border);
                canvas.fill(line, LIGHT);
            }
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        let chosen = menu_entries()
            .enumerate()
            .find(|&(at, _)| menu_row(&layout, at).contains(x, y));
        match chosen {
            Some((_, (_, Some(place)))) => crate::screens::registry::open(place, context)
                .map_or(Outcome::Back, Outcome::Replace),
            Some(_) => Outcome::Replace(Box::new(TestPage)),
            None => Outcome::Nothing,
        }
    }
}
