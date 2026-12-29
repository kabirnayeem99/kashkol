//! The typed text cut into words and brackets, and what a word is spelled like.

/// SQLite takes 32766 parameters
const MAX_WORDS: usize = 10_000;
const DECIMAL: u32 = 10;

#[derive(Debug)]
pub(super) enum Token {
    Open,
    Close,
    Word(String),
}

pub(super) fn is_quote(c: char) -> bool {
    matches!(c, '"' | '“' | '”')
}

/// Splits at spaces outside quotes, and takes brackets off the ends of words. A
/// missing end quote ends with the text.
pub(super) fn tokens(query: &str) -> Vec<Token> {
    let mut words = vec![String::new()];
    let mut quoted = false;
    for c in query.chars() {
        if is_quote(c) {
            quoted = !quoted;
        } else if c.is_whitespace() && !quoted {
            words.push(String::new());
            continue;
        }
        if let Some(word) = words.last_mut() {
            word.push(c);
        }
    }
    let mut tokens = Vec::new();
    for word in words.iter().filter(|w| !w.is_empty()) {
        let body = word.trim_start_matches('(');
        tokens.extend((body.len()..word.len()).map(|_| Token::Open));
        // Brackets that pair up within the word, as in f(x), belong to it
        let (mut open, mut unpaired, mut inside) = (0usize, 0usize, false);
        for c in body.chars() {
            match c {
                c if is_quote(c) => inside = !inside,
                '(' if !inside => open += 1,
                ')' if !inside && open > 0 => open -= 1,
                ')' if !inside => unpaired += 1,
                _ => {}
            }
        }
        let closing = (body.len() - body.trim_end_matches(')').len()).min(unpaired);
        let body = &body[..body.len() - closing];
        if !body.is_empty() {
            tokens.push(Token::Word(body.to_owned()));
        }
        tokens.extend((0..closing).map(|_| Token::Close));
        if tokens.len() > MAX_WORDS {
            break;
        }
    }
    tokens.truncate(MAX_WORDS);
    tokens
}

/// ASCII digits for Arabic, Persian, Urdu and Bengali ones, without the marks
/// that set the writing direction
pub(super) fn plain(value: &str) -> String {
    value
        .chars()
        .filter_map(|c| {
            let digit = |zero: char| char::from_digit(c as u32 - zero as u32, DECIMAL);
            match c {
                '٠'..='٩' => digit('٠'),
                '۰'..='۹' => digit('۰'),
                '০'..='৯' => digit('০'),
                '٫' => Some('.'),
                '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' => None,
                '\u{2066}'..='\u{2069}' => None,
                c if is_quote(c) => None,
                c => Some(c.to_ascii_lowercase()),
            }
        })
        .collect()
}

pub(super) fn half_typed(value: &str, words: &[&str]) -> bool {
    words.iter().any(|w| w.starts_with(value) && *w != value)
}
