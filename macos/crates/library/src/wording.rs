//! How numbers of books are written, the same in the app and on the web

use crate::values::Progress;

/// Keeps 57%, kept as 56.99999999999999, from showing as 56%
const ROUNDING: f64 = 1e-6;

/// The whole percent to show. Rounded down, so that 100 is only the end, and
/// at least 1 once a book is begun.
pub fn shown_percent(progress: Progress) -> u8 {
    if progress.0 <= 0.0 {
        return 0;
    }
    (progress.0 + ROUNDING).clamp(1.0, Progress::FULL.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_rounds_down() {
        let shown = [0.0, 0.2, 41.6, 56.999_999_999_999_99, 99.6, 100.0]
            .map(|p| shown_percent(Progress(p)));
        assert_eq!(shown, [0, 1, 41, 57, 99, 100]);
    }
}
