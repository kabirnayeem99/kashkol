//! File names that every disk a book goes to takes

use std::borrow::Cow;

/// E-readers limit names to 255 bytes, which also keeps them within the 255
/// UTF-16 units of FAT and exFAT. Some room is left for what e-readers add.
pub const EREADER_NAME_BYTES: usize = 230;

const NUKTA: char = '\u{09BC}';

/// `text` without what a disk refuses or what cannot be seen
pub fn clean(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter_map(|c| match c {
            '*' | '?' | '"' => None,
            '/' | '\\' | ':' | '<' | '>' | '|' => Some(' '),
            // Invisible direction marks. The joiners stay, Urdu and Bengali need them.
            '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{FEFF}' => None,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => None,
            c if c.is_control() || c.is_whitespace() => Some(' '),
            c => Some(c),
        })
        .collect();
    let one_line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    trim(&one_line).to_owned()
}

fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// The longest start of `text` that is at most `max` bytes
pub fn cut(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    trim(&text[..end])
}

/// `stem` made safe and short enough that with `suffix` it has at most
/// `max_bytes`. `fallback` if nothing of the stem is left.
pub fn file_name(stem: &str, suffix: &str, max_bytes: usize, fallback: &str) -> String {
    let clean = clean(stem);
    let stem = cut(&clean, max_bytes.saturating_sub(suffix.len()));
    let stem = if stem.is_empty() { fallback } else { stem };
    format!("{stem}{suffix}")
}

/// Writes the Bengali letters U+09DC, U+09DD and U+09DF in one part. A normal
/// form splits them in two, and macOS cannot open a file on a FAT disk that an
/// e-reader named so.
pub fn one_part_letters(name: &str) -> Cow<'_, str> {
    if !name.contains(NUKTA) {
        return Cow::Borrowed(name);
    }
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        let joined = match (c, out.chars().next_back()) {
            (NUKTA, Some('\u{09A1}')) => Some('\u{09DC}'),
            (NUKTA, Some('\u{09A2}')) => Some('\u{09DD}'),
            (NUKTA, Some('\u{09AF}')) => Some('\u{09DF}'),
            _ => None,
        };
        match joined {
            Some(one) => {
                out.pop();
                out.push(one);
            }
            None => out.push(c),
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_disks_refuse_goes() {
        assert_eq!(
            file_name("What is \"love\"*?", ".epub", EREADER_NAME_BYTES, "Book"),
            "What is love.epub"
        );
        assert_eq!(
            file_name("  .a/b\\c|d<e>f:. ", ".pdf", 99, "Book"),
            "a b c d e f.pdf"
        );
        assert_eq!(file_name("...", ".pdf", 99, "Book"), "Book.pdf");
        assert!(clean("می\u{200C}خواہم").contains('\u{200C}'));
    }

    #[test]
    fn names_are_cut_by_bytes_between_letters() {
        let long = "ک".repeat(300);
        let name = file_name(&long, ".epub", EREADER_NAME_BYTES, "Book");
        assert!(name.len() <= EREADER_NAME_BYTES && name.len() > EREADER_NAME_BYTES - 3);
        assert!(name.ends_with("ک.epub"));
    }

    #[test]
    fn bengali_letters_are_in_one_part() {
        assert_eq!(
            one_part_letters("\u{09A1}\u{09BC} \u{09A2}\u{09BC} \u{09AF}\u{09BC}.epub"),
            "\u{09DC} \u{09DD} \u{09DF}.epub"
        );
        assert_eq!(one_part_letters("ক\u{09BC}"), "ক\u{09BC}");
        assert_eq!(one_part_letters("plain"), "plain");
    }
}
