//! The time of day, the date and the time zone, as the settings have them.

use std::time::{SystemTime, UNIX_EPOCH};

use kashkol_services::stats::Date;
use reading_data::AppSettings;

use crate::statistics::after;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// The hours of one half of the day.
const HALF_DAY: i64 = 12;
/// A clock before late 2023 was never set.
pub(crate) const CLOCK_SET: i64 = 1_700_000_000;
/// The weekday of 1 January 1970, a Thursday, counted from Sunday.
const FIRST_WEEKDAY: i64 = 4;
const EPOCH: Date = Date {
    year: 1970,
    month: 1,
    day: 1,
};
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
/// The time zones a tap goes through, in minutes from UTC.
const ZONE_STEP: i32 = 30;
const WESTMOST: i32 = -12 * 60;
const EASTMOST: i32 = 14 * 60;

/// The time of day and the date as the status bar shows them, in the zone of
/// the settings. A clock that was never set shows neither.
pub(crate) fn clock_and_date(now: i64, settings: &AppSettings) -> (String, String) {
    if now < CLOCK_SET {
        return ("--:--".into(), String::new());
    }
    let local = now + i64::from(settings.offset_minutes(now)) * MINUTE;
    let (day, seconds) = (local.div_euclid(DAY), local.rem_euclid(DAY));
    let (hour, minute) = (seconds / HOUR, seconds % HOUR / MINUTE);
    let time = if settings.clock_24_hours {
        format!("{hour:02}:{minute:02}")
    } else {
        let half = if hour < HALF_DAY { "AM" } else { "PM" };
        format!(
            "{}:{minute:02} {half}",
            (hour + HALF_DAY - 1) % HALF_DAY + 1
        )
    };
    let date = after(EPOCH, day);
    let weekday = DAYS[(day + FIRST_WEEKDAY).rem_euclid(DAYS.len() as i64) as usize];
    let month = MONTHS[usize::from(date.month).clamp(1, MONTHS.len()) - 1];
    (time, format!("{weekday} {} {month}", date.day))
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// Now, as the reader's clock has it.
pub(crate) fn record_time(settings: &reading_data::AppSettings) -> String {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    reading_data::format_datetime(unix, settings.offset_minutes(unix))
}

/// What a tap on the time zone leads to: from "Automatic" through the half
/// hours, starting beside the Kindle's own offset, and back to it when they
/// have come round to that.
pub(crate) fn change_zone(settings: &mut AppSettings, own: i32) {
    let own = own - own.rem_euclid(ZONE_STEP);
    let from = if settings.time_automatic {
        own
    } else {
        settings.utc_offset_minutes
    };
    let next = next_zone(from);
    settings.time_automatic = !settings.time_automatic && next == own;
    // The untouched offset stands for automatic in an old file.
    if !settings.time_automatic {
        settings.utc_offset_minutes = next;
    }
}

/// The next time zone in half hours, from 12 hours behind to 14 ahead.
fn next_zone(minutes: i32) -> i32 {
    if minutes >= EASTMOST {
        WESTMOST
    } else {
        minutes + ZONE_STEP
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_is_shown_in_the_zone_of_the_settings() {
        let mut settings = AppSettings::default();
        settings.clock_24_hours = true;
        // 2027-01-01 20:05 UTC is Saturday 02:05 six hours east.
        let now = 1_798_833_900;
        assert_eq!(
            clock_and_date(now, &settings),
            ("02:05".into(), "Sat 2 Jan".into())
        );
        settings.clock_24_hours = false;
        settings.time_automatic = false;
        settings.utc_offset_minutes = 0;
        assert_eq!(
            clock_and_date(now, &settings),
            ("8:05 PM".into(), "Fri 1 Jan".into())
        );
        assert_eq!(clock_and_date(100, &settings).0, "--:--");
        assert_eq!(next_zone(14 * 60), -12 * 60);
        // From "Automatic" all the way round and back.
        let mut settings = AppSettings::default();
        change_zone(&mut settings, 345);
        assert_eq!(
            (settings.time_automatic, settings.utc_offset_minutes),
            (false, 360)
        );
        let taps = (1..100)
            .find(|_| {
                change_zone(&mut settings, 345);
                settings.time_automatic
            })
            .unwrap();
        assert_eq!(taps, 52);
    }
}
