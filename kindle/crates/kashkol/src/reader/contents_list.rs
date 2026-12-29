//! What the contents and bookmarks lists show: the chapter being read, the row
//! a list starts at and a bookmark taken away.

use kashkol_engine::Chapter;
use reading_data::ReadingRecord;

use crate::reader::bookmarks::{self, Bookmark};

/// How deep chapters inside chapters are told apart.
const DEEPEST: u32 = 5;
/// The chapters kept in sight above the one being read.
const ABOVE: usize = 2;

/// The entry being read on `page`: the last to start on it or before.
pub(crate) fn current(chapters: &[Chapter], page: u32) -> Option<usize> {
    // The list need not be in the order of the pages.
    let begun = chapters.iter().enumerate().filter(|(_, c)| c.page <= page);
    begun.max_by_key(|(_, c)| c.page).map(|(i, _)| i)
}

/// The first row of the contents, when `fit` rows are seen at once.
pub(crate) fn first_shown(current: Option<usize>, fit: usize) -> usize {
    match current {
        Some(c) if c >= fit => c - ABOVE.min(c),
        _ => 0,
    }
}

/// How many chapters a chapter of this depth lies inside, as far as it shows.
pub(crate) fn nesting(depth: u32) -> u32 {
    depth.clamp(1, DEEPEST) - 1
}

/// Takes a bookmark away, and says which are left.
pub(crate) fn remove_bookmark(record: &mut ReadingRecord, bookmark: &Bookmark) -> Vec<Bookmark> {
    bookmarks::remove(record, &bookmark.id);
    bookmarks::all(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(page: u32) -> Chapter {
        Chapter {
            title: String::new(),
            page,
            depth: 1,
            place: String::new(),
        }
    }

    #[test]
    fn the_chapter_being_read_is_the_last_begun() {
        let chapters = [chapter(2), chapter(5), chapter(5), chapter(9)];
        assert_eq!(current(&chapters, 1), None);
        assert_eq!(current(&chapters, 5), Some(2));
        assert_eq!(current(&chapters, 40), Some(3));
        let astray = [chapter(10), chapter(3)];
        assert_eq!(current(&astray, 12), Some(0));
        assert_eq!(current(&astray, 5), Some(1));
    }

    #[test]
    fn a_chapter_far_down_is_shown_with_those_before_it() {
        assert_eq!(first_shown(None, 10), 0);
        assert_eq!(first_shown(Some(9), 10), 0);
        assert_eq!(first_shown(Some(10), 10), 8);
        assert_eq!(first_shown(Some(1), 1), 0);
    }

    #[test]
    fn nesting_stops_at_the_deepest() {
        assert_eq!(
            (nesting(0), nesting(1), nesting(3), nesting(9)),
            (0, 0, 2, 4)
        );
    }
}
