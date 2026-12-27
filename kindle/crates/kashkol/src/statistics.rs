//! What the four statistics pages and the day and book pages show, worked out
//! from the statistics database. All of it runs off the event loop, on the
//! statistics service's thread: give [`Statistics`] methods a job there.

use kashkol_services::stats::{BookSummary, Date, Error, Statistics, Totals};

use crate::reading_look::Language;

type Answer<T> = Result<T, Error>;

/// Days since 1970-01-01 (Howard Hinnant's civil calendar).
fn number(date: Date) -> i64 {
    let month = i64::from(date.month);
    let year = i64::from(date.year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(date.day) - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

fn date(number: i64) -> Date {
    let z = number + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z - era * 146_097;
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let march = (5 * of_year + 2) / 153;
    let month = if march < 10 { march + 3 } else { march - 9 };
    Date {
        year: (year + era * 400 + i64::from(month <= 2)) as i32,
        month: month as u8,
        day: (of_year - (153 * march + 2) / 5 + 1) as u8,
    }
}

/// `date` moved by `days`.
pub fn after(of: Date, days: i64) -> Date {
    date(number(of) + days)
}

/// 0 for Saturday, the first column of the calendar, to 6 for Friday.
pub fn weekday(of: Date) -> usize {
    // 1970-01-01 was a Thursday.
    (number(of) + 5).rem_euclid(7) as usize
}

/// The first day of the month `months` after that of `of`.
pub fn month_after(of: Date, months: i32) -> Date {
    let index = of.year * 12 + i32::from(of.month) - 1 + months;
    Date {
        year: index.div_euclid(12),
        month: (index.rem_euclid(12) + 1) as u8,
        day: 1,
    }
}

fn sum(totals: impl Iterator<Item = Totals>) -> Totals {
    totals.fold(Totals::default(), |a, b| Totals {
        seconds: a.seconds + b.seconds,
        pages: a.pages + b.pages,
    })
}

/// The totals of `days` days from `first`, with the empty ones.
fn run_of_days(statistics: &Statistics, first: Date, days: i64) -> Answer<Vec<(Date, Totals)>> {
    let read = statistics.days(first, after(first, days))?;
    Ok((0..days)
        .map(|i| {
            let day = after(first, i);
            let totals = read.iter().find(|d| d.0 == day).map(|d| d.1);
            (day, totals.unwrap_or_default())
        })
        .collect())
}

#[derive(Clone, Debug)]
pub struct Overview {
    /// Nothing has ever been read: the page says so instead of its figures.
    pub empty: bool,
    pub today: Totals,
    pub streak: u32,
    pub books_this_year: usize,
    /// The last seven days, today last.
    pub week: Vec<(Date, Totals)>,
    /// The seven days before them.
    pub week_before: Totals,
}

pub fn overview(statistics: &Statistics, now: i64) -> Answer<Overview> {
    let today = statistics.date_of(now)?;
    let week = run_of_days(statistics, after(today, -6), 7)?;
    let before = run_of_days(statistics, after(today, -13), 7)?;
    Ok(Overview {
        empty: statistics.books()?.is_empty(),
        today: week[6].1,
        streak: statistics.streak(now)?.current,
        books_this_year: statistics.finished(today.year)?.len(),
        week,
        week_before: sum(before.into_iter().map(|d| d.1)),
    })
}

#[derive(Clone, Debug)]
pub struct Times {
    /// The month shown, by its first day.
    pub month: Date,
    /// Seconds by clock hour in that month.
    pub hours: [u64; 24],
    /// The hour with the most, if any was read.
    pub busiest_hour: Option<usize>,
    /// Twelve months up to this one, by their first days.
    pub months: Vec<(Date, Totals)>,
    /// The one with the most pages, if any was read.
    pub best_month: Option<(Date, Totals)>,
}

pub fn times(statistics: &Statistics, now: i64) -> Answer<Times> {
    let month = month_after(statistics.date_of(now)?, 0);
    let hours = statistics.hours(month, month_after(month, 1))?;
    let read = statistics.months(month_after(month, -11), month_after(month, 1))?;
    let months: Vec<_> = (-11..=0)
        .map(|i| {
            let first = month_after(month, i);
            let totals = read.iter().find(|m| m.0 == first).map(|m| m.1);
            (first, totals.unwrap_or_default())
        })
        .collect();
    Ok(Times {
        month,
        busiest_hour: (0..24).filter(|&h| hours[h] > 0).max_by_key(|&h| hours[h]),
        hours,
        best_month: months
            .iter()
            .copied()
            .filter(|m| m.1.pages > 0)
            .max_by_key(|m| m.1.pages),
        months,
    })
}

#[derive(Clone, Debug)]
pub struct BookRow {
    pub id: i64,
    pub title: String,
    pub language: Language,
    pub totals: Totals,
    /// Pages an hour, over that month.
    pub speed: u64,
    pub md5: String,
}

#[derive(Clone, Debug)]
pub struct Books {
    pub month: Date,
    /// The longest read first.
    pub books: Vec<BookRow>,
    /// Percent of the month's time: English, Bangla, Urdu.
    pub languages: [u32; 3],
}

fn book_rows(statistics: &Statistics, from: Date, to: Date) -> Answer<Vec<BookRow>> {
    let parts = statistics.parts(statistics.start_of(from)?, statistics.start_of(to)?)?;
    Ok(parts
        .into_iter()
        .map(|part| BookRow {
            id: part.id,
            title: part.title,
            language: Language::of(&part.language),
            speed: (part.totals.pages * 3600)
                .checked_div(part.totals.seconds)
                .unwrap_or(0),
            totals: part.totals,
            md5: part.md5,
        })
        .collect())
}

pub fn books(statistics: &Statistics, now: i64) -> Answer<Books> {
    let month = month_after(statistics.date_of(now)?, 0);
    let books = book_rows(statistics, month, month_after(month, 1))?;
    let all: u64 = books.iter().map(|b| b.totals.seconds).sum();
    let languages = [Language::English, Language::Bangla, Language::Urdu].map(|language| {
        let part: u64 = books
            .iter()
            .filter(|b| b.language == language)
            .map(|b| b.totals.seconds)
            .sum();
        (part * 100 + all / 2).checked_div(all).unwrap_or(0) as u32
    });
    Ok(Books {
        month,
        books,
        languages,
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CalendarDay {
    pub seconds: u64,
    /// 0 none, 1 under 40 minutes, 2 under 65, 3 more.
    pub shade: u8,
    /// A book was finished.
    pub finished: bool,
}

fn shade(seconds: u64) -> u8 {
    match seconds {
        0 => 0,
        _ if seconds < 40 * 60 => 1,
        _ if seconds < 65 * 60 => 2,
        _ => 3,
    }
}

#[derive(Clone, Debug)]
pub struct Calendar {
    pub month: Date,
    /// Empty cells before the first day.
    pub blanks: usize,
    pub days: Vec<CalendarDay>,
    /// Today's day of the month, if this month is shown.
    pub today: Option<u8>,
    pub streak: u32,
    pub longest_streak: u32,
    pub seconds: u64,
    /// Whether the arrows lead to a month with reading, or to this one.
    pub earlier: bool,
    pub later: bool,
}

/// The month `back` months before this one. A clock that is behind the reading
/// shows an empty month, not an error.
pub fn calendar(statistics: &Statistics, now: i64, back: u32) -> Answer<Calendar> {
    let today = statistics.date_of(now)?;
    let month = month_after(today, -(back.min(1200) as i32));
    let next = month_after(month, 1);
    let finished = statistics.finished(month.year)?;
    let days: Vec<CalendarDay> = run_of_days(statistics, month, number(next) - number(month))?
        .into_iter()
        .map(|(day, totals)| CalendarDay {
            seconds: totals.seconds,
            shade: shade(totals.seconds),
            finished: finished.iter().any(|f| f.day == day),
        })
        .collect();
    let streak = statistics.streak(now)?;
    Ok(Calendar {
        month,
        blanks: weekday(month),
        today: (back == 0).then_some(today.day),
        seconds: days.iter().map(|d| d.seconds).sum(),
        days,
        streak: streak.current,
        longest_streak: streak.longest,
        earlier: statistics.between(0, statistics.start_of(month)?)?.pages > 0,
        later: back > 0,
    })
}

#[derive(Clone, Debug)]
pub struct Day {
    pub date: Date,
    pub totals: Totals,
    pub books: Vec<BookRow>,
}

pub fn day(statistics: &Statistics, date: Date) -> Answer<Day> {
    let books = book_rows(statistics, date, after(date, 1))?;
    Ok(Day {
        date,
        totals: sum(books.iter().map(|b| b.totals)),
        books,
    })
}

#[derive(Clone, Debug)]
pub struct BookPage {
    pub summary: BookSummary,
    pub percent: u32,
    pub seconds_a_page: u64,
    /// The days it was read, with the pages read up to each.
    pub days: Vec<(Date, u64)>,
    pub seconds_left: u64,
    /// When it may be finished, reading on as on the days so far.
    pub finish: Option<Date>,
}

pub fn book(statistics: &Statistics, id: i64, now: i64) -> Answer<Option<BookPage>> {
    let Some(summary) = statistics.book(id)? else {
        return Ok(None);
    };
    // The different pages read by the end of each day it was read on: a page
    // read again does not count again.
    let new = statistics.book_new_pages(id)?;
    let mut read = 0;
    let days = statistics
        .book_days(id)?
        .into_iter()
        .map(|(day, _)| {
            read += new.iter().find(|n| n.0 == day).map_or(0, |n| n.1);
            (day, read)
        })
        .collect();
    let pages = u64::from(summary.pages);
    let left = pages.saturating_sub(summary.pages_read);
    let seconds_a_page = summary.seconds.checked_div(summary.pages_read).unwrap_or(0);
    // Nothing to tell it by gives no time left, and no day to finish.
    let seconds_left = statistics
        .pace_of(id)?
        .map_or(0, |pace| (left as f64 * pace).round() as u64);
    let a_day = summary
        .seconds
        .checked_div(u64::from(summary.days))
        .unwrap_or(0);
    let finish = match seconds_left.div_ceil(a_day.max(1)) {
        days @ 1..=3650 if a_day > 0 => Some(after(statistics.date_of(now)?, days as i64)),
        _ => None,
    };
    Ok(Some(BookPage {
        percent: (summary.pages_read * 100)
            .checked_div(pages)
            .unwrap_or(0)
            .min(100) as u32,
        seconds_a_page,
        days,
        seconds_left,
        finish,
        summary,
    }))
}
