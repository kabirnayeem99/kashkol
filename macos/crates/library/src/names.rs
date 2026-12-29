use unicode_normalization::UnicodeNormalization;

/// APFS counts UTF-8 bytes, an Urdu letter is two of them
const MAX_BYTES: usize = 255;
const MIN_AUTHOR_BYTES: usize = 80;

pub const BOOK_FORMATS: &[&str] = &[
    "epub", "kepub", "pdf", "mobi", "azw", "azw3", "kfx", "fb2", "djvu", "cbz", "cbr",
];

pub(crate) fn is_book_format(ext: &str) -> bool {
    BOOK_FORMATS.contains(&ext)
}

pub(crate) fn split_ext(name: &str) -> (&str, String) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext.to_lowercase()),
        _ => (name, String::new()),
    }
}

pub(crate) fn key(name: &str) -> String {
    name.nfc()
        .collect::<String>()
        .to_lowercase()
        .nfc()
        .collect()
}

pub(crate) fn file_name_key(name: &str) -> String {
    key(split_ext(name).0)
}

fn sanitize(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter_map(|c| match c {
            '*' | '?' | '"' => None,
            '/' | '\\' | ':' | '<' | '>' | '|' => Some(' '),
            // Invisible direction marks. The zero width non-joiner stays, Urdu needs it.
            '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{FEFF}' => None,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => None,
            c if c.is_control() || c.is_whitespace() => Some(' '),
            c => Some(c),
        })
        .nfc()
        .collect();
    trim(&crate::model::one_line(&cleaned)).to_owned()
}

fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

fn cut(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    trim(&text[..end])
}

pub(crate) fn file_name_for(title: &str, authors: &[String], ext: &str, copy: u32) -> String {
    let suffix = if copy > 1 {
        format!(" ({copy})")
    } else {
        String::new()
    };
    let budget = MAX_BYTES.saturating_sub(ext.len() + 1 + suffix.len());
    let mut title = sanitize(title);
    if title.is_empty() {
        title = "Untitled".to_owned();
    }
    let author = sanitize(&authors.join(" & "));
    if author.is_empty() {
        return format!("{}{suffix}", cut(&title, budget));
    }
    let budget = budget.saturating_sub(" - ".len());
    let author = cut(
        &author,
        budget.saturating_sub(title.len()).max(MIN_AUTHOR_BYTES),
    );
    let title = cut(&title, budget.saturating_sub(author.len()));
    format!("{title} - {author}{suffix}")
}

pub(crate) fn parse_stem(stem: &str) -> (String, Vec<String>) {
    let stem: String = stem.nfc().collect();
    let stem = without_copy_number(stem.trim());
    match stem.rsplit_once(" - ") {
        Some((title, author)) if !title.trim().is_empty() && !author.trim().is_empty() => {
            let authors = author.split(" & ").map(|a| a.trim().to_owned()).collect();
            (title.trim().to_owned(), authors)
        }
        _ => (stem.to_owned(), Vec::new()),
    }
}

fn without_copy_number(stem: &str) -> &str {
    let Some((rest, number)) = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")) else {
        return stem;
    };
    let is_copy = number.len() <= 2 && number.parse::<u8>().is_ok_and(|n| n > 1);
    if is_copy {
        rest
    } else {
        stem
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stem(title: &str, author: &str) -> String {
        file_name_for(title, &[author.to_owned()], "epub", 1)
    }

    #[test]
    fn urdu_is_kept() {
        assert_eq!(stem("آنگن", "خدیجہ مستور"), "آنگن - خدیجہ مستور");
        assert_eq!(stem("ا\u{653}گ", "x"), "آگ - x");
        assert!(stem("می\u{200C}خواہم", "x").contains('\u{200C}'));
    }

    #[test]
    fn illegal_characters_go() {
        assert_eq!(
            stem("Dune: \"Part\"/Two?*", "A\\B<C>|\u{7}D"),
            "Dune Part Two - A B C D"
        );
        assert_eq!(stem("...hidden", "King Jr."), "hidden - King Jr");
        assert_eq!(stem("???", "A"), "Untitled - A");
        assert_eq!(file_name_for("Alone", &[], "epub", 1), "Alone");
        assert_eq!(stem("\u{202E}evil", "A"), "evil - A");
    }

    #[test]
    fn length_is_in_bytes_and_never_splits_a_letter() {
        for (title, author) in [
            ("ک".repeat(300), "م".repeat(20)),
            ("ک".repeat(20), "م".repeat(300)),
            ("ک".repeat(300), "م".repeat(300)),
            ("a".to_owned() + &"😀".repeat(100), "b".to_owned()),
        ] {
            for copy in [1, 2, 10] {
                let name =
                    file_name_for(&title, std::slice::from_ref(&author), "epub", copy) + ".epub";
                assert!(name.len() <= 255, "{}", name.len());
                assert!(name.len() >= 245, "wasted space: {}", name.len());
                assert!(name.contains(" - "));
                assert_eq!(copy > 1, name.contains(&format!(" ({copy}).")));
            }
        }
    }

    #[test]
    fn keys_ignore_case_and_normal_form() {
        assert_eq!(key("CAFÉ.epub"), key("cafe\u{301}.EPUB"));
        assert_ne!(key("a.epub"), key("b.epub"));
    }

    #[test]
    fn parsing_reverses_naming() {
        let authors = vec!["A".to_owned(), "B".to_owned()];
        assert_eq!(
            parse_stem(&file_name_for("One - Two", &authors, "pdf", 3)),
            ("One - Two".to_owned(), authors)
        );
        assert_eq!(
            parse_stem("Report (1999)"),
            ("Report (1999)".to_owned(), vec![])
        );
        assert_eq!(split_ext("a.b.EPUB"), ("a.b", "epub".to_owned()));
        assert_eq!(split_ext(".hidden"), (".hidden", String::new()));
    }
}
