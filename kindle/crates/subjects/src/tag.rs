//! What one raw tag means.

use crate::table::{EMPTY, PAIRS, SUBJECTS};
use crate::text::{clean, key};

/// A part longer than this is a sentence, such as an uploader's advertisement
const MAX_CHARS: usize = 60;
const MAX_WORDS: usize = 7;
/// A whole path or library heading
const MAX_TAG_BYTES: usize = 600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Meaning {
    /// A subject of the table
    Known(&'static str),
    /// Kept as it is written
    Other { key: String, name: String },
}

fn known(key: &str) -> Option<Vec<Meaning>> {
    if let Some((_, both)) = PAIRS.iter().find(|p| p.0 == key) {
        return Some(both.map(Meaning::Known).to_vec());
    }
    // The codes of FictionBook files
    if key.starts_with("sf_") && key != "sf_horror" {
        return Some(vec![Meaning::Known("Science Fiction")]);
    }
    let find = |name: &str| SUBJECTS.iter().find(|c| c.1.contains(&name)).map(|c| c.0);
    find(key)
        .or_else(|| {
            // "horror tales" is horror, "love stories" is love
            [" fiction", " stories", " tales", " novels"]
                .iter()
                .find_map(|end| find(key.strip_suffix(end)?))
        })
        .map(|name| vec![Meaning::Known(name)])
}

fn is_empty_word(key: &str) -> bool {
    EMPTY.contains(&key)
}

/// `FIC050000`, a code of the book trade
fn is_trade_code(word: &str) -> bool {
    // Three letters of the subject, then six digits.
    const CODE_BYTES: usize = 9;
    const LETTERS: usize = 3;
    word.len() == CODE_BYTES
        && word.bytes().take(LETTERS).all(|c| c.is_ascii_uppercase())
        && word.bytes().skip(LETTERS).all(|c| c.is_ascii_digit())
}

/// A doubled Bangla consonant and two more, none with a vowel sign, starts no
/// word: it is a code or a broken encoding
fn is_unreadable(name: &str) -> bool {
    const LOOKED_AT: usize = 4;
    let mut start = name.chars();
    let first: Vec<char> = start.by_ref().take(LOOKED_AT).collect();
    first.len() == LOOKED_AT
        && first[0] == first[1]
        && first.iter().all(|c| ('\u{995}'..='\u{9B9}').contains(c))
}

/// Addresses, advertisements, codes, numbers and broken text
fn is_junk(name: &str, key: &str) -> bool {
    const MARKS: [&str; 16] = [
        "http",
        "www.",
        "@",
        ".com",
        ".net",
        ".org",
        "ebook",
        "e-book",
        "pdf",
        "kindle",
        "scanned",
        "download",
        "uploaded",
        "description",
        "&#",
        "：",
    ];
    let words: Vec<&str> = key.split(' ').collect();
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    // "26abc" or "sort4", but not "20th"
    /// A word of fewer letters before a number is no sign of a code.
    const WORD_BYTES: usize = 4;
    let code = words.len() == 1 && {
        let after = key.trim_start_matches(|c: char| c.is_ascii_digit());
        let before = key.trim_end_matches(|c: char| c.is_ascii_digit());
        (after.len() < key.len() && !["", "st", "nd", "rd", "th", "s"].contains(&after))
            || (before.len() < key.len()
                && before.len() >= WORD_BYTES
                && before.bytes().all(|c| c.is_ascii_alphabetic()))
    };
    // "DLI Books": a collection, named by its initials
    let collection = name.split(' ').collect::<Vec<_>>();
    let collection = matches!(collection.as_slice(), [first, "Books" | "books"]
        if first.len() >= 2 && first.bytes().all(|c| c.is_ascii_uppercase()));
    letters < 2
        || name.contains('\u{FFFD}')
        || name.contains("Ã")
        || name.contains("â€")
        || name.matches('(').count() != name.matches(')').count()
        || MARKS.iter().any(|m| key.contains(m))
        || is_trade_code(name.split(' ').next().unwrap_or_default())
        || code
        || collection
        || key.starts_with("ages ")
        || key.ends_with(" pages)")
        || is_unreadable(name)
}

/// One part of a tag, without the path around it
fn part(name: &str) -> Vec<Meaning> {
    if name.chars().count() > MAX_CHARS || name.split(' ').count() > MAX_WORDS {
        return Vec::new();
    }
    let whole = key(name);
    // "(Gr. 7-9)" and the like after a known name
    let without = whole.split(" (").next().unwrap_or_default();
    if let Some(found) = known(&whole) {
        return found;
    }
    if is_empty_word(&whole) || is_junk(name, &whole) || whole.contains("(fictitious character") {
        return Vec::new();
    }
    if let Some(found) = known(without) {
        return found;
    }
    vec![Meaning::Other {
        key: whole,
        name: name.to_owned(),
    }]
}

/// The subjects a tag puts a book in. Takes a cleaned tag.
pub(crate) fn meanings(tag: &str) -> Vec<Meaning> {
    if tag.len() > MAX_TAG_BYTES {
        return Vec::new();
    }
    // A known name may contain what otherwise separates a path
    if let Some(found) = known(&key(tag)) {
        return found;
    }
    // A library heading: "Subject -- Place -- Fiction"
    let heading: Vec<&str> = tag.split("--").map(str::trim).collect();
    if heading.len() > 1 {
        let keys: Vec<String> = heading.iter().map(|p| key(p)).collect();
        if keys.iter().any(|k| k.starts_with("juvenile")) {
            return vec![Meaning::Known("Children's")];
        }
        // In a story, "History" or "Travel" after the subject is not the kind
        // of book, so only the subject counts
        if keys.iter().any(|k| k == "fiction") {
            return part(heading[0]);
        }
        return heading
            .iter()
            .rev()
            .map(|p| part(p))
            .find(|m| !m.is_empty())
            .unwrap_or_default();
    }
    // A shop's path, the most specific last: the last part that is known,
    // or else the last that says anything
    let mut path = vec![tag];
    for separator in [" / ", " > ", " - ", ": "] {
        path = path.iter().flat_map(|p| p.split(separator)).collect();
    }
    if is_junk_path(tag) {
        return Vec::new();
    }
    let parts: Vec<Vec<Meaning>> = path.iter().rev().map(|p| part(p.trim())).collect();
    let is_known = |m: &&Vec<Meaning>| matches!(m.first(), Some(Meaning::Known(_)));
    parts
        .iter()
        .find(is_known)
        .or_else(|| parts.iter().find(|m| !m.is_empty()))
        .cloned()
        .unwrap_or_default()
}

/// Addresses and trade codes are junk as a whole, not part by part
fn is_junk_path(tag: &str) -> bool {
    let key = key(tag);
    is_trade_code(tag.split(' ').next().unwrap_or_default())
        || key.contains("://")
        || key.contains("www.")
        || key.contains('：')
}

/// The tags of a book: one to a line, or between commas or semicolons
pub(crate) fn split(raw: &str) -> impl Iterator<Item = String> + '_ {
    raw.split(['\n', '\r', '\0', ',', ';', '،', '؛'])
        .map(clean)
        .filter(|t| !t.is_empty())
}

pub(crate) fn tag_key(tag: &str) -> String {
    key(&clean(tag))
}
