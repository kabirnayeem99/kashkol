//! Dictionary entries and articles as the interface's formatted text.

use crate::source::Meanings;
use kashkol_services::lookup::{Article as DictionaryArticle, How, Kind};
use kashkol_services::wiki::{Article, Block};
use ui::rich::{BOLD, ITALIC, Paragraph, Run, Sort};

pub(crate) fn line(sort: Sort, text: &str, style: u8) -> Paragraph {
    Paragraph {
        sort,
        runs: vec![Run {
            text: text.to_owned(),
            style,
        }],
    }
}

/// The headword, the entry, and the word it was found from if not itself.
pub(crate) fn entry(entry: &DictionaryArticle, meanings: &Meanings, word: &str) -> Vec<Paragraph> {
    let mut all = vec![line(Sort::Heading, &entry.headword, 0)];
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
