//! The rules of the reading page: what the line under it says, how a turned
//! page is refreshed, which way a tap turns and when the battery is warned of.

use reading_data::{AppSettings, FullRefresh};
use ui::widgets::ReadingLine;

use crate::clock::clock_and_date;
use crate::device::refresh::Refresh;
use crate::statistics_words::time_left_words;

/// The charge, in percent, from which the battery is nearly empty; the
/// settings' switch says so.
const WARN_AT: u32 = 15;
/// Between full refreshes, for that choice of the settings.
const SELDOM: u32 = 12;
/// The part of the width, from the left, whose taps go back.
const BACK_PART: i32 = 3;

/// What is known of the page and the Kindle as the line is drawn.
pub(crate) struct LineFacts {
    pub(crate) now: i64,
    /// The battery's charge, if it is known.
    pub(crate) charge: Option<u32>,
    /// Seconds left in the chapter and in the book.
    pub(crate) left: Option<(u64, u64)>,
    /// How much of the book is read, in percent.
    pub(crate) percent: i64,
    pub(crate) inset: i32,
    /// Only a section of the book is laid out.
    pub(crate) section_only: bool,
    /// The way back from a link is shown at the left end.
    pub(crate) way_back: bool,
}

/// The line under the page, as the settings have it.
pub(crate) fn reading_line(settings: &AppSettings, facts: &LineFacts) -> ReadingLine {
    let percent = facts.percent;
    let left = facts.left;
    let mut line = ReadingLine {
        clock: settings
            .status_clock
            .then(|| clock_and_date(facts.now, settings).0),
        percent: settings.status_read_percent.then_some(percent),
        chapter: left
            .filter(|_| settings.status_chapter_left)
            .map(|(chapter, _)| time_left_words(chapter)),
        book: left
            .filter(|_| settings.status_book_left)
            .map(|(_, book)| time_left_words(book)),
        battery: facts.charge.and_then(|charge| {
            let low = settings.status_low_battery && charge <= settings.battery_shown_at;
            low.then(|| i64::from(charge))
        }),
        bar: settings.status_progress_bar.then_some(percent),
        inset: facts.inset,
    };
    // Of a section alone no share of the book is known.
    if facts.section_only {
        let told = settings.status_read_percent
            || settings.status_chapter_left
            || settings.status_book_left;
        line.percent = None;
        line.chapter = told.then(|| "…".to_owned());
        line.book = None;
        line.bar = None;
    }
    // The way back has the left end.
    if facts.way_back {
        line.clock = None;
        line.chapter = None;
        line.book = None;
        line.battery = None;
    }
    line
}

/// How the page just turned to is refreshed. `turns` counts the pages since the
/// last full refresh.
pub(crate) fn turn_refresh(settings: &AppSettings, turns: &mut u32, new_chapter: bool) -> Refresh {
    let every = match settings.full_refresh {
        FullRefresh::EveryPage => 1,
        FullRefresh::Every12Pages => SELDOM,
        FullRefresh::ChapterOnly => u32::MAX,
    };
    if turns.is_multiple_of(every) || (new_chapter && settings.refresh_at_chapter) {
        *turns = 0;
        Refresh::Full
    } else {
        Refresh::Page
    }
}

/// The left third goes back, the rest on, in every language; a book of fixed
/// pages may be told to run from the right.
pub(crate) fn tap_turns_forward(x: i32, width: i32, rtl: bool) -> bool {
    if rtl {
        x < width - width / BACK_PART
    } else {
        x >= width / BACK_PART
    }
}

/// Whether the battery, given as its charge and whether it is charging, is
/// nearly empty.
pub(crate) fn nearly_empty(battery: Option<(u32, bool)>) -> bool {
    matches!(battery, Some((percent, false)) if percent <= WARN_AT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> LineFacts {
        LineFacts {
            now: 0,
            charge: Some(30),
            left: Some((60, 3600)),
            percent: 40,
            inset: 10,
            section_only: false,
            way_back: false,
        }
    }

    fn all_shown() -> AppSettings {
        let mut settings = AppSettings::default();
        settings.status_clock = true;
        settings.status_read_percent = true;
        settings.status_chapter_left = true;
        settings.status_book_left = true;
        settings.status_low_battery = true;
        settings.status_progress_bar = true;
        settings.battery_shown_at = 30;
        settings
    }

    #[test]
    fn the_line_says_what_the_settings_and_the_page_allow() {
        let settings = all_shown();
        let line = reading_line(&settings, &facts());
        assert_eq!((line.percent, line.bar), (Some(40), Some(40)));
        assert_eq!(line.chapter.as_deref(), Some("1m"));
        assert_eq!(line.book.as_deref(), Some("1h"));
        assert_eq!(line.battery, Some(30));

        let part = LineFacts {
            section_only: true,
            ..facts()
        };
        let line = reading_line(&settings, &part);
        assert_eq!((line.percent, line.book, line.bar), (None, None, None));
        assert_eq!(line.chapter.as_deref(), Some("…"));

        let back = LineFacts {
            way_back: true,
            ..facts()
        };
        let line = reading_line(&settings, &back);
        assert_eq!((line.clock, line.chapter, line.battery), (None, None, None));
        assert_eq!(line.percent, Some(40));
    }

    #[test]
    fn a_full_refresh_comes_as_often_as_chosen() {
        let mut settings = AppSettings::default();
        settings.full_refresh = FullRefresh::Every12Pages;
        settings.refresh_at_chapter = true;
        let mut turns = 11;
        assert_eq!(turn_refresh(&settings, &mut turns, false), Refresh::Page);
        turns = 12;
        assert_eq!(turn_refresh(&settings, &mut turns, false), Refresh::Full);
        assert_eq!(turns, 0);
        turns = 5;
        assert_eq!(turn_refresh(&settings, &mut turns, true), Refresh::Full);
        settings.full_refresh = FullRefresh::ChapterOnly;
        settings.refresh_at_chapter = false;
        turns = 500;
        assert_eq!(turn_refresh(&settings, &mut turns, true), Refresh::Page);
    }

    #[test]
    fn a_tap_on_the_left_third_goes_back_unless_the_book_runs_from_the_right() {
        assert!(!tap_turns_forward(99, 300, false));
        assert!(tap_turns_forward(100, 300, false));
        assert!(tap_turns_forward(199, 300, true));
        assert!(!tap_turns_forward(200, 300, true));
    }

    #[test]
    fn a_battery_is_nearly_empty_unless_charging() {
        assert!(nearly_empty(Some((15, false))));
        assert!(!nearly_empty(Some((16, false))));
        assert!(!nearly_empty(Some((15, true))));
        assert!(!nearly_empty(None));
    }
}
