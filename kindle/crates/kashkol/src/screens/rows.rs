//! How a book looks in the library: a framed cover with its badge in the grid,
//! and a row of the list.

use reading_data::Progress;
use ui::icons;
use ui::size::text;
use ui::text::{Line, Style};

use crate::canvas::{BLACK, Canvas, LIGHT, Rect, WHITE};
use crate::catalogue::ReadingStatus;
use crate::cover_cache::BookPreview;
use crate::layout::ScreenMetrics;
use crate::library_rows::{Foot, byline, foot, series_number};
use crate::screens::library::{put_cover, rounded, theirs};
use crate::screens::{Context, draw_with_ui};

/// The flat shadow of a cover in the grid.
const SHADOW: u8 = 0x99;
/// The line between two books of the list.
const RULE: u8 = 0xaa;

/// What a row of the grid has beside its cover, the room above the covers and the
/// room of a title under them.
const GRID_UNDER_COVER: i32 = 92;
const GRID_PAD: i32 = 8;
const TITLE_ROOM: i32 = 56;
/// A row of the list and its cover.
const LIST_ROW: i32 = 180;
const LIST_COVER: (i32, i32) = (100, 150);
/// The shadow of a cover and the edge of covers and badges.
const SHADOW_DROP: i32 = 10;
const EDGE: i32 = 3;
/// The corners of a badge, of a cover in the grid and of one in the list.
const BADGE_CORNER: i32 = 10;
const GRID_CORNER: i32 = 14;
const LIST_CORNER: i32 = 8;
/// The three points of a tick in a square, in parts of its side, and how
/// thick the line is: at least two pixels.
const TICK: [(f32, f32); 3] = [(0.08, 0.52), (0.38, 0.82), (0.92, 0.2)];
const TICK_STROKE: f32 = 0.16;
const THINNEST: f32 = 2.0;
/// The side of the tick in a badge and of the one before "Finished", and the
/// room after that one.
const BADGE_TICK: i32 = 30;
const FOOT_TICK: i32 = 26;
const FOOT_TICK_GAP: i32 = 10;
/// The bar at the foot of a cover: its height, at least in pixels, and rim.
const COVER_BAR: i32 = 10;
const LEAST_BAR_PIXELS: i32 = 5;
const COVER_BAR_RIM: i32 = 2;
/// The words of a number's badge, and the room round them.
const TAG_PX: i32 = text::SMALL;
const TAG_PAD: i32 = 22;
/// No more letters of a line are shaped than this: none so long fits.
const MOST_LETTERS: usize = 120;
/// From a row's cover to its words, and between foot and bar.
const WORDS_GAP: i32 = 32;
const FOOT_HIGH: i32 = 36;
const BAR_GAP: i32 = 24;
/// The shortest bar of how long a book is, its place above the middle of the
/// foot and its height.
const SHORT_BAR: i32 = 140;
const BAR_UP: i32 = 6;
const BAR_HIGH: i32 = 12;
/// The longest words a foot can have, which the bar leaves room for.
const LONGEST_FOOT: &str = "100% of 9999 pages";
/// The line under a row.
const RULE_HIGH: i32 = 2;
/// Size and line height of the title and of the other lines of a row, in Latin
/// and Bangla letters and in the Nastaliq of Urdu.
const TITLE_LATIN: (i32, i32) = (34, 44);
const TITLE_URDU: (i32, i32) = (30, 48);
const LINE_LATIN: (i32, i32) = (28, 36);
const LINE_URDU: (i32, i32) = (24, 40);

/// From one row of the grid to the next, whatever is above the grid.
pub(super) fn grid_row(metrics: &ScreenMetrics) -> i32 {
    metrics.grid_cover().1 + metrics.scale(GRID_UNDER_COVER)
}

/// Above the covers of a row.
pub(super) fn grid_pad(metrics: &ScreenMetrics) -> i32 {
    metrics.scale(GRID_PAD)
}

/// How much less than a row the last one takes: the room under its title.
pub(super) fn grid_slack(metrics: &ScreenMetrics) -> i32 {
    grid_row(metrics) - grid_pad(metrics) - metrics.grid_cover().1 - metrics.scale(TITLE_ROOM)
}

/// The least height of a row of the list.
pub(super) fn list_row(metrics: &ScreenMetrics) -> i32 {
    metrics.scale(LIST_ROW)
}

/// The size of a cover in the list.
pub(super) fn list_cover_size(metrics: &ScreenMetrics) -> (usize, usize) {
    let (wide, high) = LIST_COVER;
    (metrics.scale(wide) as usize, metrics.scale(high) as usize)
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
    let drop = metrics.scale(SHADOW_DROP);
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
    let edge = metrics.scale(EDGE).max(1);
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
    let radius = metrics.scale(BADGE_CORNER);
    let edge = metrics.scale(EDGE).max(1);
    draw_with_ui(canvas, context.fonts, |c, _| {
        c.round(theirs(area), radius, WHITE);
        c.round_frame(theirs(area), radius, edge, BLACK);
    });
}

/// A tick in the square of side `side` at `(x, y)`.
fn tick(canvas: &mut Canvas, context: &mut Context, x: i32, y: i32, side: i32) {
    let (x, y, side) = (x as f32, y as f32, side as f32);
    let points = TICK.map(|(dx, dy)| (x + side * dx, y + side * dy));
    let wide = (side * TICK_STROKE).max(THINNEST);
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
    let side = s(BADGE_TICK);
    let (x, y) = (area.x + (area.w - side) / 2, area.y + (area.h - side) / 2);
    tick(canvas, context, x, y, side);
}

/// How far the read part of a book is, along the foot of its cover: a slim bar
/// with a white rim, to be seen on any cover.
fn progress_bar(canvas: &mut Canvas, context: &mut Context, cover: Rect, progress: Progress) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let inset = s(BADGE_INSET);
    let tall = s(COVER_BAR).max(LEAST_BAR_PIXELS);
    let rim = s(COVER_BAR_RIM).max(1);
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
    let done = bar.w * i32::from(progress.min(Progress::FULL).0) / i32::from(Progress::FULL.0);
    if done > 0 {
        let done = Rect::new(bar.x, bar.y, done.max(bar.h), bar.h);
        rounded(canvas, context, done, bar.h / 2, BLACK);
    }
}

/// The number on a white tag in the top right corner.
pub(super) fn tag(canvas: &mut Canvas, context: &mut Context, cover: Rect, text: &str) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let style = Style::new(s(TAG_PX) as f32).bold();
    let mut line = None;
    draw_with_ui(canvas, context.fonts, |_, fonts| {
        line = Some(fonts.single(text, style));
    });
    let Some(line) = line else {
        return;
    };
    let wide = (line.width.ceil() as i32 + s(TAG_PAD)).max(s(BADGE_WIDE));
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
    let done = framed(canvas, context, area, s(GRID_CORNER), shadow, preview, make);
    let Some(book) = context.covers.library.catalogue.books.get(index) else {
        return done;
    };
    let (status, progress) = (book.status, book.progress);
    let number = series_number(book).filter(|_| numbered);
    match status {
        ReadingStatus::Unread => {}
        ReadingStatus::Finished => finished(canvas, context, area),
        ReadingStatus::Reading | ReadingStatus::SetAside => {
            progress_bar(canvas, context, area, progress)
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
    let longest = ends.len().min(MOST_LETTERS);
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
    let x = cover.x + cover.w + s(WORDS_GAP);
    let width = row.x + row.w - x;
    let foot = foot.filter(|f| !f.words.is_empty());
    let mut ticked = None;
    let height: i32 =
        lines.iter().map(|l| s(l.tall)).sum::<i32>() + foot.map_or(0, |_| s(FOOT_HIGH));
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
        let style = Style::new(s(text::SMALL) as f32);
        let line = fonts.single(&foot.words, style);
        let middle = top as f32 + s(FOOT_HIGH) as f32 / 2.0;
        let y = ui::text::Fonts::middle(&line, middle, style);
        fonts.draw(c, &line, (x + width) as f32 - line.width, y, style);
        if foot.ticked {
            let side = s(FOOT_TICK);
            let words = line.width.ceil() as i32;
            let left = x + width - words - s(FOOT_TICK_GAP) - side;
            ticked = Some((left, middle as i32 - side / 2, side));
        }
        if let Some((length, read)) = foot.bar {
            // The room left beside the longest words.
            let longest = fonts.single(LONGEST_FOOT, style).width.ceil() as i32;
            let (least, most) = (s(SHORT_BAR), width - longest - s(BAR_GAP));
            let wide = least + (most - least) * length / i32::from(Progress::FULL.0);
            let bar = ui::canvas::Rect::new(x, middle as i32 - s(BAR_UP), wide, s(BAR_HIGH));
            c.round(bar, bar.h / 2, LIGHT);
            let done = (wide * read / i32::from(Progress::FULL.0)).clamp(bar.h, wide);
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
    let thick = context.metrics.scale(RULE_HIGH).max(1);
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
    let done = framed(canvas, context, area, s(LIST_CORNER), false, preview, make);
    let described = context.shared.settings.list_description;
    let Some(book) = context.covers.library.catalogue.books.get(index) else {
        rule(canvas, context, row);
        return done;
    };
    let title = book.title.to_string();
    let description = book.description.to_string();
    let foot = foot(book);
    let byline = byline(book, context.shared.settings.series_number);
    let mut lines = vec![Words {
        bold: true,
        ..Words::new(&title, TITLE_LATIN, TITLE_URDU)
    }];
    if !byline.is_empty() {
        lines.push(Words {
            italic: true,
            ..Words::new(&byline, LINE_LATIN, LINE_URDU)
        });
    }
    if described && !description.is_empty() {
        lines.push(Words::new(&description, LINE_LATIN, LINE_URDU));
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
            ..Words::new(name, TITLE_LATIN, TITLE_URDU)
        },
        Words::new(&count, LINE_LATIN, LINE_URDU),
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
            ..Words::new(name, TITLE_LATIN, TITLE_URDU)
        },
        Words::new(&count, LINE_LATIN, LINE_URDU),
    ];
    row_words(canvas, context, row, &lines, None);
    rule(canvas, context, row);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::ScreenShape;

    #[test]
    fn a_row_has_room_for_its_covers_and_their_titles_on_every_screen() {
        assert_eq!(grid_row(&ScreenMetrics::compute(ScreenShape::PW4)), 386);
        for (width, height, dpi) in [
            (600, 800, 167),
            (1080, 1440, 300),
            (1236, 1648, 300),
            (1264, 1680, 300),
            (1860, 2480, 300),
            (1980, 2640, 300),
        ] {
            let metrics = ScreenMetrics::compute(ScreenShape {
                width,
                height,
                dpi,
                rotation: 0,
            });
            assert!(grid_slack(&metrics) >= 0, "{width}x{height}");
        }
    }
}
