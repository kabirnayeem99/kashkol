//! A made-up book for tests: pages of lines of five-letter words. A place is
//! `page.line.word`.

use kashkol_engine::Selection;

use crate::canvas::Rect;
use crate::reader::page_text::PageText;

pub const WORD: i32 = 100;
pub const LINE: i32 = 60;
pub const WORDS: i32 = 5;
pub const LINES: i32 = 4;

pub struct Made {
    /// Lines run from right to left.
    pub urdu: bool,
}

pub fn place(page: u32, line: i32, word: i32) -> String {
    format!("{page}.{line}.{word}")
}

/// The number of a word in the whole book
fn number(place: &str) -> Option<i32> {
    let mut parts = place.split('.').map(|p| p.parse::<i32>().ok());
    let (page, line, word) = (parts.next()??, parts.next()??, parts.next()??);
    Some((page * LINES + line) * WORDS + word)
}

impl Made {
    /// The middle of a word on its page
    pub fn point(&self, line: i32, word: i32) -> (i32, i32) {
        let across = if self.urdu { WORDS - 1 - word } else { word };
        (across * WORD + WORD / 2, line * LINE + LINE / 2)
    }

    fn at(&self, page: u32, (x, y): (i32, i32)) -> Option<i32> {
        if x < 0 || y < 0 || x >= WORDS * WORD || y >= LINES * LINE {
            return None;
        }
        let word = x / WORD;
        let word = if self.urdu { WORDS - 1 - word } else { word };
        Some((i32::try_from(page).ok()? * LINES + y / LINE) * WORDS + word)
    }

    fn name(&self, number: i32) -> String {
        let page = number / (WORDS * LINES);
        let rest = number % (WORDS * LINES);
        place(page as u32, rest / WORDS, rest % WORDS)
    }
}

impl PageText for Made {
    fn select(&self, page: u32, from: (i32, i32), to: (i32, i32)) -> Option<Selection> {
        let (a, b) = (self.at(page, from)?, self.at(page, to)?);
        let (first, last) = (a.min(b), a.max(b));
        let word = if self.urdu { "لفظ" } else { "word" };
        Some(Selection {
            start: self.name(first),
            end: self.name(last),
            text: vec![word; (last - first + 1) as usize].join(" "),
        })
    }

    fn boxes(&self, page: u32, start: &str, end: &str) -> Vec<Rect> {
        let (Some(first), Some(last)) = (number(start), number(end)) else {
            return Vec::new();
        };
        let base = i32::try_from(page).unwrap_or(0) * LINES * WORDS;
        (0..LINES)
            .filter_map(|line| {
                let from = first.max(base + line * WORDS);
                let to = last.min(base + line * WORDS + WORDS - 1);
                (from <= to).then(|| {
                    let count = to - from + 1;
                    let across = if self.urdu {
                        WORDS - 1 - (to % WORDS)
                    } else {
                        from % WORDS
                    };
                    Rect::new(across * WORD, line * LINE, count * WORD, LINE)
                })
            })
            .collect()
    }

    fn page_of_place(&self, place: &str) -> Option<u32> {
        u32::try_from(number(place)? / (WORDS * LINES)).ok()
    }
}
