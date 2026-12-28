//! Finding books by title, author or series, in Latin, Bangla and Urdu
//! letters. Both sides are folded, so that spellings that look alike match.

use crate::catalogue::Book;

/// Lower case, without the marks readers leave out, and with one spelling for
/// letters that have several.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            // Latin accents written apart, Arabic vowel marks, joiners and
            // direction marks, Bangla nukta.
            '\u{300}'..='\u{36f}'
            | '\u{610}'..='\u{61a}'
            | '\u{64b}'..='\u{65f}'
            | '\u{670}'
            | '\u{6d6}'..='\u{6ed}'
            | '\u{640}'
            | '\u{9bc}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}' => {}
            // Bangla vowels written in two parts, and letters with a nukta.
            '\u{9be}' if out.ends_with('\u{9c7}') => {
                out.pop();
                out.push('\u{9cb}');
            }
            '\u{9d7}' if out.ends_with('\u{9c7}') => {
                out.pop();
                out.push('\u{9cc}');
            }
            '\u{9dc}' => out.push('\u{9a1}'),
            '\u{9dd}' => out.push('\u{9a2}'),
            '\u{9df}' => out.push('\u{9af}'),
            'ي' | 'ى' | 'ئ' => out.push('ی'),
            'ك' => out.push('ک'),
            'ه' | 'ۃ' | 'ة' | 'ۂ' => out.push('ہ'),
            'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
            'ؤ' => out.push('و'),
            '’' | '‘' => out.push('\''),
            c => out.extend(c.to_lowercase().map(plain)),
        }
    }
    out
}

/// A Latin letter without its accent.
fn plain(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'į' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ś' | 'š' => 's',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    }
}

/// The folded text of every book, made when the search opens and dropped with
/// it.
#[derive(Default)]
pub struct Index {
    texts: Vec<Box<str>>,
}

impl Index {
    pub fn new(books: &[Book]) -> Index {
        Index {
            texts: books
                .iter()
                .map(|b| fold(&format!("{}\n{}\n{}", b.title, b.authors, b.series)).into())
                .collect(),
        }
    }

    /// The books that have every word of `query`; those whose title begins with
    /// it first, otherwise in the books' order. Nothing for an empty query.
    pub fn find(&self, query: &str) -> Vec<u32> {
        let query = fold(query.trim());
        let words: Vec<&str> = query.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for (i, text) in self.texts.iter().enumerate() {
            if words.iter().all(|w| text.contains(w)) {
                if text.starts_with(&query) {
                    first.push(i as u32);
                } else {
                    rest.push(i as u32);
                }
            }
        }
        first.append(&mut rest);
        first
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_that_look_alike_are_found() {
        let book = |title: &str, authors: &str, series: &str| Book {
            title: title.into(),
            authors: authors.into(),
            series: series.into(),
            ..Book::default()
        };
        let index = Index::new(&[
            book("Émile and the Lamp", "A. Writer", "Night Lamps"),
            book("নদীর গল্প", "লেখক এক", ""),
            book("دریا کی کہانی", "مصنف", ""),
            book("The River", "Emile Other", ""),
        ]);
        assert_eq!(index.find("emile"), [0, 3]);
        assert_eq!(index.find("LAMPS writer"), [0]);
        assert_eq!(index.find("নদীর"), [1]);
        assert_eq!(index.find("গল্প লেখক"), [1]);
        // Arabic letters for Urdu ones, and vowel marks.
        assert_eq!(index.find("درِيا كی"), [2]);
        assert_eq!(index.find("river"), [3]);
        assert!(index.find("  ").is_empty());
        assert!(index.find("absent").is_empty());
    }
}
