//! A book's number in its series. 0 is a number, that of a prequel: a book
//! without a number is not the same as one numbered 0.

/// Stands for no number where the place of a number is always filled
pub const NO_NUMBER: f32 = -1.0;

/// Places after the point of a number in a series
const PLACES: usize = 2;

/// `0`, `2`, `2.5`
pub fn number_text(number: f64) -> String {
    let text = format!("{number:.PLACES$}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The number to show, if there is one where [`NO_NUMBER`] may stand
pub fn shown_number(number: f32) -> Option<String> {
    (number >= 0.0).then(|| number_text(number.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prequel_shows_its_number_nought() {
        assert_eq!(shown_number(0.0).as_deref(), Some("0"));
        assert_eq!(shown_number(NO_NUMBER), None);
    }

    #[test]
    fn numbers_are_written_without_needless_places() {
        let written = [0.0, 2.0, 2.5, 10.0, 1.333].map(number_text);
        assert_eq!(written, ["0", "2", "2.5", "10", "1.33"]);
    }
}
