//! Dictionary entries and articles as the interface's formatted text.

use crate::source::Meanings;
use kashkol_services::lookup::{Article as DictionaryArticle, How, Kind};
use kashkol_services::wiki::{Article, Block};
use ui::rich::{BOLD, ITALIC, LARGE_URDU, Paragraph, Run, Sort};

pub(crate) fn line(sort: Sort, text: &str, style: u8) -> Paragraph {
    Paragraph {
        sort,
        runs: vec![Run {
            text: text.to_owned(),
            style,
        }],
    }
}

/// Marks each run as the card's, for the size of its Urdu.
pub(crate) fn on_card(mut paragraphs: Vec<Paragraph>) -> Vec<Paragraph> {
    for run in paragraphs.iter_mut().flat_map(|p| &mut p.runs) {
        run.style |= LARGE_URDU;
    }
    paragraphs
}

/// A letter that does not tell one spelling from another: a mark of vowels, of
/// stress or of where a word may be broken.
fn is_mark(c: char) -> bool {
    matches!(
        c,
        // Arabic vowel and Quranic marks, and the line that stretches a word.
        '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{6d6}'..='\u{6ed}' | '\u{640}'
        // Latin accents, stress marks and dots, hyphens and joiners.
        | '\u{300}'..='\u{36f}' | '\u{2b9}'..='\u{2cc}' | '\u{b7}' | '\u{2027}' | '-' | '\u{ad}'
        | '\u{2010}' | '\u{2011}' | '\u{200c}' | '\u{200d}'
    )
}

fn spelling(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .filter(|&c| !is_mark(c))
        .flat_map(char::to_lowercase)
}

/// Whether the entry's own text starts with its headword, as a whole word.
fn begins_with_headword(entry: &DictionaryArticle) -> bool {
    let Some(first) = entry.blocks.first() else {
        return false;
    };
    let text: String = first.spans.iter().map(|s| s.text.as_str()).collect();
    let mut text = spelling(text.trim_start());
    spelling(&entry.headword).all(|c| text.next() == Some(c))
        && !text.next().is_some_and(char::is_alphabetic)
}

/// The entry, under its headword if it does not begin with it, and the word it
/// was found from if not itself.
pub(crate) fn entry(entry: &DictionaryArticle, meanings: &Meanings, word: &str) -> Vec<Paragraph> {
    let heading = (!begins_with_headword(entry)).then(|| line(Sort::Heading, &entry.headword, 0));
    let mut all: Vec<Paragraph> = heading.into_iter().collect();
    all.extend(entry.blocks.iter().map(|block| {
        let depth = block.depth.saturating_sub(1);
        let sort = match block.kind {
            Kind::Paragraph => Sort::Text,
            Kind::Item {
                number: Some(number),
            } => Sort::Numbered { number, depth },
            Kind::Item { number: None } => Sort::Bullet { depth },
        };
        let runs = block
            .spans
            .iter()
            .map(|span| Run {
                text: span.text.clone(),
                style: (u8::from(span.bold) * BOLD) | (u8::from(span.italic) * ITALIC),
            })
            .collect();
        Paragraph { sort, runs }
    }));
    if matches!(meanings.how, How::BaseForm(_)) {
        let note = format!("Base form of {word}");
        all.push(line(Sort::Text, &note, ITALIC));
    }
    all
}

pub(crate) fn article(article: &Article) -> Vec<Paragraph> {
    article
        .blocks
        .iter()
        .map(|block| match block {
            Block::Heading { text, .. } => line(Sort::Heading, text, BOLD),
            Block::Paragraph(text) => line(Sort::Text, text, 0),
            Block::Item {
                depth,
                number,
                text,
            } => {
                let depth = depth.saturating_sub(1);
                let sort = match number {
                    Some(number) => Sort::Numbered {
                        number: *number,
                        depth,
                    },
                    None => Sort::Bullet { depth },
                };
                line(sort, text, 0)
            }
            Block::Table => line(Sort::Text, "A table is not shown.", ITALIC),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kashkol_services::lookup::{Block as Part, Span};

    fn entry_of(headword: &str, text: &str) -> Vec<Sort> {
        let span = Span {
            text: text.into(),
            bold: true,
            italic: false,
            script: kashkol_services::lookup::Script::Latin,
            lang: None,
        };
        let article = DictionaryArticle {
            headword: headword.into(),
            dictionary: "Made Up".into(),
            blocks: vec![Part {
                kind: Kind::Paragraph,
                depth: 0,
                rtl: false,
                spans: vec![span],
            }],
        };
        let meanings = Meanings {
            entries: Vec::new(),
            how: How::Direct,
        };
        entry(&article, &meanings, headword)
            .iter()
            .map(|p| p.sort)
            .collect()
    }

    #[test]
    fn the_word_is_not_written_twice() {
        for (headword, text) in [
            ("lantern", "Lantern (noun) a light"),
            ("lantern", "lan\u{b7}tern a light"),
            ("record", "re\u{2c8}cord, a disc"),
            ("well-known", "wellknown"),
            ("کتاب", "کِتَاب (kitāb)"),
            ("راہ آہَن", "راہ آہن (rāh āhan)"),
            ("বই", "বই (bôi)"),
        ] {
            assert_eq!(entry_of(headword, text), [Sort::Text], "{headword}");
        }
    }

    #[test]
    fn an_entry_that_does_not_name_its_word_gets_it() {
        for (headword, text) in [
            ("lantern", "A light in a case"),
            ("car", "carpet: a floor cover"),
            ("বই", "বউ (bou)"),
        ] {
            assert_eq!(
                entry_of(headword, text),
                [Sort::Heading, Sort::Text],
                "{headword}"
            );
        }
    }
}
