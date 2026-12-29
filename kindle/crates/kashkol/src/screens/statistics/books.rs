//! The book rows, each beside its cover: the month's books and a day's.

use ui::canvas::{BLACK, DARK, PALE};
use ui::size::{self, line, space, text};

use super::charts::{ROUND, bars, square};
use super::{Sheet, Tap};
use crate::layout::ScreenMetrics;
use crate::screens::nodes::Flat;
use crate::statistics::{BookRow, Books, Day};
use crate::statistics_views::View;
use crate::statistics_words::{counted, duration, month_name};

/// How many book rows the Books tab and a day's page show.
pub(super) const BOOKS_SHOWN: usize = 5;
pub(super) const DAY_SHOWN: usize = 9;
/// A day with no more books than this has room for large rows.
const DAY_LARGE: usize = 5;
/// The top of the book rows, and their height and covers, small and large.
const BOOKS_TOP: i32 = 320;
const DAY_TOP: i32 = 350;
const SMALL: (i32, (i32, i32)) = (110, (66, 99));
const LARGE: (i32, (i32, i32)) = (190, (104, 156));
/// The cover's place under the top of its row.
pub(super) const COVER_TOP: i32 = 5;
/// From a cover to the words beside it, in the two views.
const BAR_WORDS: i32 = 26;
const DAY_WORDS: i32 = 30;
/// The title over a month's bar, and the bar with its time.
const TITLE_DOWN: i32 = 8;
const TITLE_HIGH: i32 = 48;
const BAR_DOWN: i32 = 68;
const BAR_HIGH: i32 = 22;
const BAR_LONGEST: u64 = 640;
const BAR_LEAST: i32 = 12;
const TIME_GAP: i32 = 18;
const TIME_DOWN: i32 = 56;
const TIME_WIDE: i32 = 200;
const TIME_HIGH: i32 = 46;
/// A day row's title and what was read, from its top: small and large.
const DAY_LINES_SMALL: (i32, i32) = (6, 58);
const DAY_LINES_LARGE: (i32, i32) = (34, 98);
const DAY_TITLE_HIGH: i32 = 60;
const DAY_DIVIDER_UP: i32 = 6;
/// The speed chart and the bar of languages.
const SPEED_HEADING: i32 = 890;
const SPEED_CHART: (i32, i32) = (960, 160);
const LANGUAGE_HEADING: i32 = 1190;
const LANGUAGE_BAR: (i32, i32) = (1255, 50);
/// Between the parts of the bar.
const PART_GAP: i32 = 4;
const LEAST_PART: i32 = 2;
const LEGEND: (i32, i32) = (1325, 1317);
const SWATCH: i32 = 34;
const LEGEND_WIDE: i32 = 320;
const LEGEND_WORDS: (i32, i32) = (260, 50);
const HEADING: i32 = 250;
const NONE_READ: (i32, i32) = (390, 54);
const PER_CENT: i32 = 100;
/// The marks after the Urdu name keep its figure on its right.
const LANGUAGES: [&str; 3] = ["English", "বাংলা", "\u{200e}اردو\u{200e}"];

/// Where the book rows of a view are: the top of the first, the height of
/// each, and the size of their covers.
#[derive(Clone, Copy)]
pub(super) struct Rows {
    pub top: i32,
    pub pitch: i32,
    pub cover: (i32, i32),
}

pub(super) fn rows_of(view: View, books: usize) -> Rows {
    let (top, (pitch, cover)) = match view {
        View::Day(_) if books <= DAY_LARGE => (DAY_TOP, LARGE),
        View::Day(_) => (DAY_TOP, SMALL),
        _ => (BOOKS_TOP, SMALL),
    };
    Rows { top, pitch, cover }
}

/// The size of a row's cover in the screen's pixels.
pub(super) fn cover_size(metrics: &ScreenMetrics, rows: Rows) -> (usize, usize) {
    let side = |v| metrics.scale(v).max(1) as usize;
    (side(rows.cover.0), side(rows.cover.1))
}

/// The month's books, each with a bar as long as its share of the most.
fn book_bars(b: &mut Sheet, rows: Rows, books: &[BookRow]) {
    let books = &books[..books.len().min(BOOKS_SHOWN)];
    let most = books.iter().map(|b| b.totals.seconds).max().unwrap_or(0);
    let x = size::MARGIN + rows.cover.0 + BAR_WORDS;
    let right = size::PAGE - size::MARGIN;
    for (i, book) in books.iter().enumerate() {
        let y = rows.top + rows.pitch * i as i32;
        let (w, h) = rows.cover;
        // Under the cover, drawn over it; with another page it goes.
        b.fill(size::MARGIN, y + COVER_TOP, w, h, PALE);
        let title = (x, y + TITLE_DOWN, right - x, TITLE_HIGH);
        b.text(&book.title, title, text::NOTE, false, false);
        let long = (BAR_LONGEST * book.totals.seconds / most.max(1)) as i32;
        let long = long.max(BAR_LEAST);
        let bar = (x, y + BAR_DOWN, long, BAR_HIGH);
        b.rounded(bar, ROUND, BLACK, Flat::Nothing);
        let at = (x + long + TIME_GAP, y + TIME_DOWN, TIME_WIDE, TIME_HIGH);
        b.text(&duration(book.totals.seconds), at, text::NOTE, false, false);
        let area = b.area(size::MARGIN, y, size::INSIDE, rows.pitch);
        b.taps.push((area, Tap::Book(book.id)));
    }
}

/// A day's books, each with what was read of it.
pub(super) fn day_rows(b: &mut Sheet, day: &Day) {
    let rows = rows_of(View::Day(day.date), day.books.len().min(DAY_SHOWN));
    let x = size::MARGIN + rows.cover.0 + DAY_WORDS;
    let (w, h) = rows.cover;
    let large = rows.pitch == LARGE.0;
    let (title_px, sub_px, (first, second)) = if large {
        (text::BODY, text::NOTE, DAY_LINES_LARGE)
    } else {
        (text::MINOR, text::SMALL, DAY_LINES_SMALL)
    };
    let room = size::PAGE - size::MARGIN - x;
    for (i, book) in day.books.iter().take(DAY_SHOWN).enumerate() {
        let y = rows.top + rows.pitch * i as i32;
        b.fill(size::MARGIN, y + COVER_TOP, w, h, PALE);
        let title = (x, y + first, room, DAY_TITLE_HIGH);
        b.text(&book.title, title, title_px, true, false);
        let read = format!(
            "{} {} · {}",
            book.totals.pages,
            counted(book.totals.pages, "page", "pages"),
            duration(book.totals.seconds)
        );
        let sub = (x, y + second, room, TIME_HIGH);
        b.text(&read, sub, sub_px, false, false);
        let under = y + rows.pitch - DAY_DIVIDER_UP;
        b.fill(size::MARGIN, under, size::INSIDE, line::RULE, PALE);
        let area = b.area(size::MARGIN, y, size::INSIDE, rows.pitch);
        b.taps.push((area, Tap::Book(book.id)));
    }
}

/// The Books tab. The month's name and the unit stand beside the headings.
pub(super) fn books(b: &mut Sheet, books: &Books) {
    b.heading("Time per book", HEADING);
    if books.books.is_empty() {
        let area = (size::MARGIN, NONE_READ.0, size::INSIDE, NONE_READ.1);
        b.text("Nothing read this month.", area, text::MINOR, false, false);
        return;
    }
    let rows = rows_of(View::Books, books.books.len());
    book_bars(b, rows, &books.books);
    b.heading("Speed", SPEED_HEADING);
    let speeds: Vec<_> = books
        .books
        .iter()
        .take(BOOKS_SHOWN)
        .map(|book| (book.speed, book.speed.to_string(), book.title.clone()))
        .collect();
    bars(b, SPEED_CHART.0, SPEED_CHART.1, &speeds, None);
    b.heading("By language", LANGUAGE_HEADING);
    language_bar(b, books);
}

/// How the month's reading is shared between the languages.
fn language_bar(b: &mut Sheet, books: &Books) {
    let shades = [BLACK, DARK, PALE];
    let shown: Vec<_> = (books.languages.iter().zip(shades))
        .filter(|(share, _)| **share > 0)
        .collect();
    let mut x = size::MARGIN;
    for (i, (share, grey)) in shown.iter().enumerate() {
        let wide = size::INSIDE * **share as i32 / PER_CENT;
        // Only the bar's own two ends are round.
        let flat = match (i == 0, i + 1 == shown.len()) {
            (true, true) => Flat::Nothing,
            (true, false) => Flat::Right,
            (false, true) => Flat::Left,
            (false, false) => Flat::Sides,
        };
        let part = (wide - PART_GAP).max(LEAST_PART);
        let bar = (x, LANGUAGE_BAR.0, part, LANGUAGE_BAR.1);
        b.rounded(bar, ROUND, *grey, flat);
        x += wide;
    }
    // Under the bar in its order, each with its shade.
    let mut x = size::MARGIN;
    for ((share, name), grey) in books.languages.iter().zip(LANGUAGES).zip(shades) {
        if *share > 0 {
            let swatch = (x, LEGEND.0, SWATCH, SWATCH);
            square(b, swatch, line::THIN, BLACK, grey);
            let words = (x + SWATCH + space::S, LEGEND.1);
            let area = (words.0, words.1, LEGEND_WORDS.0, LEGEND_WORDS.1);
            b.text(&format!("{name} {share}%"), area, text::NOTE, false, false);
            x += LEGEND_WIDE;
        }
    }
}

/// What stands at the right of this tab's headings, with its height.
pub(super) fn margin_labels(books: &Books) -> Vec<(String, i32)> {
    let mut labels = vec![(month_name(books.month).to_owned(), HEADING)];
    if !books.books.is_empty() {
        labels.push(("Pages an hour".to_owned(), SPEED_HEADING));
    }
    labels
}
