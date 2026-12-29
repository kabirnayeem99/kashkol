//! Dates in a search, whole or as far as they are typed.

use super::meaning::{Meaning, Test};
use super::number::{comparison, Op};
use super::words::half_typed;

const YEAR_DIGITS: usize = 4;
/// Of a month or a day of the month
const MONTH_DIGITS: usize = 2;
const MONTHS: u32 = 12;
const LAST_DAY: u32 = 31;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Date {
    Published,
    Added,
    Modified,
    LastRead,
}

#[derive(Debug, PartialEq)]
pub(super) enum Day {
    /// `YYYY`, `YYYY-MM` or `YYYY-MM-DD`
    At(String),
    DaysAgo(u32),
}

pub(super) fn date(value: &str, test: impl Fn(Op, Day) -> Test) -> Meaning {
    let (op, rest) = comparison(value);
    if rest.is_empty() {
        return Meaning::Unfinished;
    }
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let ago = |days: u32| Meaning::Test(test(op, Day::DaysAgo(days)));
    match rest {
        "today" => return ago(0),
        "yesterday" => return ago(1),
        _ => {}
    }
    if let Some(days) = rest.strip_suffix("daysago").filter(|d| digits(d)) {
        return days.parse().map_or(Meaning::Nonsense, ago);
    }
    let number = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let unfinished = half_typed(rest, &["today", "yesterday", "true", "false"])
        || (number > 0 && "daysago".starts_with(&rest[number..]) && number < YEAR_DIGITS);
    let parts: Vec<&str> = rest.split('-').collect();
    let part = |s: &str, max: u32| {
        (s.len() <= MONTH_DIGITS && digits(s))
            .then(|| s.parse::<u32>().ok())
            .flatten()
            .filter(|n| (1..=max).contains(n))
    };
    let year = parts[0].len() == YEAR_DIGITS && digits(parts[0]);
    let day = match parts[1..] {
        [] if year => Some(parts[0].to_owned()),
        [m] if year => part(m, MONTHS).map(|m| format!("{}-{m:02}", parts[0])),
        [m, d] if year => part(m, MONTHS)
            .zip(part(d, LAST_DAY))
            .map(|(m, d)| format!("{}-{m:02}-{d:02}", parts[0])),
        _ => None,
    };
    match day {
        Some(day) => Meaning::Test(test(op, Day::At(day))),
        None if unfinished || rest.bytes().all(|b| b.is_ascii_digit() || b == b'-') => {
            Meaning::Unfinished
        }
        None => Meaning::Nonsense,
    }
}
