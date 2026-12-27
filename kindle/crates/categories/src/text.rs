//! Cleaning and comparing tags. Not the whole of Unicode normalisation, which
//! needs large tables: it composes what the app's scripts (Latin, Bangla,
//! Urdu) are written with in two ways.

/// (letter, mark, the one character for both)
const COMPOSED: &[(char, char, char)] = &[
    ('ا', '\u{653}', 'آ'),
    ('ا', '\u{654}', 'أ'),
    ('ا', '\u{655}', 'إ'),
    ('و', '\u{654}', 'ؤ'),
    ('ي', '\u{654}', 'ئ'),
    ('ہ', '\u{654}', 'ۂ'),
    ('ے', '\u{654}', 'ۓ'),
    ('\u{9C7}', '\u{9BE}', '\u{9CB}'),
    ('\u{9C7}', '\u{9D7}', '\u{9CC}'),
];

/// Latin letters with accents, by accent: letters and what they become
const ACCENTS: &[(char, &str, &str)] = &[
    ('\u{300}', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
    ('\u{301}', "aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"),
    ('\u{302}', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
    ('\u{303}', "anoANO", "ãñõÃÑÕ"),
    ('\u{308}', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
    ('\u{30A}', "aA", "åÅ"),
    ('\u{327}', "cC", "çÇ"),
];

fn compose(letter: char, mark: char) -> Option<char> {
    // Quickly past everything that is not one of the marks
    if !matches!(mark, '\u{300}'..='\u{36F}' | '\u{653}'..='\u{655}' | '\u{9BE}' | '\u{9D7}') {
        return None;
    }
    if let Some((_, from, to)) = ACCENTS.iter().find(|a| a.0 == mark) {
        let at = from.chars().position(|c| c == letter)?;
        return to.chars().nth(at);
    }
    COMPOSED
        .iter()
        .find(|c| c.0 == letter && c.1 == mark)
        .map(|c| c.2)
}

/// Marks that only set the direction of text, or cannot be seen. The zero
/// width joiners stay: Bangla and Urdu spelling uses them.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{AD}' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{61C}' | '\u{FEFF}'
    ) || ('\u{202A}'..='\u{202E}').contains(&c)
        || ('\u{2066}'..='\u{2069}').contains(&c)
}

/// The tag as it may be shown: one space between words, composed, without
/// control and direction characters
pub(crate) fn clean(tag: &str) -> String {
    let mut out = String::with_capacity(tag.len());
    let mut space = false;
    for c in tag.chars() {
        if is_invisible(c) {
            continue;
        }
        if c.is_whitespace() || c.is_control() {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        } else if let Some(both) = out.chars().next_back().and_then(|last| compose(last, c)) {
            out.pop();
            out.push(both);
            continue;
        }
        out.push(c);
    }
    out
}

/// Equal for spellings that are the same word. Takes a cleaned tag.
pub(crate) fn key(tag: &str) -> String {
    let mut out = String::with_capacity(tag.len());
    for c in tag.chars() {
        match c {
            '\u{200C}' | '\u{200D}' => {}
            // Arabic letters typed for the Urdu ones
            'ي' | 'ى' => out.push('ی'),
            'ك' => out.push('ک'),
            // Bangla letters with a dot, in their two forms
            '\u{9DC}' => out.push_str("\u{9A1}\u{9BC}"),
            '\u{9DD}' => out.push_str("\u{9A2}\u{9BC}"),
            '\u{9DF}' => out.push_str("\u{9AF}\u{9BC}"),
            '’' | '‘' => out.push('\''),
            '‐' | '‑' | '–' | '—' => out.push('-'),
            '&' => out.push_str("and"),
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}
