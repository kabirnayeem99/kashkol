//! How the statistics' figures are written.

use kashkol_services::stats::Date;

use crate::statistics::weekday;

const SECONDS_A_MINUTE: u64 = 60;
const MINUTES_AN_HOUR: u64 = 60;
const MONTHS_A_YEAR: u8 = 12;
/// The hours named under the chart of the day.
const HOURS_LABELLED: usize = 6;

pub const MONTHS: [&str; 12] = [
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
const IN_MONTHS: [&str; 12] = [
    "in January",
    "in February",
    "in March",
    "in April",
    "in May",
    "in June",
    "in July",
    "in August",
    "in September",
    "in October",
    "in November",
    "in December",
];
/// From Saturday, as [`weekday`] counts.
pub const WEEKDAYS: [&str; 7] = [
    "Saturday",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
];

fn month_index(date: Date) -> usize {
    usize::from(date.month.clamp(1, MONTHS_A_YEAR)) - 1
}

pub fn month_name(date: Date) -> &'static str {
    MONTHS[month_index(date)]
}

pub fn in_month(month: Date) -> &'static str {
    IN_MONTHS[month_index(month)]
}

/// "Tuesday, 1 December".
pub fn day_name(date: Date) -> String {
    let day = WEEKDAYS[weekday(date)];
    format!("{day}, {} {}", date.day, month_name(date))
}

/// "1h 3m", "35m".
pub fn duration(seconds: u64) -> String {
    let minutes = seconds / SECONDS_A_MINUTE;
    match (minutes / MINUTES_AN_HOUR, minutes % MINUTES_AN_HOUR) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

/// "1h 39m", "<1m": how long the rest of a chapter or book takes, the same on
/// the page, in the library and in the statistics.
pub fn time_left_words(seconds: u64) -> String {
    if seconds < SECONDS_A_MINUTE {
        return "<1m".to_owned();
    }
    duration(seconds.next_multiple_of(SECONDS_A_MINUTE))
}

/// "1m 30s", for the time on a page.
pub fn duration_short(seconds: u64) -> String {
    if seconds < SECONDS_A_MINUTE {
        format!("{seconds}s")
    } else {
        format!(
            "{}m {}s",
            seconds / SECONDS_A_MINUTE,
            seconds % SECONDS_A_MINUTE
        )
    }
}

/// The hours of one half of the day.
const HALF_DAY: usize = 12;

/// An hour of the day: "2 PM", or with the 24-hour clock "14:00" in a sentence
/// and "14" under a chart. The only place where hours become words.
pub fn hour_words(hour: usize, in_sentence: bool, clock_24_hours: bool) -> String {
    match (clock_24_hours, in_sentence) {
        (true, true) => format!("{hour}:00"),
        (true, false) => hour.to_string(),
        (false, _) => {
            let half = if hour < HALF_DAY { "AM" } else { "PM" };
            format!("{} {half}", (hour + HALF_DAY - 1) % HALF_DAY + 1)
        }
    }
}

/// Under the chart of the day, only every sixth hour is named.
pub fn hour_label(hour: usize, clock_24_hours: bool) -> String {
    if hour.is_multiple_of(HOURS_LABELLED) {
        hour_words(hour, false, clock_24_hours)
    } else {
        String::new()
    }
}

/// "12, was 10 (+2)".
pub fn signed(now: u64, before: u64, show: impl Fn(u64) -> String) -> String {
    let sign = if now < before { '−' } else { '+' };
    format!(
        "{}, was {} ({sign}{})",
        show(now),
        show(before),
        show(now.abs_diff(before))
    )
}

/// `one` for a count of one, else `many`.
pub fn counted<'a>(count: u64, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 { one } else { many }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_left_is_short() {
        for (seconds, said) in [
            (0, "<1m"),
            (59, "<1m"),
            (60, "1m"),
            (331, "6m"),
            (3600, "1h"),
            (9000, "2h 30m"),
        ] {
            assert_eq!(time_left_words(seconds), said, "{seconds}");
        }
    }

    #[test]
    fn times_and_changes_are_written_short() {
        assert_eq!((duration(0), duration(3780)), ("0m".into(), "1h 3m".into()));
        assert_eq!(duration(7200), "2h");
        assert_eq!(duration_short(45), "45s");
        assert_eq!(duration_short(90), "1m 30s");
        assert_eq!(signed(2, 5, |n| n.to_string()), "2, was 5 (−3)");
        assert_eq!(counted(1, "page", "pages"), "page");
    }

    #[test]
    fn hours_and_days_are_named() {
        let labels = |hour| (hour_label(hour, true), hour_label(hour, false));
        assert_eq!(labels(6), ("6".into(), "6 AM".into()));
        assert_eq!(labels(7), (String::new(), String::new()));
        assert_eq!(hour_words(14, true, true), "14:00");
        let halves = [0, 11, 12, 14, 23].map(|hour| hour_words(hour, true, false));
        assert_eq!(halves, ["12 AM", "11 AM", "12 PM", "2 PM", "11 PM"]);
        let date = Date {
            year: 2026,
            month: 12,
            day: 1,
        };
        assert_eq!(day_name(date), "Tuesday, 1 December");
        assert_eq!(in_month(date), "in December");
    }
}
