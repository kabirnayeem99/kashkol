//! A count and its word, as a reader is told them: one book, two books.

/// `one` for a count of one, else `many`. For words that change, and for what
/// stands around them.
pub fn word<'a>(count: u64, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 { one } else { many }
}

/// "1 book", "2 books": the count before a word that only takes an s
pub fn counted(count: u64, one: &str) -> String {
    let s = word(count, "", "s");
    format!("{count} {one}{s}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_thing_is_told_as_one_and_any_other_count_as_many() {
        assert_eq!(counted(0, "page"), "0 pages");
        assert_eq!(counted(1, "page"), "1 page");
        assert_eq!(counted(2, "page"), "2 pages");
        assert_eq!(word(1, "is", "are"), "is");
        assert_eq!(word(2, "is", "are"), "are");
    }
}
