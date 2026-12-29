//! Dates as books write them

const MONTHS: u8 = 12;
const MOST_DAYS: u8 = 31;
const YEAR_DIGITS: usize = 4;

/// `YYYY`, `YYYY-MM` or `YYYY-MM-DD` from the start of a date, `None` if it
/// isn't one
pub fn date_prefix(text: &str) -> Option<&str> {
    let day = text.trim().split(['T', ' ']).next()?;
    let parts: Vec<&str> = day.split('-').collect();
    let digits = |s: &str, len: usize| s.len() == len && s.bytes().all(|b| b.is_ascii_digit());
    let in_range =
        |s: &str, max: u8| digits(s, 2) && s.parse::<u8>().is_ok_and(|n| (1..=max).contains(&n));
    let valid = match parts.as_slice() {
        [y] => digits(y, YEAR_DIGITS),
        [y, m] => digits(y, YEAR_DIGITS) && in_range(m, MONTHS),
        [y, m, d] => digits(y, YEAR_DIGITS) && in_range(m, MONTHS) && in_range(d, MOST_DAYS),
        _ => false,
    };
    valid.then_some(day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_and_days_are_within_range() {
        assert_eq!(date_prefix(" 2020-12-31T10:00:00"), Some("2020-12-31"));
        assert_eq!(date_prefix("2020"), Some("2020"));
        assert_eq!(date_prefix("2020-13-00"), None);
        assert_eq!(date_prefix("2020-00"), None);
    }
}
