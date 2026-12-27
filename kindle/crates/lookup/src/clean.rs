//! The selected text, cleaned as KOReader cleans it before a lookup:
//! `util.cleanupSelectedText` and then `ReaderDictionary:cleanSelection`.

/// Punctuation that KOReader's ASCII-only rule leaves but its word selection
/// never includes: Urdu and Bengali stops, and angle quotes.
const MORE_PUNCTUATION: [char; 8] = ['۔', '،', '؛', '؟', '«', '»', '।', '॥'];

/// Lua's `%s` in the C locale.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c')
}

fn is_edge_punctuation(c: char) -> bool {
    c.is_ascii_punctuation() || MORE_PUNCTUATION.contains(&c)
}

/// What KOReader removes wherever it is: its pattern for "general punctuation"
/// covers U+2000 to U+20FF, the zero-width joiners among them.
fn is_general_punctuation(c: char) -> bool {
    matches!(c, '\u{2000}'..='\u{20ff}')
}

/// Trims, and makes one space of every run of white space.
fn spaces(text: &str) -> String {
    let words: Vec<&str> = text.split(is_space).filter(|w| !w.is_empty()).collect();
    words.join(" ")
}

/// The word or phrase to look up; empty if nothing is left.
pub fn clean(selected: &str) -> String {
    // A soft hyphen and a byte order mark never reach KOReader's cleaning, as
    // its engine leaves them out of the selection.
    let selected = selected.replace(['\u{ad}', '\u{feff}'], "");
    let spaced = spaces(&selected.replace('\u{a0}', " ")).replace('\u{2019}', "'");
    // Spaces that only now come to the edges shield the punctuation before
    // them, in KOReader as here.
    let kept: String = spaced
        .chars()
        .filter(|&c| !is_general_punctuation(c))
        .collect();

    let stripped = kept.trim_matches(is_edge_punctuation);
    let mut word: String = stripped
        .chars()
        .filter(|&c| !matches!(c, '·' | '|' | '↑' | 'ˈ' | 'ˌ'))
        .collect();
    if word.ends_with("'s") {
        word.truncate(word.len() - 2);
    }
    // French elisions.
    let mut rest = word.as_str();
    let mut start = rest.chars();
    if start.next().is_some_and(|c| "LSDMNTlsdmnt".contains(c)) && start.next() == Some('\'') {
        rest = &rest[2..];
    }
    if let Some(after) = ["qu'", "Qu'", "qU'", "QU'"]
        .iter()
        .find_map(|prefix| rest.strip_prefix(prefix))
    {
        rest = after;
    }
    spaces(rest)
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn punctuation_quotes_and_marks() {
        for (selected, word) in [
            ("  “Hello,” ", "Hello"),
            ("(word).", "word"),
            ("author’s", "author"),
            ("l'amour", "amour"),
            ("qu'autrefois,", "autrefois"),
            ("extra\u{ad}ordinary", "extraordinary"),
            ("کتا\u{200c}ب۔", "کتاب"),
            ("«বই।»", "বই"),
            ("two\n  words", "two words"),
            ("well-known", "well-known"),
            ("mid·dle", "middle"),
            ("—…—", ""),
            ("", ""),
        ] {
            assert_eq!(clean(selected), word, "{selected:?}");
        }
    }
}
