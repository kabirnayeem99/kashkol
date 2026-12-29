//! Page and word counts.
//!
//! Pages are counted like calibre's "Count Pages" plugin by Grant Drake (GPL v3) does
//! by default: its "Paragraphs (APNX accurate)" algorithm, ported from
//! `_get_page_count_accurate` in `statistics.py`.

use std::path::PathBuf;

use icu_segmenter::options::WordBreakInvariantOptions;
use icu_segmenter::WordSegmenter;
use serde::{Deserialize, Serialize};

use crate::book::EpubPackage;
use crate::error::Result;
use crate::text::{body_strings, body_text};

const CHARACTERS_PER_LINE: usize = 70;
const LINES_PER_PAGE: usize = 31;
const CHARACTERS_PER_PAGE: usize = 2400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageAndWordCount {
    pub pages: u64,
    pub words: u64,
}

pub fn count_pages_and_words(path: PathBuf) -> Result<PageAndWordCount> {
    let mut book = EpubPackage::open(&path)?;
    let (main, extra): (Vec<_>, Vec<_>) = book.opf.spine.iter().partition(|s| s.linear);
    let names: Vec<String> = main
        .into_iter()
        .chain(extra)
        .filter_map(|s| book.opf.item(&s.idref)?.name.clone())
        .filter_map(|name| book.find_similar(&name).map(str::to_owned))
        .collect();

    let mut sources = Vec::new();
    for name in names {
        sources.push(book.text(&name)?);
    }
    let html: Vec<&str> = sources.iter().map(|s| s.text.as_str()).collect();
    Ok(PageAndWordCount {
        pages: count_pages(&html),
        words: html
            .iter()
            .map(|source| count_words(&body_text(source)))
            .sum(),
    })
}

fn count_pages(files: &[&str]) -> u64 {
    let html = files.join(" ");
    let paragraphs = count_lines(&html) / LINES_PER_PAGE;
    let mut by_length = html.chars().count() / CHARACTERS_PER_PAGE + 1;
    if by_length > paragraphs {
        let texts = files.iter().map(|f| body_strings(f).join(" "));
        let text = texts.collect::<Vec<_>>().join(" ");
        by_length = text.chars().count() / CHARACTERS_PER_PAGE + 1;
    }
    paragraphs.max(by_length) as u64
}

fn count_lines(html: &str) -> usize {
    let occurrences = |tag: &str| html.matches(tag).count();
    let paragraph = if occurrences("<p") > occurrences("<div") {
        'p'
    } else {
        'd'
    };
    let mut lines = 0;
    let mut length = 0;
    let mut in_paragraph = false;
    let mut in_tag = false;
    let mut at_tag_name = false;
    let mut closing = false;
    for c in html.chars() {
        if at_tag_name {
            if c == '/' {
                closing = true;
                continue;
            }
            if c.eq_ignore_ascii_case(&paragraph) {
                in_paragraph = !closing;
                lines += usize::from(!closing);
            }
            at_tag_name = false;
            closing = false;
            continue;
        }
        match c {
            '<' => {
                in_tag = true;
                at_tag_name = true;
            }
            '>' => in_tag = false,
            _ if in_paragraph && !in_tag => {
                length += 1;
                if length == CHARACTERS_PER_LINE {
                    lines += 1;
                    length = 0;
                }
            }
            _ => {}
        }
    }
    lines
}

fn count_words(text: &str) -> u64 {
    let segmenter = WordSegmenter::new_dictionary(WordBreakInvariantOptions::default());
    let mut words = 0;
    let mut start = 0;
    let mut last_word_end = None;
    for end in segmenter.segment_str(text) {
        if text[start..end].contains(char::is_alphanumeric) {
            let gap = last_word_end.map(|last: usize| &text[last..start]);
            if !matches!(gap, Some("-" | "\u{2010}")) {
                words += 1;
            }
            last_word_end = Some(end);
        }
        start = end;
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_many_scripts() {
        for (text, expected) in [
            ("", 0),
            ("Hello, world! It's 3.5 — isn't it?", 6),
            ("a well-known mother-in-law", 3),
            ("یہ ایک اردو جملہ ہے۔", 5),
            ("وہ کتاب\u{200c}خانہ گیا، اور بِسْمِ پڑھا؟", 6),
            ("هذا كتابٌ جديد.", 3),
            ("আমি বই পড়ি।", 3),
            ("我喜欢读书。", 3),
            ("私は学生です。", 4),
            ("한국어 문장입니다.", 2),
        ] {
            assert_eq!(count_words(text), expected, "{text}");
        }
    }

    #[test]
    fn pages_by_paragraphs() {
        let paragraph = format!("<p>{}</p>", "x".repeat(69));
        let html = paragraph.repeat(70);
        assert_eq!(count_lines(&html), 70 + 69);
        assert_eq!(count_pages(&[&html]), 4);
    }

    #[test]
    fn pages_by_length() {
        let html = format!("<body>{}</body>", "x".repeat(4800));
        assert_eq!(count_pages(&[&html]), 3);
        assert_eq!(count_pages(&[]), 1);
    }
}
