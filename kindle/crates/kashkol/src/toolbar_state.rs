//! Where the book is as the reading toolbar tells it: the chapters either
//! side, the place along the bar and what is left.

use ui::reading::Toolbar;

use crate::counted::NotePages;

/// The position bar's length, in thousandths.
const WHOLE: u64 = 1000;
const MINUTE: u64 = 60;
const HOUR_MINUTES: u64 = 60;

/// Languages written from the right.
pub(crate) const RIGHT_TO_LEFT: [&str; 8] = ["ur", "urd", "ar", "ara", "fa", "fas", "he", "heb"];

/// Where the book is, as the toolbar shows it.
pub struct ToolbarState<'a> {
    pub language: &'a str,
    pub page: u32,
    pub pages: u32,
    /// Where each chapter starts, with its title, in order.
    pub chapters: &'a [(u32, String)],
    /// While only a chapter is laid out: whether there is one before and one
    /// after it. No page numbers are shown then.
    pub preparing: Option<(bool, bool)>,
    /// Whether this page has a bookmark; `None` if none can be kept.
    pub marked: Option<bool>,
    /// Seconds a page takes, once enough of the book has been timed.
    pub pace: Option<f64>,
    /// Fixed pages, which cannot be searched yet.
    pub fixed: bool,
    /// The pages that count neither as read nor as left to read.
    pub notes: &'a NotePages,
}

impl ToolbarState<'_> {
    pub(crate) fn chapter(&self) -> Option<usize> {
        self.chapters.iter().rposition(|c| c.0 <= self.page)
    }

    /// The start of the chapter before this one.
    pub fn previous(&self) -> Option<u32> {
        let start = self.chapters[self.chapter()?].0;
        self.chapters.iter().rev().map(|c| c.0).find(|&p| p < start)
    }

    /// The start of the chapter after this one.
    pub fn next(&self) -> Option<u32> {
        self.chapters.iter().map(|c| c.0).find(|&p| p > self.page)
    }

    /// The page at `permille` along the bar.
    pub fn page_at(&self, permille: u16) -> u32 {
        let last = u64::from(self.pages.saturating_sub(1));
        ((last * u64::from(permille).min(WHOLE) + WHOLE / 2) / WHOLE) as u32
    }

    pub(crate) fn permille(&self, page: u32) -> u16 {
        let last = u64::from(self.pages.saturating_sub(1).max(1));
        (u64::from(page) * WHOLE / last).min(WHOLE) as u16
    }

    pub(crate) fn shown(&self) -> Toolbar {
        let left = |pages: u32| {
            // In time where the pace is known, else in pages.
            if let Some(pace) = self.pace {
                return Some(time_words((f64::from(pages) * pace).round() as u64));
            }
            let s = if pages == 1 { "" } else { "s" };
            Some(format!("{pages} page{s}"))
        };
        let language = self.language.split(['-', '_']).next().unwrap_or_default();
        let rtl = RIGHT_TO_LEFT.contains(&language);
        if let Some((previous, next)) = self.preparing {
            return Toolbar {
                chapter: String::new(),
                rtl,
                previous,
                next,
                position: None,
                chapters: Vec::new(),
                page: None,
                percent: None,
                chapter_left: None,
                book_left: None,
            };
        }
        Toolbar {
            chapter: self
                .chapter()
                .map_or_else(String::new, |c| self.chapters[c].1.clone()),
            rtl,
            previous: self.previous().is_some(),
            next: self.next().is_some(),
            position: Some(self.permille(self.page)),
            chapters: self.chapters.iter().map(|c| self.permille(c.0)).collect(),
            page: Some((self.page + 1, self.pages)),
            percent: Some(self.notes.percent(self.page, self.pages)),
            chapter_left: left(
                self.next()
                    .unwrap_or(self.pages)
                    .saturating_sub(self.page + 1),
            ),
            book_left: left(self.notes.left(self.page, self.pages)),
        }
    }
}

/// A length of time, as short as the line under the page needs it.
pub(crate) fn time_words(seconds: u64) -> String {
    let minutes = seconds.div_ceil(MINUTE);
    match (minutes / HOUR_MINUTES, minutes % HOUR_MINUTES) {
        _ if seconds < MINUTE => "<1m".to_owned(),
        (0, minutes) => format!("{minutes}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_is_told_in_time_once_the_pace_is_known() {
        let chapters = [(0, "One".to_owned()), (10, "Two".to_owned())];
        let mut state = ToolbarState {
            language: "en",
            page: 4,
            pages: 100,
            chapters: &chapters,
            preparing: None,
            marked: None,
            pace: None,
            fixed: false,
            notes: &NotePages::default(),
        };
        assert_eq!(state.shown().chapter_left.as_deref(), Some("5 pages"));
        state.pace = Some(60.0);
        let shown = state.shown();
        assert_eq!(shown.chapter_left.as_deref(), Some("5m"));
        assert_eq!(shown.book_left.as_deref(), Some("1h 35m"));
    }

    #[test]
    fn the_chapters_either_side_and_places_on_the_bar() {
        let chapters = [
            (0, "One".to_owned()),
            (10, "Two".to_owned()),
            (20, "Three".to_owned()),
        ];
        let state = ToolbarState {
            language: "ur-PK",
            page: 14,
            pages: 101,
            chapters: &chapters,
            preparing: None,
            marked: None,
            pace: None,
            fixed: false,
            notes: &NotePages::default(),
        };
        assert_eq!((state.previous(), state.next()), (Some(0), Some(20)));
        assert_eq!(state.page_at(0), 0);
        assert_eq!(state.page_at(505), 51);
        assert_eq!(state.page_at(u16::MAX), 100);
        assert!(state.shown().rtl);
    }
}
