//! The checks follow calibre's "Quality Check" plugin by Grant Drake, GPL v3.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{Finding, FindingKind, Severity};

const MAX_TAGS: usize = 5;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BookMetadata {
    pub title: String,
    pub authors: Vec<String>,
    pub tags: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    /// ISO 639 codes such as `ur`, `urd` or `en-GB`.
    pub languages: Vec<String>,
}

pub fn check_metadata(metadata: BookMetadata) -> Vec<Finding> {
    let mut findings = Vec::new();
    check_title(&metadata, &mut findings);
    check_authors(&metadata, &mut findings);
    check_tags(&metadata, &mut findings);
    check_series(&metadata, &mut findings);
    check_languages(&metadata, &mut findings);
    findings
}

fn suspicious(findings: &mut Vec<Finding>, kind: FindingKind, message: impl Into<String>) {
    findings.push(Finding::new(kind, Severity::Warning, message));
}

fn is_unknown(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    matches!(
        text.as_str(),
        "" | "unknown" | "untitled" | "n/a" | "none" | "نامعلوم"
    )
}

fn check_title(metadata: &BookMetadata, findings: &mut Vec<Finding>) {
    let title = metadata.title.trim();
    if is_unknown(title) {
        findings.push(Finding::new(
            FindingKind::MissingTitle,
            Severity::Error,
            "The title is missing.",
        ));
        return;
    }
    let mut add = |message: &str| suspicious(findings, FindingKind::SuspiciousTitle, message);
    if is_garbled(title) {
        add("The title contains garbled characters.");
    }
    let lower = title.to_lowercase();
    if [".epub", ".mobi", ".azw3", ".pdf", ".docx", ".html"]
        .iter()
        .any(|extension| lower.ends_with(extension))
        || (title.contains('_') && !title.contains(' '))
    {
        add("The title looks like a file name.");
    }
    if starts_with_number_prefix(title) || title.contains(" - ") {
        add("The title may include a series name or number.");
    }
    if is_one_case(title) && title.split_whitespace().count() > 1 {
        add("The title is all in capitals or all in lower case.");
    }
    if metadata
        .authors
        .iter()
        .any(|a| a.trim().to_lowercase() == lower)
    {
        add("The title is the same as the author.");
    }
}

fn check_authors(metadata: &BookMetadata, findings: &mut Vec<Finding>) {
    if metadata.authors.iter().all(|a| is_unknown(a)) {
        findings.push(Finding::new(
            FindingKind::MissingAuthor,
            Severity::Error,
            "The author is missing.",
        ));
        return;
    }
    let mut seen = HashSet::new();
    for author in &metadata.authors {
        let author = author.trim();
        let mut add =
            |message: String| suspicious(findings, FindingKind::SuspiciousAuthor, message);
        if is_unknown(author) {
            add("One of the authors is empty or unknown.".into());
            continue;
        }
        if !seen.insert(author.to_lowercase()) {
            add(format!("The author {author} is listed twice."));
        }
        if is_garbled(author) {
            add(format!("The author {author} contains garbled characters."));
        }
        if author.contains([',', '،']) {
            add(format!(
                "The author {author} may be written last name first."
            ));
        }
        if author.contains(['&', ';']) || author.to_lowercase().contains(" and ") {
            add(format!("The author {author} may be several people."));
        }
        if is_one_case(author) && author.chars().filter(|c| c.is_alphabetic()).count() > 3 {
            add(format!(
                "The author {author} is all in capitals or all in lower case."
            ));
        }
        if author.contains(|c: char| c.is_numeric() || "_@/\\<>[]{}".contains(c)) {
            add(format!("The author {author} contains unusual characters."));
        }
    }
}

fn check_tags(metadata: &BookMetadata, findings: &mut Vec<Finding>) {
    let tags: Vec<&str> = metadata.tags.iter().map(|t| t.trim()).collect();
    if tags.iter().all(|t| t.is_empty()) {
        findings.push(Finding::new(
            FindingKind::MissingTags,
            Severity::Info,
            "The book has no tags.",
        ));
        return;
    }
    let mut seen = HashSet::new();
    for tag in &tags {
        if tag.is_empty() {
            suspicious(
                findings,
                FindingKind::SuspiciousTags,
                "One of the tags is empty.",
            );
        } else if !seen.insert(tag.to_lowercase()) {
            let message = format!("The tag {tag} is there twice.");
            suspicious(findings, FindingKind::SuspiciousTags, message);
        }
    }
    if seen.len() > MAX_TAGS {
        findings.push(Finding::new(
            FindingKind::SuspiciousTags,
            Severity::Info,
            format!("The book has {} tags, more than {MAX_TAGS}.", seen.len()),
        ));
    }
}

fn check_series(metadata: &BookMetadata, findings: &mut Vec<Finding>) {
    let mut add = |message: &str| suspicious(findings, FindingKind::SuspiciousSeries, message);
    let series = metadata
        .series
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    if series.is_empty() {
        if metadata.series.is_some() {
            add("The series name is empty.");
        }
        return;
    }
    if is_unknown(series) {
        add("The series name is only a placeholder.");
    }
    if is_garbled(series) {
        add("The series name contains garbled characters.");
    }
    match metadata.series_index {
        None => add("The book is in a series but has no number."),
        Some(index) if !index.is_finite() || index < 0.0 => add("The series number is not valid."),
        Some(_) => {}
    }
    if series
        .rsplit_once(['#', ' '])
        .is_some_and(|(_, last)| !last.is_empty() && last.chars().all(char::is_numeric))
        && series.contains('#')
    {
        add("The series name seems to include the number.");
    }
}

fn check_languages(metadata: &BookMetadata, findings: &mut Vec<Finding>) {
    let languages: Vec<String> = metadata
        .languages
        .iter()
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !matches!(l.as_str(), "" | "und" | "unknown"))
        .collect();
    if languages.is_empty() {
        findings.push(Finding::new(
            FindingKind::MissingLanguage,
            Severity::Warning,
            "The language is missing.",
        ));
        return;
    }
    let primary: Vec<&str> = languages
        .iter()
        .map(|l| l.split(['-', '_']).next().unwrap_or_default())
        .collect();
    for (language, code) in languages.iter().zip(&primary) {
        if !matches!(code.len(), 2 | 3) || !code.chars().all(|c| c.is_ascii_alphabetic()) {
            let message = format!("{language} is not a language code.");
            suspicious(findings, FindingKind::SuspiciousLanguage, message);
            return;
        }
    }
    if let Some((script, codes)) = script_of(&metadata.title) {
        if !primary.iter().any(|code| codes.contains(code)) {
            let message = format!(
                "The title is in {script} script, but the language is {}.",
                languages.join(", ")
            );
            suspicious(findings, FindingKind::SuspiciousLanguage, message);
        }
    }
}

type CharTest = fn(char) -> bool;

fn script_of(text: &str) -> Option<(&'static str, &'static [&'static str])> {
    const ARABIC: &[&str] = &[
        "ar", "ara", "ur", "urd", "fa", "fas", "per", "prs", "ps", "pus", "sd", "snd", "ug", "uig",
        "pa", "pan", "pnb", "ks", "kas", "ku", "kur", "ckb", "bal", "skr", "ota", "ms", "msa",
        "may", "az", "aze", "bft", "brh", "khw",
    ];
    const BENGALI: &[&str] = &["bn", "ben", "as", "asm", "mni", "bpy", "syl"];
    const HAN: &[&str] = &[
        "zh", "zho", "chi", "cmn", "yue", "lzh", "wuu", "ja", "jpn", "ko", "kor",
    ];
    const KANA: &[&str] = &["ja", "jpn"];
    const HANGUL: &[&str] = &["ko", "kor"];
    const HEBREW: &[&str] = &["he", "heb", "yi", "yid", "lad"];
    let scripts: [(&str, &[&str], CharTest); 6] = [
        (
            "Arabic",
            ARABIC,
            |c| matches!(c, '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' | '\u{8a0}'..='\u{8ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefe}'),
        ),
        ("Bengali", BENGALI, |c| matches!(c, '\u{980}'..='\u{9ff}')),
        ("Japanese", KANA, |c| matches!(c, '\u{3040}'..='\u{30ff}')),
        ("Korean", HANGUL, |c| matches!(c, '\u{ac00}'..='\u{d7a3}')),
        ("Hebrew", HEBREW, |c| matches!(c, '\u{590}'..='\u{5ff}')),
        (
            "Chinese",
            HAN,
            |c| matches!(c, '\u{3400}'..='\u{9fff}' | '\u{20000}'..='\u{323af}'),
        ),
    ];
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    scripts
        .into_iter()
        .find(|(_, _, test)| {
            let count = text
                .chars()
                .filter(|c| c.is_alphabetic() && test(*c))
                .count();
            count * 2 > letters
        })
        .map(|(name, codes, _)| (name, codes))
}

fn is_garbled(text: &str) -> bool {
    let is_continuation = |c: char| {
        encoding_rs::WINDOWS_1252
            .encode(c.encode_utf8(&mut [0; 4]))
            .0
            .first()
            >= Some(&0x80)
    };
    let mut pairs = text.chars().zip(text.chars().skip(1));
    let misread = pairs.any(|(a, b)| {
        matches!(a, 'Ã' | 'Â' | 'Ø' | 'Ù' | 'Ú' | 'Û' | 'â' | 'à')
            && !b.is_alphabetic()
            && !b.is_ascii()
            && is_continuation(b)
    });
    misread || text.contains(|c: char| c == '\u{fffd}' || c.is_control())
}

/// Scripts without capitals never count.
fn is_one_case(text: &str) -> bool {
    let upper = text.chars().any(char::is_uppercase);
    let lower = text.chars().any(char::is_lowercase);
    upper != lower
}

fn starts_with_number_prefix(title: &str) -> bool {
    if title.starts_with(['#', '[']) {
        return true;
    }
    let rest = title.trim_start_matches(char::is_numeric);
    rest.len() < title.len() && {
        let rest = rest.trim_start();
        rest.starts_with(['.', ')', ':', '_']) || rest.starts_with("- ") || rest.starts_with("– ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(title: &str, author: &str, language: &str) -> BookMetadata {
        BookMetadata {
            title: title.into(),
            authors: vec![author.into()],
            tags: vec!["Fiction".into()],
            languages: vec![language.into()],
            ..BookMetadata::default()
        }
    }

    fn kinds(metadata: BookMetadata) -> Vec<FindingKind> {
        check_metadata(metadata)
            .into_iter()
            .map(|f| f.kind)
            .collect()
    }

    #[test]
    fn good_metadata_has_no_findings() {
        for metadata in [
            book("1984", "George Orwell", "en"),
            book("Catch-22", "Joseph Heller", "eng"),
            book("3 Idiots", "Émile Zola", "fr-FR"),
            book("Emma", "bell hooks jr. III", "en"),
            book("آگ کا دریا", "قرۃ العین حیدر", "ur"),
            book("পথের পাঁচালী", "বিভূতিভূষণ বন্দ্যোপাধ্যায়", "bn"),
            book("红楼梦", "曹雪芹", "zh"),
            book("Âme Ârdente", "Zoë Ù", "fr"),
        ] {
            assert_eq!(check_metadata(metadata), []);
        }
    }

    #[test]
    fn missing_everything() {
        use FindingKind::*;
        assert_eq!(
            kinds(BookMetadata::default()),
            [MissingTitle, MissingAuthor, MissingTags, MissingLanguage]
        );
        assert_eq!(
            kinds(book("Unknown", " unknown ", "und")),
            [MissingTitle, MissingAuthor, MissingLanguage]
        );
    }

    #[test]
    fn suspicious_values() {
        use FindingKind::*;
        for (metadata, expected) in [
            (book("some_file.epub", "A Bcd", "en"), SuspiciousTitle),
            (book("Dune 01 - Dune", "A Bcd", "en"), SuspiciousTitle),
            (book("02. Dune", "A Bcd", "en"), SuspiciousTitle),
            (book("THE BOOK", "A Bcd", "en"), SuspiciousTitle),
            (book("CafÃ© Noir", "A Bcd", "en"), SuspiciousTitle),
            (book("A Bcd", "A Bcd", "en"), SuspiciousTitle),
            (book("Dune", "Herbert, Frank", "en"), SuspiciousAuthor),
            (book("Dune", "FRANK HERBERT", "en"), SuspiciousAuthor),
            (book("Dune", "A Bcd and E Fgh", "en"), SuspiciousAuthor),
            (book("Dune", "A Bcd", "English"), SuspiciousLanguage),
            (
                book("آگ کا دریا", "قرۃ العین حیدر", "en"),
                SuspiciousLanguage,
            ),
        ] {
            assert_eq!(kinds(metadata.clone()), [expected], "{metadata:?}");
        }
    }

    #[test]
    fn series_and_tags() {
        use FindingKind::*;
        let mut metadata = book("Dune", "Frank Herbert", "en");
        metadata.series = Some("Dune".into());
        assert_eq!(kinds(metadata.clone()), [SuspiciousSeries]);
        metadata.series_index = Some(0.5);
        assert_eq!(kinds(metadata.clone()), []);
        metadata.tags = ["a", "A", "b", "c", "d", "e", "f"].map(String::from).into();
        assert_eq!(kinds(metadata), [SuspiciousTags, SuspiciousTags]);
    }
}
