//! A search inside the open book is run a part at a time, so that a touch is
//! soon answered.

use std::time::Duration;

/// No more results than this are asked for.
pub(crate) const MOST: u32 = 1000;
/// As long as one part of a long search should take.
const PART: Duration = Duration::from_millis(150);
/// The pages of the first part, and of the largest.
pub(crate) const FIRST_PART: u32 = 4;
const LARGEST_PART: u32 = 512;
/// A part is at most this many times the one before it.
const GROWTH: u32 = 4;

/// The pages of the next part, after one of `part` pages that `took` this
/// long, which is not nothing: as many as take the time of a part.
pub(crate) fn next_part(part: u32, took: Duration) -> u32 {
    let fits = u128::from(part) * PART.as_micros() / took.as_micros();
    let most = part.saturating_mul(GROWTH).min(LARGEST_PART);
    u32::try_from(fits).unwrap_or(most).clamp(1, most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_follows_the_time_the_last_one_took() {
        assert_eq!(next_part(8, PART), 8);
        assert_eq!(next_part(8, PART * 2), 4);
        assert_eq!(next_part(8, PART * 100), 1);
        assert_eq!(next_part(8, Duration::from_millis(1)), 8 * GROWTH);
        assert_eq!(
            next_part(LARGEST_PART, Duration::from_millis(1)),
            LARGEST_PART
        );
    }
}
