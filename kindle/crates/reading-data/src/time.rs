pub const SECONDS_PER_MINUTE: i64 = 60;
pub const MINUTES_PER_HOUR: i64 = 60;
pub const SECONDS_PER_HOUR: i64 = SECONDS_PER_MINUTE * MINUTES_PER_HOUR;
pub const HOURS_PER_DAY: i64 = 24;
pub const SECONDS_PER_DAY: i64 = HOURS_PER_DAY * SECONDS_PER_HOUR;

// The calendar, as Howard Hinnant's algorithms count it: in eras of 400
// years that all have the same days, and in years that begin with March, so
// that the leap day comes last.
pub const DAYS_PER_YEAR: i64 = 365;
pub const YEARS_PER_LEAP: i64 = 4;
pub const YEARS_PER_CENTURY: i64 = 100;
pub const YEARS_PER_ERA: i64 = 400;
pub const DAYS_PER_FOUR_YEARS: i64 = YEARS_PER_LEAP * DAYS_PER_YEAR;
/// A century has one leap day fewer than every fourth year gives
pub const DAYS_PER_CENTURY: i64 =
    YEARS_PER_CENTURY * DAYS_PER_YEAR + YEARS_PER_CENTURY / YEARS_PER_LEAP - 1;
/// An era has one leap day more than four centuries give
pub const DAYS_PER_ERA: i64 = YEARS_PER_ERA / YEARS_PER_CENTURY * DAYS_PER_CENTURY + 1;
/// From 0000-03-01, where the count begins, to 1970-01-01
pub const DAYS_BEFORE_1970: i64 = 719_468;
/// March to July, and every five months after, are this many days
pub const DAYS_PER_FIVE_MONTHS: i64 = 153;
pub const MONTHS_PER_CYCLE: i64 = 5;
pub const MARCH: i64 = 3;
pub const MONTHS_PER_YEAR: i64 = 12;
/// The months of a year that begins with March, before January
pub const MONTHS_FROM_MARCH_TO_DECEMBER: i64 = MONTHS_PER_YEAR - MARCH + 1;

/// `YYYY-MM-DD HH:MM:SS` as reading records have dates, in the local time that
/// is `offset_minutes` from UTC.
pub fn format_datetime(unix_seconds: i64, offset_minutes: i32) -> String {
    let local = unix_seconds.saturating_add(i64::from(offset_minutes) * SECONDS_PER_MINUTE);
    let (days, seconds) = (
        local.div_euclid(SECONDS_PER_DAY),
        local.rem_euclid(SECONDS_PER_DAY),
    );
    // Days to a date, after Howard Hinnant's civil_from_days
    let z = days + DAYS_BEFORE_1970;
    let era = z.div_euclid(DAYS_PER_ERA);
    let day_of_era = z.rem_euclid(DAYS_PER_ERA);
    let year_of_era = (day_of_era - day_of_era / DAYS_PER_FOUR_YEARS
        + day_of_era / DAYS_PER_CENTURY
        - day_of_era / (DAYS_PER_ERA - 1))
        / DAYS_PER_YEAR;
    let day_of_year = day_of_era
        - (DAYS_PER_YEAR * year_of_era + year_of_era / YEARS_PER_LEAP
            - year_of_era / YEARS_PER_CENTURY);
    let mp = (MONTHS_PER_CYCLE * day_of_year + 2) / DAYS_PER_FIVE_MONTHS;
    let day = day_of_year - (DAYS_PER_FIVE_MONTHS * mp + 2) / MONTHS_PER_CYCLE + 1;
    let month = if mp < MONTHS_FROM_MARCH_TO_DECEMBER {
        mp + MARCH
    } else {
        mp - (MONTHS_PER_YEAR - MARCH)
    };
    let year = year_of_era + era * YEARS_PER_ERA + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        seconds / SECONDS_PER_HOUR,
        seconds / SECONDS_PER_MINUTE % MINUTES_PER_HOUR,
        seconds % SECONDS_PER_MINUTE
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(format_datetime(0, 0), "1970-01-01 00:00:00");
        assert_eq!(format_datetime(951_825_599, 0), "2000-02-29 11:59:59");
        assert_eq!(format_datetime(1_798_329_600, 360), "2026-12-27 06:00:00");
        assert_eq!(format_datetime(0, -60), "1969-12-31 23:00:00");
    }
}
