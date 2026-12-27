//! Reading statistics: the four tabs, a day and a book. The figures are worked
//! out off the event loop; until they come, only the head is shown.

use std::any::Any;
use std::cell::Cell;

use kashkol_services::stats::{Date, Totals};
use ui::canvas::{BLACK, DARK, PALE, WHITE};
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::widgets::{Kind, Look, Node, Row, StatusBar};

use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::nodes::{self, Build, Flat};
use crate::screens::settings::{battery, clock_and_date, now};
use crate::screens::{Context, Outcome, Refresh, Screen, Shared};
use crate::statistics::{
    self, BookPage, BookRow, Books, Calendar, Day, Overview, Times, after, weekday,
};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// From Saturday, as [`weekday`] counts.
const WEEKDAYS: [&str; 7] = [
    "Saturday",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
];

fn month_name(date: Date) -> &'static str {
    MONTHS[usize::from(date.month.clamp(1, 12)) - 1]
}

/// "1h 3m", "35m".
pub(crate) fn duration(seconds: u64) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

fn signed(now: u64, before: u64, show: impl Fn(u64) -> String) -> String {
    let sign = if now < before { '−' } else { '+' };
    format!(
        "{}, was {} ({sign}{})",
        show(now),
        show(before),
        show(now.abs_diff(before))
    )
}

/// `one` for a count of one, else `many`.
fn counted<'a>(count: u64, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 { one } else { many }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Overview,
    Time,
    Books,
    Calendar(u32),
    Day(Date),
    Book(i64),
}

const TABS: [(View, &str); 4] = [
    (View::Overview, "Overview"),
    (View::Time, "Time"),
    (View::Books, "Books"),
    (View::Calendar(0), "Calendar"),
];

enum Figures {
    Overview(Overview),
    Time(Times),
    Books(Books),
    Calendar(Calendar),
    Day(Day),
    Book(Option<Box<BookPage>>),
    /// The database cannot be read.
    Failed,
}

/// What the statistics thread found for a view.
struct Found(View, Cell<Option<Figures>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tap {
    Back,
    Tab(View),
    Minutes(bool),
    Month(i32),
    Day(u8),
    Book(i64),
}

struct Page {
    view: View,
    figures: Option<Figures>,
    /// The week's chart shows minutes, not pages.
    minutes: bool,
    screen: Retained,
    taps: Vec<(ui::canvas::Rect, Tap)>,
}

/// Has the figures for `view` worked out and posted.
fn ask(view: View, shared: &Shared) {
    let post = shared.post.clone();
    let Some(services) = &shared.services else {
        post.send(Found(view, Cell::new(Some(Figures::Failed))));
        return;
    };
    let now = now();
    // The answer comes by the post, so the task itself is not needed.
    drop(services.statistics.run(move |recording, _| {
        let s = &recording.statistics;
        let found = match view {
            View::Overview => statistics::overview(s, now).map(Figures::Overview),
            View::Time => statistics::times(s, now).map(Figures::Time),
            View::Books => statistics::books(s, now).map(Figures::Books),
            View::Calendar(back) => statistics::calendar(s, now, back).map(Figures::Calendar),
            View::Day(date) => statistics::day(s, date).map(Figures::Day),
            View::Book(id) => statistics::book(s, id, now).map(|b| Figures::Book(b.map(Box::new))),
        };
        recording.statistics.release();
        let found = found.unwrap_or(Figures::Failed);
        post.send(Found(view, Cell::new(Some(found))));
    }));
}

type Sheet = Build<Tap>;

/// The corner radius of bars, and of the small squares.
const ROUND: i32 = 10;
const SOFT: i32 = 6;

/// A small square with an edge `thick` wide.
fn square(b: &mut Sheet, (x, y, w, h): (i32, i32, i32, i32), thick: i32, edge: u8, inside: u8) {
    b.rounded((x, y, w, h), SOFT, edge, Flat::Nothing);
    let within = (x + thick, y + thick, w - 2 * thick, h - 2 * thick);
    b.rounded(within, SOFT - thick.min(2), inside, Flat::Nothing);
}

/// A line of words over the page, left or centred.
fn words(b: &mut Sheet, text: &str, y: i32, px: i32, bold: bool, centred: bool) {
    let h = px * 3 / 2;
    b.text(text, (60, y, 952, h), px, bold, centred);
}

/// Large numbers side by side, each with what it counts.
fn figures(b: &mut Sheet, y: i32, list: &[(String, &str)]) {
    let w = 992 / list.len().max(1) as i32;
    for (i, (number, what)) in list.iter().enumerate() {
        let x = 40 + w * i as i32;
        b.text(number, (x, y, w, 80), 60, true, true);
        b.text(what, (x, y + 80, w, 45), 32, false, true);
    }
}

/// Bars on a base line, `height` high with their values, and a label under each
/// that has one.
fn bars(
    b: &mut Sheet,
    y: i32,
    height: i32,
    values: &[(u64, String, String)],
    strong: Option<usize>,
) {
    let most = values.iter().map(|v| v.0).max().unwrap_or(0).max(1);
    let step = 952 / values.len().max(1) as i32;
    let wide = (step - 6).min(80);
    for (i, (value, shown, label)) in values.iter().enumerate() {
        let x = 60 + step * i as i32 + (step - wide) / 2;
        let tall = ((height - 50) as u64 * value / most) as i32;
        let grey = if strong == Some(i) { BLACK } else { DARK };
        // Something read is never too low to be seen.
        let tall = if *value > 0 { tall.max(4) } else { 0 };
        b.rounded(
            (x, y + height - tall, wide, tall),
            ROUND,
            grey,
            Flat::Bottom,
        );
        let room = step.max(100);
        let middle = x + wide / 2 - room / 2;
        if !shown.is_empty() && *value > 0 {
            b.text(
                shown,
                (x + wide / 2 - 100, y + height - tall - 46, 200, 44),
                32,
                strong == Some(i),
                true,
            );
        }
        if !label.is_empty() {
            b.text(
                label,
                (middle, y + height + 8, room, 46),
                32,
                strong == Some(i),
                true,
            );
        }
    }
    b.fill(60, y + height, 952, 3, BLACK);
}

fn value_row(b: &mut Sheet, title: &str, value: String, y: i32) {
    let mut row = Row::new(title);
    row.value = value;
    row.one_line = true;
    let area = b.area(60, y, 952, 100);
    b.nodes.push(Node::new(area, Kind::Row(row)));
}

impl Page {
    fn new(view: View) -> Page {
        Page {
            view,
            figures: None,
            minutes: false,
            screen: Retained::default(),
            taps: Vec::new(),
        }
    }

    fn head(&self, b: &mut Sheet, shared: &Shared) {
        let (time, _) = clock_and_date(now(), &shared.settings);
        if let Some((percent, charging)) = battery() {
            let status = StatusBar {
                time,
                date: None,
                wifi: Icon(if shared.wifi {
                    &icons::WIFI
                } else {
                    &icons::WIFIOFF
                }),
                battery: format!("{percent}%"),
                battery_icon: icons::battery(percent.into(), charging),
            };
            let area = b.area(0, 0, 1072, 80);
            b.nodes.push(Node::new(area, Kind::Status(status)));
        } else {
            // A charge that is not known is left out, not shown as nothing.
            b.text(&time, (40, 16, 300, 50), 36, false, false);
        }
        let back = b.area(12, 80, 120, 110);
        let arrow = Kind::Icon(Icon(&icons::PREVP), b.look.s(64));
        b.nodes.push(Node::new(back, arrow));
        b.taps.push((back, Tap::Back));
        let title = match (self.view, &self.figures) {
            (View::Day(date), _) => {
                let day = WEEKDAYS[weekday(date)];
                format!("{day}, {} {}", date.day, month_name(date))
            }
            (View::Book(_), Some(Figures::Book(Some(page)))) => page.summary.title.clone(),
            (View::Book(_), _) => "Book".into(),
            _ => "Reading statistics".into(),
        };
        b.text(&title, (150, 92, 880, 90), 52, true, false);
        if matches!(self.view, View::Day(_) | View::Book(_)) {
            return;
        }
        for (i, (view, name)) in TABS.iter().enumerate() {
            let x = 36 + 250 * i as i32;
            let on = std::mem::discriminant(view) == std::mem::discriminant(&self.view);
            b.text(name, (x, 190, 250, 90), 40, on, true);
            if on {
                b.rounded((x + 35, 280, 180, 10), 5, BLACK, Flat::Bottom);
            }
            b.taps.push((b.area(x, 180, 250, 110), Tap::Tab(*view)));
        }
        b.fill(0, 290, 1072, 4, PALE);
    }

    fn overview(&self, b: &mut Sheet, o: &Overview) {
        if o.empty {
            let area = b.area(472, 520, 128, 128);
            let book = Kind::Icon(Icon(&icons::BOOK), b.look.s(128));
            b.nodes.push(Node::new(area, book));
            words(b, "No reading yet", 690, 48, true, true);
            words(
                b,
                "Read a few pages and your figures will show here.",
                780,
                36,
                false,
                true,
            );
            return;
        }
        figures(
            b,
            320,
            &[
                (
                    o.today.pages.to_string(),
                    counted(o.today.pages, "page today", "pages today"),
                ),
                (duration(o.today.seconds), "time today"),
                (o.streak.to_string(), "day streak"),
                (
                    o.books_this_year.to_string(),
                    counted(
                        o.books_this_year as u64,
                        "book this year",
                        "books this year",
                    ),
                ),
            ],
        );
        b.text("This week", (60, 490, 400, 60), 40, true, false);
        let on = usize::from(self.minutes);
        b.segments(&["Pages", "Minutes"], Some(on), 632, 465, 190);
        b.choose(2, |i| Tap::Minutes(i == 1));
        let value = |t: &Totals| {
            if self.minutes {
                t.seconds / 60
            } else {
                t.pages
            }
        };
        let week: Vec<_> = o
            .week
            .iter()
            .map(|(date, t)| {
                let name = WEEKDAYS[weekday(*date)][..3].to_owned();
                (value(t), value(t).to_string(), name)
            })
            .collect();
        bars(b, 590, 380, &week, Some(6));
        let average = week.iter().map(|d| d.0).sum::<u64>() / 7;
        let what = if self.minutes {
            counted(average, "minute", "minutes")
        } else {
            counted(average, "page", "pages")
        };
        words(
            b,
            &format!("Daily average: {average} {what}"),
            1035,
            32,
            false,
            false,
        );
        let total = Totals {
            pages: o.week.iter().map(|d| d.1.pages).sum(),
            seconds: o.week.iter().map(|d| d.1.seconds).sum(),
        };
        b.text(
            "Compared with last week",
            (60, 1120, 800, 60),
            36,
            true,
            false,
        );
        let pages = signed(total.pages, o.week_before.pages, |n| n.to_string());
        value_row(b, "Pages", pages, 1190);
        let time = signed(total.seconds, o.week_before.seconds, duration);
        value_row(b, "Time", time, 1290);
    }

    fn time(&self, b: &mut Sheet, t: &Times) {
        b.text("When you read", (60, 320, 500, 60), 36, true, false);
        let what = format!("Minutes by hour, {}", month_name(t.month));
        b.text(&what, (560, 325, 452, 50), 32, false, false);
        let hours: Vec<_> = t
            .hours
            .iter()
            .enumerate()
            .map(|(h, s)| {
                let label = if h % 6 == 0 {
                    h.to_string()
                } else {
                    String::new()
                };
                let shown = if t.busiest_hour == Some(h) {
                    duration(*s)
                } else {
                    String::new()
                };
                (*s, shown, label)
            })
            .collect();
        bars(b, 390, 330, &hours, t.busiest_hour);
        if let Some(hour) = t.busiest_hour {
            words(
                b,
                &format!("Most reading is at {hour}:00."),
                790,
                32,
                false,
                false,
            );
        }
        b.text("Last 12 months", (60, 870, 500, 60), 36, true, false);
        b.text("Pages", (880, 875, 132, 50), 32, false, false);
        let months: Vec<_> = t
            .months
            .iter()
            .enumerate()
            .map(|(i, (month, totals))| {
                let best = t.best_month.is_some_and(|b| b.0 == *month);
                let shown = if best || i == 11 {
                    totals.pages.to_string()
                } else {
                    String::new()
                };
                (totals.pages, shown, month_name(*month)[..1].to_owned())
            })
            .collect();
        bars(b, 940, 330, &months, Some(11));
        if let Some((month, totals)) = t.best_month {
            let best = format!(
                "Best month: {} {}, {} {}.",
                month_name(month),
                month.year,
                totals.pages,
                counted(totals.pages, "page", "pages")
            );
            words(b, &best, 1340, 32, false, false);
        }
    }

    /// Rows that open their book's page.
    fn book_rows(b: &mut Sheet, y: i32, books: &[BookRow], count: usize) {
        for (i, book) in books.iter().take(count).enumerate() {
            let mut row = Row::new(&book.title);
            row.value = duration(book.totals.seconds);
            row.one_line = true;
            row.chevron = true;
            b.row(row, y + 110 * i as i32, 60, 952, Tap::Book(book.id));
        }
    }

    fn books(&self, b: &mut Sheet, books: &Books) {
        let month = month_name(books.month);
        b.text("Time per book", (60, 320, 600, 60), 36, true, false);
        b.text(month, (780, 325, 232, 50), 32, false, false);
        if books.books.is_empty() {
            words(b, "Nothing read this month.", 460, 36, false, false);
            return;
        }
        Page::book_rows(b, 390, &books.books, 5);
        b.text("Speed", (60, 960, 400, 60), 36, true, false);
        b.text("Pages an hour", (760, 965, 252, 50), 32, false, false);
        let speeds: Vec<_> = books
            .books
            .iter()
            .take(5)
            .map(|book| (book.speed, book.speed.to_string(), book.title.clone()))
            .collect();
        bars(b, 1030, 160, &speeds, None);
        b.text("By language", (60, 1260, 600, 60), 36, true, false);
        // The marks after the Urdu name keep its figure on its right.
        let names = ["English", "বাংলা", "\u{200e}اردو\u{200e}"];
        let shades = [BLACK, DARK, PALE];
        let shown: Vec<_> = (books.languages.iter().zip(shades))
            .filter(|(share, _)| **share > 0)
            .collect();
        let mut x = 60;
        for (i, (share, grey)) in shown.iter().enumerate() {
            let wide = 952 * **share as i32 / 100;
            // Only the bar's own two ends are round.
            let flat = match (i == 0, i + 1 == shown.len()) {
                (true, true) => Flat::Nothing,
                (true, false) => Flat::Right,
                (false, true) => Flat::Left,
                (false, false) => Flat::Sides,
            };
            b.rounded((x, 1325, (wide - 4).max(2), 50), ROUND, *grey, flat);
            x += wide;
        }
        // Under the bar in its order, each with its shade.
        let mut x = 60;
        for ((share, name), grey) in books.languages.iter().zip(names).zip(shades) {
            if *share > 0 {
                square(b, (x, 1395, 34, 34), 2, BLACK, grey);
                b.text(
                    &format!("{name} {share}%"),
                    (x + 46, 1387, 260, 50),
                    32,
                    false,
                    false,
                );
                x += 320;
            }
        }
    }

    fn calendar(&self, b: &mut Sheet, c: &Calendar) {
        let title = format!("{} {}", month_name(c.month), c.month.year);
        b.text(&title, (260, 320, 552, 60), 40, true, true);
        for (x, icon, by, there) in [
            (180, &icons::PREVP, 1, c.earlier),
            (786, &icons::NEXTP, -1, c.later),
        ] {
            if there {
                let area = b.area(x, 300, 106, 106);
                let arrow = Kind::Icon(Icon(icon), b.look.s(56));
                b.nodes.push(Node::new(area, arrow));
                b.taps.push((area, Tap::Month(by)));
            }
        }
        for (i, name) in WEEKDAYS.iter().enumerate() {
            b.text(
                &name[..3],
                (50 + 139 * i as i32, 410, 133, 45),
                32,
                false,
                true,
            );
        }
        for (i, day) in c.days.iter().enumerate() {
            let at = c.blanks + i;
            let (x, y) = (50 + 139 * (at % 7) as i32, 462 + 124 * (at / 7) as i32);
            let number = i as u8 + 1;
            let thick = if c.today == Some(number) { 8 } else { 2 };
            let edge = if c.today == Some(number) { BLACK } else { PALE };
            let inside = [WHITE, PALE, DARK, BLACK][usize::from(day.shade.min(3))];
            square(b, (x, y, 133, 118), thick, edge, inside);
            // The number on white, so that it reads on every shade.
            b.rounded((x + 10, y + 10, 56, 44), SOFT, WHITE, Flat::Nothing);
            b.text(
                &number.to_string(),
                (x + 10, y + 10, 56, 44),
                32,
                false,
                true,
            );
            if day.finished {
                b.rounded((x + 77, y + 62, 46, 46), SOFT, WHITE, Flat::Nothing);
                let area = b.area(x + 80, y + 65, 40, 40);
                let star = Kind::Icon(Icon(&icons::STAR8), b.look.s(40));
                b.nodes.push(Node::new(area, star));
            }
            if day.seconds > 0 {
                b.taps.push((b.area(x, y, 133, 118), Tap::Day(number)));
            }
        }
        let legend = [
            (WHITE, "none"),
            (PALE, "under 40m"),
            (DARK, "40–64m"),
            (BLACK, "65m +"),
        ];
        for (i, (grey, name)) in legend.into_iter().enumerate() {
            let x = 60 + 240 * i as i32;
            square(b, (x, 1228, 34, 34), 2, BLACK, grey);
            b.text(name, (x + 46, 1222, 190, 46), 32, false, false);
        }
        figures(
            b,
            1300,
            &[
                (c.streak.to_string(), "day streak"),
                (c.longest_streak.to_string(), "longest streak"),
                (duration(c.seconds), "in the month"),
            ],
        );
    }

    fn day(&self, b: &mut Sheet, day: &Day) {
        figures(
            b,
            240,
            &[
                (
                    day.totals.pages.to_string(),
                    counted(day.totals.pages, "page", "pages"),
                ),
                (duration(day.totals.seconds), "time"),
                (
                    day.books.len().to_string(),
                    counted(day.books.len() as u64, "book", "books"),
                ),
            ],
        );
        Page::book_rows(b, 420, &day.books, 9);
    }

    fn book(&self, b: &mut Sheet, page: &BookPage) {
        let summary = &page.summary;
        let read = format!("{} of {}", summary.pages_read, summary.pages);
        let mut list = vec![
            (format!("{}%", page.percent), read.as_str()),
            (duration_short(page.seconds_a_page), "a page"),
        ];
        if let Some(highlights) = summary.highlights {
            let what = counted(highlights.into(), "highlight", "highlights");
            list.push((highlights.to_string(), what));
        }
        figures(b, 250, &list);
        b.text("Pages over the days", (60, 450, 700, 60), 36, true, false);
        let skip = page.days.len().saturating_sub(8);
        let days: Vec<_> = page
            .days
            .iter()
            .enumerate()
            .skip(skip)
            .map(|(i, (date, pages))| {
                let shown = if i + 1 == page.days.len() {
                    pages.to_string()
                } else {
                    String::new()
                };
                (
                    *pages,
                    shown,
                    format!("{} {}", date.day, &month_name(*date)[..3]),
                )
            })
            .collect();
        bars(b, 540, 360, &days, None);
        value_row(b, "Time read", duration(summary.seconds), 1010);
        if page.seconds_left > 0 {
            let left = format!("about {}", duration(page.seconds_left));
            value_row(b, "Time left", left, 1110);
        }
        if let Some(date) = page.finish {
            let finish = format!("about {} {}", date.day, month_name(date));
            value_row(b, "Finish", finish, 1210);
        }
    }

    fn build(&self, layout: Layout, shared: &Shared) -> Sheet {
        let key = layout.key;
        let mut b = Build::new(Look::new(key.width, key.height, key.dpi), 0);
        let white = ui::canvas::Rect::new(0, 0, key.width, key.height);
        b.nodes.push(Node::new(white, Kind::Fill(WHITE)));
        self.head(&mut b, shared);
        match &self.figures {
            None => {}
            Some(Figures::Overview(o)) => self.overview(&mut b, o),
            Some(Figures::Time(t)) => self.time(&mut b, t),
            Some(Figures::Books(books)) => self.books(&mut b, books),
            Some(Figures::Calendar(c)) => self.calendar(&mut b, c),
            Some(Figures::Day(day)) => self.day(&mut b, day),
            Some(Figures::Book(Some(page))) => self.book(&mut b, page),
            Some(Figures::Book(None) | Figures::Failed) => {
                words(
                    &mut b,
                    "The statistics cannot be read.",
                    600,
                    40,
                    false,
                    true,
                );
            }
        }
        b
    }

    fn render(&mut self, canvas: &mut Canvas, layout: Layout, shared: &mut Shared) -> Vec<Rect> {
        let built = self.build(layout, shared);
        self.taps = built.taps;
        nodes::render(&mut self.screen, canvas, shared, built.look, built.nodes)
    }

    /// Shows another tab or month, its figures to come.
    fn show(&mut self, view: View, context: &mut Context) -> Outcome {
        if view == self.view {
            return Outcome::Nothing;
        }
        // The month keeps its place until the next one is there.
        if !matches!((self.view, view), (View::Calendar(_), View::Calendar(_))) {
            self.figures = None;
        }
        self.view = view;
        ask(view, context.shared);
        Outcome::Update(Refresh::Partial)
    }
}

/// "1m 30s", for the time on a page.
fn duration_short(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m {}s", seconds / 60, seconds % 60)
    }
}

impl Screen for Page {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.screen.forget();
        self.render(canvas, context.layout, context.shared);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context.layout, context.shared)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        let Some(&(_, tap)) = tap else {
            return Outcome::Nothing;
        };
        match tap {
            Tap::Back => Outcome::Back,
            Tap::Tab(view) => self.show(view, context),
            Tap::Minutes(minutes) => {
                self.minutes = minutes;
                Outcome::Update(Refresh::Partial)
            }
            Tap::Month(by) => match self.view {
                View::Calendar(back) => {
                    let back = back.saturating_add_signed(by);
                    self.show(View::Calendar(back), context)
                }
                _ => Outcome::Nothing,
            },
            Tap::Day(number) => match &self.figures {
                Some(Figures::Calendar(c)) => {
                    let date = after(c.month, i64::from(number) - 1);
                    ask(View::Day(date), context.shared);
                    Outcome::Push(Box::new(Page::new(View::Day(date))))
                }
                _ => Outcome::Nothing,
            },
            Tap::Book(id) => {
                ask(View::Book(id), context.shared);
                Outcome::Push(Box::new(Page::new(View::Book(id))))
            }
        }
    }

    fn event(&mut self, event: &dyn Any, _context: &mut Context) -> Outcome {
        match event.downcast_ref::<Found>() {
            Some(Found(view, figures)) if *view == self.view => match figures.take() {
                Some(figures) => {
                    self.figures = Some(figures);
                    Outcome::Update(Refresh::Partial)
                }
                None => Outcome::Nothing,
            },
            _ => Outcome::Nothing,
        }
    }

    fn release(&mut self) {
        self.screen.forget();
    }
}

pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    ask(View::Overview, context.shared);
    Some(Box::new(Page::new(View::Overview)))
}
