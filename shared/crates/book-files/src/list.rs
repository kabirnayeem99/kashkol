//! The lists a book has: its authors, tags and languages.

use std::collections::HashSet;

/// Without spaces at the ends, and one space wherever there are several or a
/// line break
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What two items have in common if a reader takes them for one: capitals and
/// spaces do not count
pub fn key(item: &str) -> String {
    one_line(item).to_lowercase()
}

/// Each item on one line, without empty ones and repeats. Of two that differ
/// in capitals only, the first stays.
pub fn tidy<'a>(items: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .map(one_line)
        .filter(|item| !item.is_empty() && seen.insert(item.to_lowercase()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_listed_once_however_it_is_spaced_or_capitalised() {
        let authors = [" Ada  Finch ", "ada finch", "", " ", "Bo\nReed"];
        assert_eq!(tidy(authors), ["Ada Finch", "Bo Reed"]);
        assert_eq!(key("Ada  Finch"), key("ada finch "));
    }
}
