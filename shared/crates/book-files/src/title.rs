//! Title and authors as a file name tells them: `Title - A & B (2)`

/// Between the title and the authors
pub const BEFORE_AUTHORS: &str = " - ";
pub const BETWEEN_AUTHORS: &str = " & ";
/// A number in brackets above this is a year or a part of the title, not the
/// number of a copy
const MOST_COPY_DIGITS: usize = 2;

/// The title and authors in a name without its ending
pub fn title_and_authors(stem: &str) -> (&str, Vec<&str>) {
    let stem = without_copy_number(stem.trim());
    match stem.rsplit_once(BEFORE_AUTHORS) {
        Some((title, authors)) if !title.trim().is_empty() && !authors.trim().is_empty() => (
            title.trim(),
            authors.split(BETWEEN_AUTHORS).map(str::trim).collect(),
        ),
        _ => (stem, Vec::new()),
    }
}

/// Without the ` (2)` that tells two files of one name apart
fn without_copy_number(stem: &str) -> &str {
    let Some((rest, number)) = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")) else {
        return stem;
    };
    let is_copy = number.len() <= MOST_COPY_DIGITS && number.parse::<u8>().is_ok_and(|n| n > 1);
    if is_copy { rest } else { stem }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_dash_begins_the_authors() {
        assert_eq!(
            title_and_authors("Sapiens - Harari (2)"),
            ("Sapiens", vec!["Harari"])
        );
        assert_eq!(
            title_and_authors("One - Two - A & B"),
            ("One - Two", vec!["A", "B"])
        );
        assert_eq!(
            title_and_authors("Report (1999)"),
            ("Report (1999)", vec![])
        );
    }
}
