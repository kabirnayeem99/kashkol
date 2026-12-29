//! What the library says of a book: its number in its series, the line of who
//! wrote it and how far it is read.

use reading_data::Progress;

use crate::catalogue::{Book, ReadingStatus, authors_line};
use crate::view::counted;

/// A series number is told to two places.
const PLACES: f32 = 100.0;
/// The pages that give the shortest bar and the longest.
const SHORTEST_BOOK: u32 = 50;
const LONGEST_BOOK: u32 = 1000;
/// The bar of a book of unknown length is half way.
const UNKNOWN_LENGTH: i32 = Progress::FULL.0 as i32 / 2;

/// "#1", "#1.5", "#12": the book's number in its series.
pub(crate) fn series_number(book: &Book) -> Option<String> {
    let index = (book.series_index * PLACES).round() / PLACES;
    (!book.series.is_empty() && index > 0.0).then(|| format!("#{index}"))
}

/// The authors, and after them the series where numbers are asked for.
pub(crate) fn byline(book: &Book, numbered: bool) -> String {
    let authors = authors_line(&book.authors);
    if !numbered || book.series.is_empty() {
        return authors;
    }
    let mut series = book.series.to_string();
    if let Some(number) = series_number(book) {
        series = format!("{series} {number}");
    }
    if authors.is_empty() {
        series
    } else {
        format!("{authors} · {series}")
    }
}

/// What is under a book's words: how long it is and how far.
pub(crate) struct Foot {
    pub(crate) words: String,
    /// A tick stands before the words of a finished book.
    pub(crate) ticked: bool,
    /// The bar's length, from the shortest to the longest, and how much of it
    /// is read, both in thousandths.
    pub(crate) bar: Option<(i32, i32)>,
}

pub(crate) fn foot(book: &Book) -> Foot {
    let pages = (book.pages > 0).then(|| counted(book.pages as usize, "page"));
    let percent = format!("{}%", book.progress.percent_begun());
    match book.status {
        ReadingStatus::Unread => Foot {
            words: pages.unwrap_or_default(),
            ticked: false,
            bar: None,
        },
        ReadingStatus::Finished => Foot {
            words: "Finished".to_owned(),
            ticked: true,
            bar: None,
        },
        ReadingStatus::Reading | ReadingStatus::SetAside => {
            let length = match book.pages {
                0 => UNKNOWN_LENGTH,
                n => {
                    let over = n.clamp(SHORTEST_BOOK, LONGEST_BOOK) - SHORTEST_BOOK;
                    over as i32 * i32::from(Progress::FULL.0)
                        / (LONGEST_BOOK - SHORTEST_BOOK) as i32
                }
            };
            Foot {
                words: match pages {
                    Some(pages) => format!("{percent} of {pages}"),
                    None => percent,
                },
                ticked: false,
                bar: Some((length, i32::from(book.progress.min(Progress::FULL).0))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Book {
        Book {
            authors: "A Writer".into(),
            series: "Made Up".into(),
            series_index: 1.5,
            ..Book::default()
        }
    }

    #[test]
    fn the_series_follows_the_authors_where_numbers_are_asked_for() {
        assert_eq!(byline(&book(), false), "A Writer");
        assert_eq!(byline(&book(), true), "A Writer · Made Up #1.5");
        let nameless = Book {
            authors: "".into(),
            series_index: 0.0,
            ..book()
        };
        assert_eq!(byline(&nameless, true), "Made Up");
    }

    #[test]
    fn the_foot_says_how_long_the_book_is_and_how_far() {
        let mut book = book();
        assert_eq!(foot(&book).words, "");
        book.pages = 1000;
        book.status = ReadingStatus::Reading;
        book.progress = Progress(455);
        let reading = foot(&book);
        assert_eq!(reading.words, "45% of 1000 pages");
        assert_eq!(reading.bar, Some((1000, 455)));
        book.status = ReadingStatus::Finished;
        assert!(foot(&book).ticked);
    }
}
