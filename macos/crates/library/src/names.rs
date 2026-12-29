use book_files::safe_name::{clean, cut};
use book_files::{format, title};
use unicode_normalization::UnicodeNormalization;

/// APFS counts UTF-8 bytes, an Urdu letter is two of them
const MAX_BYTES: usize = 255;
const MIN_AUTHOR_BYTES: usize = 80;

pub const BOOK_FORMATS: &[&str] = &format::LIBRARY_FORMATS;

pub(crate) fn key(name: &str) -> String {
    name.nfc()
        .collect::<String>()
        .to_lowercase()
        .nfc()
        .collect()
}

/// What the files of one book share: the name without its ending
pub(crate) fn file_name_key(name: &str) -> String {
    key(format::split(name).stem)
}

fn sanitize(text: &str) -> String {
    clean(&text.nfc().collect::<String>())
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
    let author = sanitize(&authors.join(title::BETWEEN_AUTHORS));
    if author.is_empty() {
        return format!("{}{suffix}", cut(&title, budget));
    }
    let budget = budget.saturating_sub(title::BEFORE_AUTHORS.len());
    let author = cut(
        &author,
        budget.saturating_sub(title.len()).max(MIN_AUTHOR_BYTES),
    );
    let title = cut(&title, budget.saturating_sub(author.len()));
    format!("{title}{}{author}{suffix}", title::BEFORE_AUTHORS)
}

pub(crate) fn parse_stem(stem: &str) -> (String, Vec<String>) {
    let stem: String = stem.nfc().collect();
    let (title, authors) = title::title_and_authors(&stem);
    (
        title.to_owned(),
        authors.into_iter().map(str::to_owned).collect(),
    )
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
    }
}
