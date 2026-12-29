//! The head of the statistics and their pages other than the book rows.

use kashkol_services::stats::Totals;
use ui::canvas::{BLACK, DARK, PALE, WHITE};
use ui::icons::{self, Icon, Shape};
use ui::parts::Lead;
use ui::size::{self, height, icon, line, space, text};
use ui::widgets::{Row, ScreenSize};

use super::books::{self, day_rows};
use super::charts::{CHART_LINE, SOFT, bars, square, steps};
use super::{Sheet, TABS, Tap};
use crate::goal::GoalProgress;
use crate::screens::nodes::{Build, Flat};
use crate::statistics::weekday;
use crate::statistics::{BookPage, Calendar, Day, Overview, Times};
use crate::statistics_views::{Figures, View};
use crate::statistics_words::{
    WEEKDAYS, counted, day_name, duration, duration_short, hour_label, hour_words, in_month,
    month_name, signed, time_left_words,
};

/// The words of a week day under a bar, and over the calendar.
const DAY_LETTERS: usize = 3;
const DAYS_A_WEEK: u64 = 7;
const SECONDS_A_MINUTE: u64 = 60;

const EMPTY_TOP: i32 = 450;
const FAILED_TOP: i32 = 530;
/// Overview.
const TODAY: i32 = 250;
const WEEK_HEADING: i32 = 420;
/// The switch between pages and minutes, ending at the margin.
const UNIT_EACH: i32 = 190;
const UNIT_TOP: i32 = 395;
const WEEK_CHART: (i32, i32) = (520, 380);
/// The height of the line's own rise at the chart's full height.
const AVERAGE_RISE: u64 = 330;
const AVERAGE_WORDS: i32 = 965;
const BEFORE_HEADING: i32 = 1040;
const BEFORE_ROWS: i32 = 1100;
/// Time.
const WHEN_HEADING: i32 = 250;
const HOURS_CHART: (i32, i32) = (320, 330);
const BUSIEST_WORDS: i32 = 720;
const MONTHS_HEADING: i32 = 800;
const MONTHS_CHART: (i32, i32) = (870, 330);
const BEST_WORDS: i32 = 1270;
const LAST_MONTH: usize = 11;
/// Calendar.
const MONTH_TITLE: (i32, i32, i32, i32) = (260, 250, 552, 60);
const MONTH_ARROWS: (i32, i32) = (180, 786);
const MONTH_ARROWS_TOP: i32 = 230;
const WEEKDAYS_TOP: i32 = 340;
const WEEKDAYS_HIGH: i32 = 45;
/// The squares of the days: where the first is, how big and how far apart.
const SQUARES: (i32, i32) = (50, 392);
const SQUARE: (i32, i32) = (133, 118);
const SQUARE_STEP: (i32, i32) = (139, 124);
const COLUMNS: usize = 7;
const TODAY_EDGE: i32 = 8;
/// The finished mark in a day's square: its white ground and the star, each
/// from the square's corner with its side.
const MARK_GROUND: (i32, i32, i32) = (77, 62, 46);
const MARK_STAR: (i32, i32, i32) = (80, 65, 40);
const LEGEND_TOP: i32 = 1158;
const LEGEND_WORDS: (i32, i32) = (190, 46);
const SWATCH: i32 = 34;
/// The words of the legend stand this much higher than their swatch.
const LEGEND_RAISE: i32 = 6;
/// Closer together when the finished mark has to fit too.
const LEGEND_PLACES: [[i32; 4]; 2] = [[60, 300, 540, 780], [60, 240, 478, 668]];
const FINISHED_STAR: (i32, i32) = (848, 1155);
const FINISHED_WORDS: (i32, i32, i32, i32) = (894, 1152, 150, 46);
const MONTH_FIGURES: i32 = 1230;
/// A day and a book.
const DAY_FIGURES: i32 = 170;
const BOOK_FIGURES: i32 = 180;
const BOOK_HEADING: i32 = 380;
const BOOK_CHART: (i32, i32) = (470, 360);
const BOOK_ROWS: i32 = 940;
const DAYS_CHARTED: usize = 8;

/// The corner of the calendar's square in place `at`.
pub(super) fn square_at(at: usize) -> (i32, i32) {
    let (column, row) = ((at % COLUMNS) as i32, (at / COLUMNS) as i32);
    (
        SQUARES.0 + SQUARE_STEP.0 * column,
        SQUARES.1 + SQUARE_STEP.1 * row,
    )
}

/// A line of words between the margins, left or centred.
fn words(b: &mut Sheet, words: &str, y: i32) {
    let area = (size::MARGIN, y, size::INSIDE, text::line(text::NOTE));
    b.text(words, area, text::NOTE, false, false);
}

fn value_row(b: &mut Sheet, (title, picture): (&str, &'static Shape), value: String, y: i32) {
    let mut row = Row::new(title);
    row.value = value;
    row.icon = Some(Icon(picture));
    b.list_row(row, y, None);
}

/// Where the rows of a list of values are, `ROW` apart.
fn row_at(first: i32, i: i32) -> i32 {
    first + height::ROW * i
}

fn sign(picture: &'static Shape) -> Option<Icon> {
    Some(Icon(picture))
}

/// The title bar, and the tabs where there are any.
pub(super) fn head(b: &mut Sheet, view: View, figures: Option<&Figures>) {
    let title = match (view, figures) {
        (View::Day(date), _) => day_name(date),
        (View::Book(_), Some(Figures::Book(Some(page)))) => page.summary.title.clone(),
        (View::Book(_), _) => "Book".into(),
        _ => "Reading statistics".into(),
    };
    b.title_bar(&title, Lead::Back(Tap::Back));
    if matches!(view, View::Day(_) | View::Book(_)) {
        return;
    }
    let names = TABS.map(|t| (t.1, Some(Icon(t.2))));
    let on = TABS
        .iter()
        .position(|t| std::mem::discriminant(&t.0) == std::mem::discriminant(&view));
    b.tabs(&names, on.unwrap_or(0), height::TITLE_BAR, |i| {
        Tap::Tab(TABS[i].0)
    });
}

/// The pages under the head.
pub(super) fn body(
    b: &mut Sheet,
    figures: &Figures,
    minutes: bool,
    goal: Option<GoalProgress>,
    clock_24_hours: bool,
) {
    match figures {
        Figures::Overview(o) => overview(b, o, minutes, goal),
        Figures::Time(t) => time(b, t, clock_24_hours),
        Figures::Books(found) => books::books(b, found),
        Figures::Calendar(c) => calendar(b, c),
        Figures::Day(found) => day(b, found),
        Figures::Book(Some(page)) => book(b, page),
        Figures::Book(None) | Figures::Failed => {
            b.empty(None, "The statistics cannot be read.", "", FAILED_TOP);
        }
    }
}

fn overview(b: &mut Sheet, o: &Overview, minutes: bool, goal: Option<GoalProgress>) {
    if o.empty {
        let line = "Read a few pages and your figures will show here.";
        b.empty(Some(Icon(&icons::BOOK)), "No reading yet", line, EMPTY_TOP);
        return;
    }
    let pages = counted(o.today.pages, "page today", "pages today");
    let books = o.books_this_year as u64;
    let year = counted(books, "book this year", "books this year");
    // Four are too close together for an icon before each caption.
    b.figures(
        TODAY,
        &[
            (o.today.pages.to_string(), pages, None),
            (duration(o.today.seconds), "time today", None),
            (o.streak.to_string(), "day streak", None),
            (o.books_this_year.to_string(), year, None),
        ],
    );
    week(b, o, minutes);
    b.heading("Compared with last week", BEFORE_HEADING);
    let total = Totals {
        pages: o.week.iter().map(|d| d.1.pages).sum(),
        seconds: o.week.iter().map(|d| d.1.seconds).sum(),
    };
    let pages = signed(total.pages, o.week_before.pages, |n| n.to_string());
    value_row(b, ("Pages", &icons::PAGE), pages, BEFORE_ROWS);
    let time = signed(total.seconds, o.week_before.seconds, duration);
    value_row(b, ("Time", &icons::CLOCK), time, row_at(BEFORE_ROWS, 1));
    if let Some(goal) = goal {
        let title = ("Today's goal", &icons::CHECK);
        value_row(b, title, goal.words(), row_at(BEFORE_ROWS, 2));
    }
}

/// The week's chart, in pages or minutes, with the line of its average.
fn week(b: &mut Sheet, o: &Overview, minutes: bool) {
    b.heading("This week", WEEK_HEADING);
    let each = UNIT_EACH;
    let x = size::PAGE - size::MARGIN - 2 * each;
    b.segments(
        &["Pages", "Minutes"],
        Some(usize::from(minutes)),
        x,
        UNIT_TOP,
        each,
    );
    b.choose(2, |i| Tap::Minutes(i == 1));
    let value = |t: &Totals| {
        if minutes {
            t.seconds / SECONDS_A_MINUTE
        } else {
            t.pages
        }
    };
    let week: Vec<_> = (o.week.iter())
        .map(|(date, t)| {
            let name = WEEKDAYS[weekday(*date)][..DAY_LETTERS].to_owned();
            (value(t), value(t).to_string(), name)
        })
        .collect();
    let average = week.iter().map(|d| d.0).sum::<u64>() / DAYS_A_WEEK;
    let most = week.iter().map(|d| d.0).max().unwrap_or(0).max(1);
    let (top, high) = WEEK_CHART;
    if average > 0 {
        let up = (AVERAGE_RISE * average / most) as i32;
        b.fill(
            size::MARGIN,
            top + high - up,
            size::INSIDE,
            CHART_LINE,
            BLACK,
        );
    }
    bars(b, top, high, &week, Some(week.len().saturating_sub(1)));
    let what = if minutes {
        counted(average, "minute", "minutes")
    } else {
        counted(average, "page", "pages")
    };
    words(
        b,
        &format!("Line: daily average, {average} {what}"),
        AVERAGE_WORDS,
    );
}

fn time(b: &mut Sheet, t: &Times, clock_24_hours: bool) {
    b.heading("When you read", WHEN_HEADING);
    let hours: Vec<_> = (t.hours.iter().enumerate())
        .map(|(h, s)| {
            let shown = if t.busiest_hour == Some(h) {
                duration(*s)
            } else {
                String::new()
            };
            (*s, shown, hour_label(h, clock_24_hours))
        })
        .collect();
    bars(b, HOURS_CHART.0, HOURS_CHART.1, &hours, t.busiest_hour);
    if let Some(hour) = t.busiest_hour {
        let said = format!(
            "Most reading is at {}.",
            hour_words(hour, true, clock_24_hours)
        );
        words(b, &said, BUSIEST_WORDS);
    }
    b.heading("Last 12 months", MONTHS_HEADING);
    let months: Vec<_> = (t.months.iter().enumerate())
        .map(|(i, (month, totals))| {
            let best = t.best_month.is_some_and(|b| b.0 == *month);
            let shown = if best || i == LAST_MONTH {
                totals.pages.to_string()
            } else {
                String::new()
            };
            (totals.pages, shown, month_name(*month)[..1].to_owned())
        })
        .collect();
    bars(b, MONTHS_CHART.0, MONTHS_CHART.1, &months, Some(LAST_MONTH));
    if let Some((month, totals)) = t.best_month {
        let best = format!(
            "Best month: {} {}, {} {}.",
            month_name(month),
            month.year,
            totals.pages,
            counted(totals.pages, "page", "pages")
        );
        words(b, &best, BEST_WORDS);
    }
}

fn calendar(b: &mut Sheet, c: &Calendar) {
    let title = format!("{} {}", month_name(c.month), c.month.year);
    b.text(&title, MONTH_TITLE, text::BODY, true, true);
    let arrows = [
        (MONTH_ARROWS.0, &icons::PREVP, 1, c.earlier),
        (MONTH_ARROWS.1, &icons::NEXTP, -1, c.later),
    ];
    for (x, arrow, by, there) in arrows {
        if there {
            let area = (x, MONTH_ARROWS_TOP, height::TOUCH, height::TOUCH);
            b.icon_button(Icon(arrow), area, icon::CONTROL, Tap::Month(by));
        }
    }
    for (i, name) in WEEKDAYS.iter().enumerate() {
        let x = SQUARES.0 + SQUARE_STEP.0 * i as i32;
        let area = (x, WEEKDAYS_TOP, SQUARE.0, WEEKDAYS_HIGH);
        b.text(&name[..DAY_LETTERS], area, text::NOTE, false, true);
    }
    for (i, day) in c.days.iter().enumerate() {
        let (x, y) = square_at(c.blanks + i);
        let number = i as u8 + 1;
        let today = c.today == Some(number);
        let thick = if today { TODAY_EDGE } else { line::THIN };
        let edge = if today { BLACK } else { PALE };
        let shades = [WHITE, PALE, DARK, BLACK];
        let inside = shades[usize::from(day.shade).min(shades.len() - 1)];
        square(b, (x, y, SQUARE.0, SQUARE.1), thick, edge, inside);
        if day.finished {
            let (left, top, side) = MARK_GROUND;
            let ground = (x + left, y + top, side, side);
            b.rounded(ground, SOFT, WHITE, Flat::Nothing);
            let (left, top, side) = MARK_STAR;
            b.picture(Icon(&icons::STAR8), x + left, y + top, side);
        }
        if day.seconds > 0 {
            let area = b.area(x, y, SQUARE.0, SQUARE.1);
            b.taps.push((area, Tap::Day(number)));
        }
    }
    legend(b, c.days.iter().any(|d| d.finished));
    b.figures(
        MONTH_FIGURES,
        &[
            (c.streak.to_string(), "day streak", sign(&icons::FLAME)),
            (
                c.longest_streak.to_string(),
                "longest streak",
                sign(&icons::FLAME),
            ),
            (
                duration(c.seconds),
                in_month(c.month),
                sign(&icons::CALENDAR),
            ),
        ],
    );
}

/// What the shades of the calendar stand for.
fn legend(b: &mut Sheet, finished: bool) {
    let names = [
        (WHITE, "none"),
        (PALE, "under 40m"),
        (DARK, "40–64m"),
        (BLACK, "65m +"),
    ];
    let places = LEGEND_PLACES[usize::from(finished)];
    for (x, (grey, name)) in places.into_iter().zip(names) {
        square(b, (x, LEGEND_TOP, SWATCH, SWATCH), line::THIN, BLACK, grey);
        let area = (
            x + SWATCH + space::S,
            LEGEND_TOP - LEGEND_RAISE,
            LEGEND_WORDS.0,
            LEGEND_WORDS.1,
        );
        b.text(name, area, text::NOTE, false, false);
    }
    if finished {
        let (x, y) = FINISHED_STAR;
        b.picture(Icon(&icons::STAR8), x, y, MARK_STAR.2);
        b.text("finished", FINISHED_WORDS, text::NOTE, false, false);
    }
}

fn day(b: &mut Sheet, day: &Day) {
    let books = day.books.len() as u64;
    b.figures(
        DAY_FIGURES,
        &[
            (
                day.totals.pages.to_string(),
                counted(day.totals.pages, "page", "pages"),
                sign(&icons::PAGE),
            ),
            (duration(day.totals.seconds), "time", sign(&icons::CLOCK)),
            (
                books.to_string(),
                counted(books, "book", "books"),
                sign(&icons::BOOK),
            ),
        ],
    );
    day_rows(b, day);
}

fn book(b: &mut Sheet, page: &BookPage) {
    let summary = &page.summary;
    let read = format!("{} of {}", summary.pages_read, summary.pages);
    let mut list = vec![
        (
            format!("{}%", page.percent),
            read.as_str(),
            sign(&icons::READ),
        ),
        (
            duration_short(page.seconds_a_page),
            "a page",
            sign(&icons::CLOCK),
        ),
    ];
    if let Some(highlights) = summary.highlights {
        let what = counted(highlights.into(), "highlight", "highlights");
        list.push((highlights.to_string(), what, sign(&icons::MARKER)));
    }
    b.figures(BOOK_FIGURES, &list);
    b.heading("Pages over the days", BOOK_HEADING);
    let skip = page.days.len().saturating_sub(DAYS_CHARTED);
    let days: Vec<_> = (page.days.iter().enumerate().skip(skip))
        .map(|(i, (date, pages))| {
            let shown = if i + 1 == page.days.len() {
                pages.to_string()
            } else {
                String::new()
            };
            let month = &month_name(*date)[..DAY_LETTERS];
            (*pages, shown, format!("{} {month}", date.day))
        })
        .collect();
    steps(b, BOOK_CHART.0, BOOK_CHART.1, &days);
    let title = ("Time read", &icons::CLOCK);
    value_row(b, title, duration(summary.seconds), BOOK_ROWS);
    if page.seconds_left > 0 {
        let left = format!("about {}", time_left_words(page.seconds_left));
        value_row(
            b,
            ("Time left", &icons::HOURGLASS),
            left,
            row_at(BOOK_ROWS, 1),
        );
    }
    if let Some(date) = page.finish {
        let finish = format!("about {} {}", date.day, month_name(date));
        value_row(
            b,
            ("Finish", &icons::CALENDAR),
            finish,
            row_at(BOOK_ROWS, 2),
        );
    }
}

/// The right-hand labels of the headings of the Time tab.
pub(super) fn time_labels(t: &Times) -> Vec<(String, i32)> {
    vec![
        (
            format!("Minutes by hour, {}", month_name(t.month)),
            WHEN_HEADING,
        ),
        ("Pages".to_owned(), MONTHS_HEADING),
    ]
}

/// A whole page for the statistics.
pub(super) fn sheet(screen: ScreenSize) -> Sheet {
    Build::page(screen)
}
