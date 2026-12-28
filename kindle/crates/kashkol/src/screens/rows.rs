//! How a book looks in the library: a framed cover with its badge in the grid,
//! and a row of the list.

use ui::icons;
use ui::text::{Line, Style};

use crate::canvas::{BLACK, Canvas, LIGHT, Rect, WHITE};
use crate::catalogue::{Book, ReadingStatus};
use crate::cover_cache::BookPreview;
use crate::layout::ScreenMetrics;
use crate::screens::library::{put_cover, rounded, theirs};
use crate::screens::{Context, draw_with_ui};
use crate::view::counted;

/// The flat shadow of a cover in the grid.
const SHADOW: u8 = 0x99;
/// The line between two books of the list.
const RULE: u8 = 0xaa;

/// From one row of the grid to the next, whatever is above the grid.
pub(super) fn grid_row(metrics: &ScreenMetrics) -> i32 {
    metrics.scale(386)
}

/// Above the covers of a row.
pub(super) fn grid_pad(metrics: &ScreenMetrics) -> i32 {
    metrics.scale(8)
}

/// How much less than a row the last one takes: the room under its title.
pub(super) fn grid_slack(metrics: &ScreenMetrics) -> i32 {
    grid_row(metrics) - grid_pad(metrics) - metrics.grid_cover().1 - metrics.scale(56)
}

/// The least height of a row of the list.
pub(super) fn list_row(metrics: &ScreenMetrics) -> i32 {
    metrics.scale(180)
}

/// The size of a cover in the list.
pub(super) fn list_cover_size(metrics: &ScreenMetrics) -> (usize, usize) {
    (metrics.scale(100) as usize, metrics.scale(150) as usize)
}

/// Whether `(x, y)` is in the shape of `area` with corners of `radius`.
fn within(area: Rect, radius: i32, x: i32, y: i32) -> bool {
    if !area.contains(x, y) {
        return false;
    }
    let dx = (area.x + radius - x)
        .max(x - (area.x + area.w - 1 - radius))
        .max(0);
    let dy = (area.y + radius - y)
        .max(y - (area.y + area.h - 1 - radius))
        .max(0);
    dx * dx + dy * dy <= radius * radius
}

/// A cover with round corners and a thin black edge, with a shadow to the
/// right and below if asked. False if a stand-in is still to be drawn.
fn framed(
    canvas: &mut Canvas,
    context: &mut Context,
    area: Rect,
    radius: i32,
    shadow: bool,
    preview: &BookPreview,
    make: bool,
) -> bool {
    let metrics = context.metrics;
    let drop = metrics.scale(10);
    let under = Rect::new(area.x + drop, area.y + drop, area.w, area.h);
    if shadow {
        rounded(canvas, context, under, radius, SHADOW);
    }
    let done = put_cover(canvas, context, area, preview, make);
    // What the picture has outside the corners.
    for dy in 0..radius {
        for dx in 0..radius {
            for x in [area.x + dx, area.x + area.w - 1 - dx] {
                for y in [area.y + dy, area.y + area.h - 1 - dy] {
                    if within(area, radius, x, y) {
                        continue;
                    }
                    let grey = if shadow && within(under, radius, x, y) {
                        SHADOW
                    } else {
                        WHITE
                    };
                    canvas.fill(Rect::new(x, y, 1, 1), grey);
                }
            }
        }
    }
    let edge = metrics.scale(3).max(1);
    draw_with_ui(canvas, context.fonts, |c, _| {
        c.round_frame(theirs(area), radius, edge, BLACK);
    });
    done
}

/// A badge inside a cover, at one of its top corners: white, with a black edge.
const BADGE_TALL: i32 = 48;
const BADGE_WIDE: i32 = 58;
/// From a cover's edge to what is drawn inside it.
const BADGE_INSET: i32 = 12;

fn badge(canvas: &mut Canvas, context: &mut Context, area: Rect) {
    let metrics = context.metrics;
    let (radius, edge) = (metrics.scale(10), metrics.scale(3).max(1));
    draw_with_ui(canvas, context.fonts, |c, _| {
        c.round(theirs(area), radius, WHITE);
        c.round_frame(theirs(area), radius, edge, BLACK);
    });
}

/// A tick in the square of side `side` at `(x, y)`.
fn tick(canvas: &mut Canvas, context: &mut Context, x: i32, y: i32, side: i32) {
    let (x, y, side) = (x as f32, y as f32, side as f32);
    let points = [
        (x + side * 0.08, y + side * 0.52),
        (x + side * 0.38, y + side * 0.82),
        (x + side * 0.92, y + side * 0.2),
    ];
    let wide = (side * 0.16).max(2.0);
    draw_with_ui(canvas, context.fonts, |c, _| {
        icons::Painter::default().line_in(c, &points, wide, BLACK);
    });
}

/// The badge with a tick of a finished book, in the top left corner.
fn finished(canvas: &mut Canvas, context: &mut Context, cover: Rect) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let area = Rect::new(
        cover.x + s(BADGE_INSET),
        cover.y + s(BADGE_INSET),
        s(BADGE_WIDE),
        s(BADGE_TALL),
    );
    badge(canvas, context, area);
    let side = s(30);
    let (x, y) = (area.x + (area.w - side) / 2, area.y + (area.h - side) / 2);
    tick(canvas, context, x, y, side);
}

/// How far the read part of a book is, along the foot of its cover: a slim bar
/// with a white rim, to be seen on any cover.
fn progress_bar(canvas: &mut Canvas, context: &mut Context, cover: Rect, permille: u16) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let (inset, tall, rim) = (s(BADGE_INSET), s(10).max(5), s(2).max(1));
    let around = Rect::new(
        cover.x + inset,
        cover.y + cover.h - inset - tall,
        cover.w - 2 * inset,
        tall,
    );
    rounded(canvas, context, around, around.h / 2, WHITE);
    let bar = Rect::new(
        around.x + rim,
        around.y + rim,
        around.w - 2 * rim,
        around.h - 2 * rim,
    );
    rounded(canvas, context, bar, bar.h / 2, RULE);
    let done = bar.w * i32::from(permille.min(1000)) / 1000;
    if done > 0 {
        let done = Rect::new(bar.x, bar.y, done.max(bar.h), bar.h);
        rounded(canvas, context, done, bar.h / 2, BLACK);
    }
}

/// "#1", "#1.5", "#12": the book's number in its series.
fn number(book: &Book) -> Option<String> {
    let index = (book.series_index * 100.0).round() / 100.0;
    (!book.series.is_empty() && index > 0.0).then(|| format!("#{index}"))
}

/// The number on a white tag in the top right corner.
pub(super) fn tag(canvas: &mut Canvas, context: &mut Context, cover: Rect, text: &str) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let style = Style::new(s(28) as f32).bold();
    let mut line = None;
    draw_with_ui(canvas, context.fonts, |_, fonts| {
        line = Some(fonts.single(text, style));
    });
    let Some(line) = line else {
        return;
    };
    let wide = (line.width.ceil() as i32 + s(22)).max(s(BADGE_WIDE));
    let inset = s(BADGE_INSET);
    let area = Rect::new(
        cover.x + cover.w - inset - wide,
        cover.y + inset,
        wide,
        s(BADGE_TALL),
    );
    badge(canvas, context, area);
    draw_with_ui(canvas, context.fonts, |c, fonts| {
        let x = area.x as f32 + (area.w as f32 - line.width) / 2.0;
        let y = ui::text::Fonts::middle(&line, area.y as f32 + area.h as f32 / 2.0, style);
        fonts.draw(c, &line, x, y, style);
    });
}

/// The frame, cover and badge of a book in the grid.
pub(super) fn grid_cover(
    canvas: &mut Canvas,
    context: &mut Context,
    area: Rect,
    index: usize,
    preview: &BookPreview,
    make: bool,
) -> bool {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let shadow = context.shared.settings.cover_shadow;
    let numbered = context.shared.settings.series_number;
    let done = framed(canvas, context, area, s(14), shadow, preview, make);
    let Some(book) = context.covers.library.catalogue.books.get(index) else {
        return done;
    };
    let (status, permille) = (book.status, book.permille);
    let number = number(book).filter(|_| numbered);
    match status {
        ReadingStatus::Unread => {}
        ReadingStatus::Finished => finished(canvas, context, area),
        ReadingStatus::Reading | ReadingStatus::SetAside => {
            progress_bar(canvas, context, area, permille)
        }
    }
    if let Some(number) = number {
        tag(canvas, context, area, &number);
    }
    done
}

/// Whether a text is set from the right, in the Nastaliq of Urdu.
fn urdu(text: &str) -> bool {
    let first = text.chars().find(|c| c.is_alphabetic());
    matches!(first, Some('\u{600}'..='\u{6ff}'))
}

/// One line of `text`, cut short with "…" if it is wider than `width`.
fn cut(fonts: &mut ui::text::Fonts, text: &str, style: Style, italic: bool, width: f32) -> Line {
    let bits = if italic { ui::rich::ITALIC } else { 0 };
    let set = |fonts: &mut ui::text::Fonts, text: &str| {
        fonts.flat_line(text, &[(text.len(), bits)], 0..text.len(), style)
    };
    let ends: Vec<usize> = text
        .char_indices()
        .map(|(at, c)| at + c.len_utf8())
        .collect();
    let upto = |kept: usize| &text[..kept.checked_sub(1).map_or(0, |at| ends[at])];
    // Nothing near this long fits, so no more is shaped.
    let longest = ends.len().min(120);
    let whole = set(fonts, upto(longest));
    if whole.width <= width && longest == ends.len() {
        return whole;
    }
    let short = |fonts: &mut ui::text::Fonts, kept: usize| {
        set(fonts, &format!("{}…", upto(kept).trim_end()))
    };
    // As many as the width of the whole suggests, then a letter at a time.
    let guess = (longest as f32 * width / whole.width.max(1.0)) as usize;
    let mut kept = guess.saturating_sub(1).min(longest);
    let mut line = short(fonts, kept);
    if line.width <= width {
        while kept < longest {
            let more = short(fonts, kept + 1);
            if more.width > width {
                break;
            }
            (kept, line) = (kept + 1, more);
        }
    } else {
        while kept > 0 && line.width > width {
            kept -= 1;
            line = short(fonts, kept);
        }
    }
    line
}

/// One line, centred in `area`.
pub(super) fn centred(canvas: &mut Canvas, context: &mut Context, area: Rect, text: &str, px: i32) {
    let style = Style::new(context.metrics.scale(px) as f32);
    draw_with_ui(canvas, context.fonts, |c, fonts| {
        let line = cut(fonts, text, style, false, area.w as f32);
        let x = area.x as f32 + (area.w as f32 - line.width) / 2.0;
        let y = ui::text::Fonts::middle(&line, area.y as f32 + area.h as f32 / 2.0, style);
        fonts.draw(c, &line, x, y, style);
    });
}

/// Where the cover of the row at `row` goes.
pub(super) fn list_cover(context: &Context, row: Rect) -> Rect {
    let (width, height) = list_cover_size(&context.metrics);
    Rect::new(
        row.x,
        row.y + (row.h - height as i32) / 2,
        width as i32,
        height as i32,
    )
}

/// A line of a row's words: its size, its height and how it is set.
struct Words<'a> {
    text: &'a str,
    px: i32,
    tall: i32,
    bold: bool,
    italic: bool,
}

impl<'a> Words<'a> {
    fn new(text: &'a str, latin: (i32, i32), nastaliq: (i32, i32)) -> Self {
        let (px, tall) = if urdu(text) { nastaliq } else { latin };
        Words {
            text,
            px,
            tall,
            bold: false,
            italic: false,
        }
    }
}

/// What is under a book's words: how long it is and how far.
struct Foot {
    words: String,
    /// A tick stands before the words of a finished book.
    ticked: bool,
    /// The bar's length, from the shortest to the longest, and how much of it
    /// is read, both in thousandths.
    bar: Option<(i32, i32)>,
}

fn foot(book: &Book) -> Foot {
    let pages = (book.pages > 0).then(|| counted(book.pages as usize, "page"));
    let percent = format!("{}%", ((book.permille + 5) / 10).max(1));
    match book.status {
        ReadingStatus::Unread => Foot {
            words: pages.unwrap_or_default(),
            ticked: false,
            bar: None,
        },
        ReadingStatus::Finished => Foot {
            words: "Finished".to_owned(),
            ticked: true,
            bar: None,
        },
        ReadingStatus::Reading | ReadingStatus::SetAside => {
            // Fifty pages give the shortest bar, a thousand the longest; a
            // book of unknown length one in the middle.
            let length = match book.pages {
                0 => 500,
                n => (n.clamp(50, 1000) - 50) as i32 * 1000 / 950,
            };
            Foot {
                words: match pages {
                    Some(pages) => format!("{percent} of {pages}"),
                    None => percent,
                },
                ticked: false,
                bar: Some((length, i32::from(book.permille.min(1000)))),
            }
        }
    }
}

/// The words of a row, beside its cover: what is not known is left out, and the
/// rest is centred on the cover.
fn row_words(
    canvas: &mut Canvas,
    context: &mut Context,
    row: Rect,
    lines: &[Words],
    foot: Option<&Foot>,
) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let cover = list_cover(context, row);
    let x = cover.x + cover.w + s(32);
    let width = row.x + row.w - x;
    let foot = foot.filter(|f| !f.words.is_empty());
    let mut ticked = None;
    let height: i32 = lines.iter().map(|l| s(l.tall)).sum::<i32>() + foot.map_or(0, |_| s(36));
    let mut top = row.y + (row.h - height).max(0) / 2;
    draw_with_ui(canvas, context.fonts, |c, fonts| {
        for words in lines {
            let style = Style::new(s(words.px) as f32);
            let style = if words.bold { style.bold() } else { style };
            let line = cut(fonts, words.text, style, words.italic, width as f32);
            let left = if urdu(words.text) {
                (x + width) as f32 - line.width
            } else {
                x as f32
            };
            let y = ui::text::Fonts::middle(&line, top as f32 + s(words.tall) as f32 / 2.0, style);
            fonts.draw(c, &line, left, y, style);
            top += s(words.tall);
        }
        let Some(foot) = foot else {
            return;
        };
        let style = Style::new(s(28) as f32);
        let line = fonts.single(&foot.words, style);
        let middle = top as f32 + s(36) as f32 / 2.0;
        let y = ui::text::Fonts::middle(&line, middle, style);
        fonts.draw(c, &line, (x + width) as f32 - line.width, y, style);
        if foot.ticked {
            let side = s(26);
            let left = x + width - line.width.ceil() as i32 - s(10) - side;
            ticked = Some((left, middle as i32 - side / 2, side));
        }
        if let Some((length, read)) = foot.bar {
            // The room left beside the longest words.
            let longest = fonts.single("100% of 9999 pages", style).width.ceil() as i32;
            let (least, most) = (s(140), width - longest - s(24));
            let wide = least + (most - least) * length / 1000;
            let bar = ui::canvas::Rect::new(x, middle as i32 - s(6), wide, s(12));
            c.round(bar, bar.h / 2, LIGHT);
            let done = (wide * read / 1000).clamp(bar.h, wide);
            c.round(
                ui::canvas::Rect::new(x, bar.y, done, bar.h),
                bar.h / 2,
                BLACK,
            );
        }
    });
    if let Some((x, y, side)) = ticked {
        tick(canvas, context, x, y, side);
    }
}

/// The line under a row.
pub(super) fn rule(canvas: &mut Canvas, context: &Context, row: Rect) {
    let thick = context.metrics.scale(2).max(1);
    canvas.fill(Rect::new(row.x, row.y + row.h - thick, row.w, thick), RULE);
}

/// The row of a book. False if its stand-in cover is still to be drawn.
pub(super) fn book_row(
    canvas: &mut Canvas,
    context: &mut Context,
    row: Rect,
    index: usize,
    preview: &BookPreview,
    make: bool,
) -> bool {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    canvas.fill(row, WHITE);
    let area = list_cover(context, row);
    let done = framed(canvas, context, area, s(8), false, preview, make);
    let described = context.shared.settings.list_description;
    let Some(book) = context.covers.library.catalogue.books.get(index) else {
        rule(canvas, context, row);
        return done;
    };
    let (title, authors) = (book.title.to_string(), book.authors.to_string());
    let description = book.description.to_string();
    let foot = foot(book);
    // The series follows the authors, where numbers are asked for.
    let mut byline = authors;
    if context.shared.settings.series_number && !book.series.is_empty() {
        let mut series = book.series.to_string();
        if let Some(number) = number(book) {
            series = format!("{series} {number}");
        }
        byline = if byline.is_empty() {
            series
        } else {
            format!("{byline} · {series}")
        };
    }
    let mut lines = vec![Words {
        bold: true,
        ..Words::new(&title, (34, 44), (30, 48))
    }];
    if !byline.is_empty() {
        lines.push(Words {
            italic: true,
            ..Words::new(&byline, (28, 36), (24, 40))
        });
    }
    if described && !description.is_empty() {
        lines.push(Words::new(&description, (28, 36), (24, 40)));
    }
    row_words(canvas, context, row, &lines, Some(&foot));
    rule(canvas, context, row);
    done
}

/// The row of a series or subject; its stack is drawn over the cover's place.
pub(super) fn group_row(
    canvas: &mut Canvas,
    context: &mut Context,
    row: Rect,
    name: &str,
    books: usize,
) {
    canvas.fill(row, WHITE);
    let count = crate::view::books_count(books);
    let lines = [
        Words {
            bold: true,
            ..Words::new(name, (34, 44), (30, 48))
        },
        Words::new(&count, (28, 36), (24, 40)),
    ];
    row_words(canvas, context, row, &lines, None);
    rule(canvas, context, row);
}

/// The row of a folder: its sheet, name and how many books it has.
pub(super) fn folder_row(
    canvas: &mut Canvas,
    context: &mut Context,
    row: Rect,
    name: &str,
    books: usize,
) {
    canvas.fill(row, WHITE);
    let metrics = context.metrics;
    let area = list_cover(context, row);
    let screen = ui::widgets::ScreenSize::new(
        metrics.screen.width,
        metrics.screen.height,
        metrics.screen.dpi,
    );
    draw_with_ui(canvas, context.fonts, |c, _| {
        ui::badges::folder(c, screen, theirs(area))
    });
    let count = crate::view::books_count(books);
    let lines = [
        Words {
            bold: true,
            ..Words::new(name, (34, 44), (30, 48))
        },
        Words::new(&count, (28, 36), (24, 40)),
    ];
    row_words(canvas, context, row, &lines, None);
    rule(canvas, context, row);
}
