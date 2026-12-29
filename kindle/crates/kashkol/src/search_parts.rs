//! A search inside the open book, run a part at a time so that a touch is soon
//! answered, and what its results say. Also the searches kept from before.

use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use kashkol_engine::{Document, Match};
use reading_data::{Searches, forget_searches, keep_search, searches};

/// No more results than this are asked for.
pub(crate) const MOST: u32 = 1000;
/// As long as one part of a long search should take.
const PART: Duration = Duration::from_millis(150);
/// The pages of the first part, and of the largest.
pub(crate) const FIRST_PART: u32 = 4;
const LARGEST_PART: u32 = 512;
/// A part is at most this many times the one before it.
const GROWTH: u32 = 4;

/// The pages of the next part, after one of `part` pages that `took` this
/// long, which is not nothing: as many as take the time of a part.
pub(crate) fn next_part(part: u32, took: Duration) -> u32 {
    let fits = u128::from(part) * PART.as_micros() / took.as_micros();
    let most = part.saturating_mul(GROWTH).min(LARGEST_PART);
    u32::try_from(fits).unwrap_or(most).clamp(1, most)
}

/// How far a search has come.
pub(crate) struct Progress {
    /// The first page not yet searched.
    next: u32,
    part: u32,
}

impl Default for Progress {
    fn default() -> Progress {
        Progress {
            next: 0,
            part: FIRST_PART,
        }
    }
}

impl Progress {
    /// Searches the next part of the book for `query`, adding what is found
    /// to `matches` and, with the first part, where each chapter starts to
    /// `chapters`. True when there is nothing more to search.
    pub(crate) fn search(
        &mut self,
        document: &Document,
        query: &str,
        matches: &mut Vec<Match>,
        chapters: &mut Vec<(u32, String)>,
    ) -> bool {
        if self.next == 0 {
            let contents = document.contents().unwrap_or_default();
            *chapters = contents.into_iter().map(|c| (c.page, c.title)).collect();
        }
        let pages = document.page_count().unwrap_or(0);
        let wanted = MOST.saturating_sub(matches.len() as u32);
        let to = self.next.saturating_add(self.part).min(pages);
        let start = Instant::now();
        let found = document.search_pages(query, wanted, self.next..to);
        let took = start.elapsed().max(Duration::from_millis(1));
        let failed = found.is_err();
        matches.extend(found.unwrap_or_default());
        self.next = to;
        self.part = next_part(self.part, took);
        failed || to >= pages || matches.len() >= MOST as usize
    }
}

/// The page a result is on in the book as now laid out.
pub(crate) fn page_of(document: &Document, found: &Match) -> u32 {
    document.page_of_place(&found.start).unwrap_or(found.page)
}

/// What is said above the results.
pub(crate) fn count_words(searching: bool, found: usize) -> String {
    match (searching, found) {
        (true, 0) => "Searching…".to_owned(),
        (true, n) => format!("Searching… {n} so far"),
        (false, 0) => "No results.".to_owned(),
        (false, 1) => "1 result".to_owned(),
        (false, n) if n >= MOST as usize => format!("The first {n} results"),
        (false, n) => format!("{n} results"),
    }
}

/// A result's words, and which of them were searched for.
pub(crate) fn excerpt(found: &Match) -> (String, Range<usize>) {
    let mut text = String::new();
    if !found.before.trim().is_empty() {
        text.push('…');
        text.push_str(found.before.trim_start());
    }
    let start = text.len();
    text.push_str(&found.text);
    let end = text.len();
    if !found.after.trim().is_empty() {
        text.push_str(found.after.trim_end());
        text.push('…');
    }
    (text, start..end)
}

/// Where a result on `page` is: its chapter, if it has a title, and the page.
pub(crate) fn place_words(chapters: &[(u32, String)], page: u32) -> String {
    match chapters.iter().rev().find(|c| c.0 <= page) {
        // The mark keeps the line's order when the title is Urdu.
        Some((_, title)) if !title.is_empty() => {
            format!("\u{200e}{title}\u{200e} · page {}", page + 1)
        }
        _ => format!("page {}", page + 1),
    }
}

/// The searches kept from before; none without a folder for them.
pub(crate) struct History {
    data: Option<PathBuf>,
    which: Searches,
}

impl History {
    pub(crate) fn new(data: Option<PathBuf>, which: Searches) -> History {
        History { data, which }
    }

    /// The latest first.
    pub(crate) fn list(&self) -> Vec<String> {
        let data = self.data.as_deref();
        data.map_or_else(Vec::new, |d| searches(d, self.which))
    }

    pub(crate) fn keep(&self, search: &str) {
        if let Some(data) = &self.data {
            // Lost searches are no harm, and nothing of them goes to the log.
            let _ = keep_search(data, self.which, search);
        }
    }

    pub(crate) fn forget(&self) {
        if let Some(data) = &self.data {
            let _ = forget_searches(data, self.which);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_and_the_place_of_a_result_are_said() {
        assert_eq!(count_words(true, 0), "Searching…");
        assert_eq!(count_words(false, 1), "1 result");
        assert_eq!(count_words(false, MOST as usize), "The first 1000 results");
        let chapters = [(2, "A Made-up Chapter".to_owned()), (9, String::new())];
        assert_eq!(place_words(&chapters, 0), "page 1");
        assert_eq!(
            place_words(&chapters, 4),
            "\u{200e}A Made-up Chapter\u{200e} · page 5"
        );
        assert_eq!(place_words(&chapters, 11), "page 12");
    }

    #[test]
    fn the_searched_words_are_marked_in_their_surroundings() {
        let found = Match {
            start: String::new(),
            end: String::new(),
            page: 0,
            before: " the ".into(),
            text: "lantern".into(),
            after: " was lit ".into(),
        };
        let (text, strong) = excerpt(&found);
        assert_eq!(text, "…the lantern was lit…");
        assert_eq!(&text[strong], "lantern");
    }

    #[test]
    fn without_a_folder_no_search_is_kept() {
        let history = History::new(None, Searches::Books);
        history.keep("lantern");
        assert!(history.list().is_empty());
    }

    #[test]
    fn a_part_follows_the_time_the_last_one_took() {
        assert_eq!(next_part(8, PART), 8);
        assert_eq!(next_part(8, PART * 2), 4);
        assert_eq!(next_part(8, PART * 100), 1);
        assert_eq!(next_part(8, Duration::from_millis(1)), 8 * GROWTH);
        assert_eq!(
            next_part(LARGEST_PART, Duration::from_millis(1)),
            LARGEST_PART
        );
    }
}
