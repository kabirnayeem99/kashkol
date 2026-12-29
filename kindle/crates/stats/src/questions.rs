//! What the statistics screens ask. Days are local ones starting at the set
//! hour; ranges go through the index on the start time.

use std::fmt;

use rusqlite::{OptionalExtension, Row, params};

use crate::{Error, Statistics};
use kashkol_reading_data::zone;

/// The visits from `?1` up to `?2`, found through the index on the start time
/// and set aside before anything is grouped. Left to itself, SQLite reads the
/// whole view for a grouped question.
const HOURS_A_DAY: usize = 24;

const RANGE: &str = "WITH visits AS MATERIALIZED (
    SELECT id_book, page, start_time, duration FROM page_stat
    WHERE start_time >= ?1 AND start_time < ?2)";

/// A local day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Date {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        Some(Self {
            year: parts.next()?.parse().ok()?,
            month: parts.next()?.parse().ok()?,
            day: parts.next()?.parse().ok()?,
        })
    }

    fn from_row(row: &Row<'_>, column: usize) -> rusqlite::Result<Self> {
        let text: String = row.get(column)?;
        Self::parse(&text).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                column,
                rusqlite::types::Type::Text,
                "not a date".into(),
            )
        })
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Reading in some span of time. A page read twice in a day is one page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub seconds: u64,
    pub pages: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeekComparison {
    pub this_week: Totals,
    /// Last week up to the same time of the same weekday.
    pub last_week_by_now: Totals,
    pub last_week: Totals,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Streak {
    /// Days in a row up to today, or up to yesterday if nothing is read yet
    /// today.
    pub current: u32,
    pub longest: u32,
}

/// The time spent on one book in one day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookTime {
    pub id: i64,
    pub title: String,
    pub seconds: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookSummary {
    pub id: i64,
    pub title: String,
    pub authors: String,
    pub pages: u32,
    pub seconds: u64,
    pub pages_read: u64,
    /// Days on which it was read.
    pub days: u32,
    pub first_read: Option<i64>,
    pub last_open: i64,
    pub highlights: Option<u32>,
    pub notes: Option<u32>,
}

/// One book's share of a span of time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookShare {
    pub id: i64,
    pub title: String,
    pub language: String,
    pub totals: Totals,
    /// KOReader's fingerprint of the file.
    pub md5: String,
}

/// A book whose end was reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    pub id: i64,
    pub title: String,
    /// When a last page was first read.
    pub day: Date,
}

fn unsigned(row: &Row<'_>, column: usize) -> rusqlite::Result<u64> {
    let value: Option<i64> = row.get(column)?;
    Ok(value.map_or(0, |v| u64::try_from(v).unwrap_or(0)))
}

impl Statistics {
    fn shift(&self) -> i64 {
        i64::from(self.settings.day_start)
    }

    /// The local day that `time` belongs to.
    pub fn date_of(&self, time: i64) -> Result<Date, Error> {
        Ok(self
            .db()?
            .prepare_cached("SELECT date(local_time(?1), 'unixepoch')")?
            .query_row([time - self.shift()], |row| Date::from_row(row, 0))?)
    }

    /// The day `days` days (negative: before) from `date`, and the like.
    fn date_after(&self, date: Date, modifier: &str) -> Result<Date, Error> {
        Ok(self
            .db()?
            .prepare_cached("SELECT date(?1, ?2)")?
            .query_row(params![date.to_string(), modifier], |row| {
                Date::from_row(row, 0)
            })?)
    }

    /// When a local day starts.
    pub fn start_of(&self, date: Date) -> Result<i64, Error> {
        let midnight: i64 = self
            .db()?
            .prepare_cached("SELECT CAST(strftime('%s', ?1) AS INTEGER)")?
            .query_row([date.to_string()], |row| row.get(0))?;
        Ok(zone::current().utc(midnight) + self.shift())
    }

    /// Reading from `from` up to but not including `to`.
    pub fn between(&self, from: i64, to: i64) -> Result<Totals, Error> {
        Ok(self
            .db()?
            .prepare_cached(&format!(
                "{RANGE} SELECT count(*), sum(d) FROM (
                     SELECT sum(duration) AS d,
                         date(local_time(start_time - ?3), 'unixepoch') AS day
                     FROM visits GROUP BY id_book, page, day)"
            ))?
            .query_row(params![from, to, self.shift()], |row| {
                Ok(Totals {
                    pages: unsigned(row, 0)?,
                    seconds: unsigned(row, 1)?,
                })
            })?)
    }

    pub fn today(&self, now: i64) -> Result<Totals, Error> {
        self.between(self.start_of(self.date_of(now)?)?, i64::MAX)
    }

    /// The Monday on or before `date`.
    fn monday(&self, date: Date) -> Result<Date, Error> {
        self.date_after(self.date_after(date, "-6 days")?, "weekday 1")
    }

    /// This week, from Monday, against the one before.
    pub fn week(&self, now: i64) -> Result<WeekComparison, Error> {
        let today = self.date_of(now)?;
        let monday = self.monday(today)?;
        let start = self.start_of(monday)?;
        let last = self.start_of(self.date_after(monday, "-7 days")?)?;
        // The same clock time a week ago, across a change of the clocks too.
        let zone = zone::current();
        const WEEK_SECONDS: i64 = 7 * 86_400;
        let then = zone.utc(zone.local(now) - WEEK_SECONDS);
        Ok(WeekComparison {
            this_week: self.between(start, i64::MAX)?,
            last_week_by_now: self.between(last, then)?,
            last_week: self.between(last, start)?,
        })
    }

    /// Totals per day or month, for those with any reading.
    fn grouped(&self, format: &str, from: Date, to: Date) -> Result<Vec<(String, Totals)>, Error> {
        let mut query = self.db()?.prepare_cached(&format!(
            "{RANGE} SELECT period, count(*), sum(d) FROM (
                 SELECT strftime(?4, local_time(start_time - ?3), 'unixepoch') AS period,
                     sum(duration) AS d
                 FROM visits GROUP BY id_book, page, period)
             GROUP BY period ORDER BY period"
        ))?;
        let span = params![
            self.start_of(from)?,
            self.start_of(to)?,
            self.shift(),
            format
        ];
        let rows = query.query_map(span, |row| {
            let totals = Totals {
                pages: unsigned(row, 1)?,
                seconds: unsigned(row, 2)?,
            };
            Ok((row.get(0)?, totals))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Per day, from `from` up to but not including `to`.
    pub fn days(&self, from: Date, to: Date) -> Result<Vec<(Date, Totals)>, Error> {
        let rows = self.grouped("%Y-%m-%d", from, to)?;
        Ok(rows
            .into_iter()
            .filter_map(|(day, totals)| Some((Date::parse(&day)?, totals)))
            .collect())
    }

    /// Per month, keyed by the month's first day.
    pub fn months(&self, from: Date, to: Date) -> Result<Vec<(Date, Totals)>, Error> {
        let rows = self.grouped("%Y-%m-01", from, to)?;
        Ok(rows
            .into_iter()
            .filter_map(|(month, totals)| Some((Date::parse(&month)?, totals)))
            .collect())
    }

    /// Seconds read in each clock hour of the day, over the days given.
    pub fn hours(&self, from: Date, to: Date) -> Result<[u64; HOURS_A_DAY], Error> {
        let mut query = self.db()?.prepare_cached(&format!(
            "{RANGE} SELECT
                 CAST(strftime('%H', local_time(start_time), 'unixepoch') AS INTEGER) AS hour,
                 sum(duration)
             FROM visits GROUP BY hour"
        ))?;
        let mut hours = [0; HOURS_A_DAY];
        let mut rows = query.query([self.start_of(from)?, self.start_of(to)?])?;
        while let Some(row) = rows.next()? {
            let hour = usize::try_from(unsigned(row, 0)?).unwrap_or(0);
            if let Some(slot) = hours.get_mut(hour) {
                *slot = unsigned(row, 1)?;
            }
        }
        Ok(hours)
    }

    /// The books read from `from` up to but not including `to`, the longest
    /// read first. A page read twice in a day is one page.
    pub fn parts(&self, from: i64, to: i64) -> Result<Vec<BookShare>, Error> {
        // Columns of the query.
        const PAGES: usize = 3;
        const SECONDS: usize = 4;
        const MD5: usize = 5;
        let mut query = self.db()?.prepare_cached(&format!(
            "{RANGE} SELECT id_book, title, language, count(*), sum(d) AS seconds, md5 FROM (
                 SELECT id_book, sum(duration) AS d,
                     date(local_time(start_time - ?3), 'unixepoch') AS day
                 FROM visits GROUP BY id_book, page, day)
             JOIN book ON book.id = id_book
             GROUP BY id_book ORDER BY seconds DESC, id_book"
        ))?;
        let rows = query.query_map(params![from, to, self.shift()], |row| {
            Ok(BookShare {
                id: row.get(0)?,
                title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                language: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                totals: Totals {
                    pages: unsigned(row, PAGES)?,
                    seconds: unsigned(row, SECONDS)?,
                },
                md5: row.get::<_, Option<String>>(MD5)?.unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// One book per day, for the days on which it was read.
    pub fn book_days(&self, id: i64) -> Result<Vec<(Date, Totals)>, Error> {
        let mut query = self.db()?.prepare_cached(
            "SELECT day, count(*), sum(d) FROM (
                 SELECT date(local_time(start_time - ?2), 'unixepoch') AS day,
                     sum(duration) AS d
                 FROM page_stat WHERE id_book = ?1 GROUP BY page, day)
             GROUP BY day ORDER BY day",
        )?;
        let rows = query.query_map(params![id, self.shift()], |row| {
            let totals = Totals {
                pages: unsigned(row, 1)?,
                seconds: unsigned(row, 2)?,
            };
            Ok((Date::from_row(row, 0)?, totals))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// For each day on which pages of the book were read for the first time,
    /// how many. They add up to [`BookSummary::pages_read`].
    pub fn book_new_pages(&self, id: i64) -> Result<Vec<(Date, u64)>, Error> {
        let mut query = self.db()?.prepare_cached(
            "SELECT day, count(*) FROM (
                 SELECT min(date(local_time(start_time - ?2), 'unixepoch')) AS day
                 FROM page_stat WHERE id_book = ?1 GROUP BY page)
             GROUP BY day ORDER BY day",
        )?;
        let rows = query.query_map(params![id, self.shift()], |row| {
            Ok((Date::from_row(row, 0)?, unsigned(row, 1)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Each day of a month with the books read on it, the longest read first.
    pub fn calendar(&self, year: i32, month: u8) -> Result<Vec<(Date, Vec<BookTime>)>, Error> {
        /// The column of the query that has the title.
        const TITLE: usize = 3;
        let first = Date {
            year,
            month,
            day: 1,
        };
        let next = self.date_after(first, "+1 month")?;
        let mut query = self.db()?.prepare_cached(&format!(
            "{RANGE} SELECT date(local_time(start_time - ?3), 'unixepoch') AS day,
                 sum(duration) AS seconds, id_book, title
             FROM visits JOIN book ON book.id = id_book
             GROUP BY day, id_book, title
             ORDER BY day, seconds DESC, id_book, title"
        ))?;
        let mut days: Vec<(Date, Vec<BookTime>)> = Vec::new();
        let mut rows = query.query(params![
            self.start_of(first)?,
            self.start_of(next)?,
            self.shift()
        ])?;
        while let Some(row) = rows.next()? {
            let day = Date::from_row(row, 0)?;
            let book = BookTime {
                seconds: unsigned(row, 1)?,
                id: row.get(2)?,
                title: row.get::<_, Option<String>>(TITLE)?.unwrap_or_default(),
            };
            match days.last_mut() {
                Some((last, books)) if *last == day => books.push(book),
                _ => days.push((day, vec![book])),
            }
        }
        Ok(days)
    }

    /// Current and longest run of days with reading. Each day read costs one
    /// look into the index, however many pages it holds.
    pub fn streak(&self, now: i64) -> Result<Streak, Error> {
        let mut first_from = self.db()?.prepare_cached(
            "SELECT start_time FROM page_stat_data
             WHERE start_time >= ?1 AND duration > 0 ORDER BY start_time LIMIT 1",
        )?;
        let mut streak = Streak::default();
        let mut run = 0;
        let mut previous: Option<Date> = None;
        let mut from = i64::MIN;
        while let Some(time) = first_from
            .query_row([from], |row| row.get::<_, i64>(0))
            .optional()?
        {
            let day = self.date_of(time)?;
            let follows = match previous {
                Some(previous) => self.date_after(previous, "+1 day")? == day,
                None => false,
            };
            run = if follows { run + 1 } else { 1 };
            streak.longest = streak.longest.max(run);
            previous = Some(day);
            // Forward even where a change of the clocks makes a day odd.
            from = self
                .start_of(self.date_after(day, "+1 day")?)?
                .max(time + 1);
        }
        let today = self.date_of(now)?;
        let yesterday = self.date_after(today, "-1 day")?;
        if previous.is_some_and(|day| day >= yesterday) {
            streak.current = run;
        }
        Ok(streak)
    }

    /// One book's figures.
    pub fn book(&self, id: i64) -> Result<Option<BookSummary>, Error> {
        // Columns of the first query, then of the second.
        const LAST_OPEN: usize = 3;
        const HIGHLIGHTS: usize = 4;
        const NOTES: usize = 5;
        const DAYS: usize = 3;
        let mut query = self.db()?.prepare_cached(
            "SELECT title, authors, pages, last_open, highlights, notes FROM book WHERE id = ?1",
        )?;
        let found = query
            .query_row([id], |row| {
                Ok(BookSummary {
                    id,
                    title: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    authors: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    pages: row.get::<_, Option<u32>>(2)?.unwrap_or(0),
                    last_open: row.get::<_, Option<i64>>(LAST_OPEN)?.unwrap_or(0),
                    highlights: row.get(HIGHLIGHTS)?,
                    notes: row.get(NOTES)?,
                    seconds: 0,
                    pages_read: 0,
                    days: 0,
                    first_read: None,
                })
            })
            .optional()?;
        let Some(mut book) = found else {
            return Ok(None);
        };
        self.db()?
            .prepare_cached(
                "SELECT sum(duration), count(DISTINCT page), min(start_time),
                     count(DISTINCT date(local_time(start_time - ?2), 'unixepoch'))
                 FROM page_stat WHERE id_book = ?1",
            )?
            .query_row(params![id, self.shift()], |row| {
                book.seconds = unsigned(row, 0)?;
                book.pages_read = unsigned(row, 1)?;
                book.first_read = row.get(2)?;
                book.days = row.get(DAYS)?;
                Ok(())
            })?;
        Ok(Some(book))
    }

    /// All books, the last opened first, with the total time KOReader keeps in
    /// the book's row.
    pub fn books(&self) -> Result<Vec<BookTime>, Error> {
        let mut query = self.db()?.prepare_cached(
            "SELECT id, title, total_read_time FROM book ORDER BY last_open DESC, id",
        )?;
        let rows = query.query_map([], |row| {
            Ok(BookTime {
                id: row.get(0)?,
                title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                seconds: unsigned(row, 2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Books finished in a year, as far as the statistics can tell: a page
    /// among the last 2% was first read in that year, and at least half of all
    /// pages have been read.
    ///
    /// Only an inference, for books that carry no mark: whether a book is
    /// finished is what KOReader's mark beside it says, read with the
    /// reading-data crate (`Book::status`), and that answer comes first.
    pub fn finished(&self, year: i32) -> Result<Vec<Finished>, Error> {
        let january = |year| Date {
            year,
            month: 1,
            day: 1,
        };
        let (from, to) = (
            self.start_of(january(year))?,
            self.start_of(january(year + 1))?,
        );
        let mut active = self.db()?.prepare_cached(
            "SELECT DISTINCT id_book FROM page_stat_data
             WHERE start_time >= ?1 AND start_time < ?2",
        )?;
        let ids = active
            .query_map([from, to], |row| row.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut end = self.db()?.prepare_cached(
            "SELECT min(start_time) FROM page_stat_data
             WHERE id_book = ?1 AND page * 50 >= total_pages * 49",
        )?;
        let mut finished = Vec::new();
        for id in ids {
            let reached: Option<i64> = end.query_row([id], |row| row.get(0))?;
            let Some(reached) = reached.filter(|&time| time >= from && time < to) else {
                continue;
            };
            let Some(book) = self.book(id)? else {
                continue;
            };
            if book.pages_read * 2 >= u64::from(book.pages) {
                finished.push(Finished {
                    id,
                    title: book.title,
                    day: self.date_of(reached)?,
                });
            }
        }
        finished.sort_by_key(|book| (book.day, book.id));
        Ok(finished)
    }
}
