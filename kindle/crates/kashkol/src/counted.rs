//! Which pages of a book count as reading it. The notes at the end of a
//! chapter or of the book are looked up, not read through, so the percentage
//! and the time left can leave them out.

use std::ops::Range;

use kashkol_engine::Chapter;

/// Chapters of notes, as books call them in the three languages.
const NOTE_TITLES: [&str; 16] = [
    "notes",
    "endnotes",
    "end notes",
    "footnotes",
    "chapter notes",
    "notes and references",
    "notes and sources",
    "references",
    "টীকা",
    "পাদটীকা",
    "তথ্যসূত্র",
    "টীকা ও তথ্যসূত্র",
    "حواشی",
    "حوالہ جات",
    "حواشی و حوالہ جات",
    "حواشی و تعلیقات",
];

fn is_of_notes(title: &str) -> bool {
    let title = title
        .trim_matches(|c: char| !c.is_alphabetic())
        .to_lowercase();
    NOTE_TITLES.contains(&title.as_str())
}

/// The page, counted from 0, that a saved share of the book ends at: a record
/// holds the pages read, this one with them, over all pages.
pub fn page_of_share(share: f64, pages: u32) -> u32 {
    let read = (share * f64::from(pages)).round() as u32;
    read.clamp(1, pages.max(1)) - 1
}

/// The pages of notes, in order and apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotePages(Vec<Range<u32>>);

impl NotePages {
    /// Found by the titles in the table of contents. A first half with that
    /// title is no list of notes, unless it belongs to a chapter.
    pub fn of(contents: &[Chapter]) -> NotePages {
        let top = contents.iter().map(|c| c.depth).min().unwrap_or(0);
        let last = contents.last().map_or(0, |c| c.page);
        let mut notes: Vec<Range<u32>> = Vec::new();
        for (i, chapter) in contents.iter().enumerate() {
            let within = chapter.depth > top;
            let late = i > 0 && chapter.page >= last / 2;
            if !is_of_notes(&chapter.title) || !(within || late) {
                continue;
            }
            let end = contents[i + 1..]
                .iter()
                .find(|c| c.depth <= chapter.depth)
                .map_or(u32::MAX, |c| c.page);
            // Within a chapter they may begin below its last lines.
            let start = chapter.page + u32::from(within);
            let start = notes.last().map_or(start, |n| start.max(n.end));
            if start < end {
                notes.push(start..end);
            }
        }
        NotePages(notes)
    }

    /// How many of these pages are not notes.
    fn counted(&self, pages: Range<u32>) -> u32 {
        let notes: u32 = self
            .0
            .iter()
            .map(|n| {
                let end = n.end.min(pages.end);
                end.saturating_sub(n.start.max(pages.start))
            })
            .sum();
        pages.end.saturating_sub(pages.start) - notes
    }

    /// How much of a book of `pages` pages is read on `page`, counted from 0.
    pub fn share(&self, page: u32, pages: u32) -> f64 {
        match self.counted(0..pages) {
            0 => f64::from(page + 1) / f64::from(pages.max(1)),
            all => f64::from(self.counted(0..page + 1)) / f64::from(all),
        }
        .min(1.0)
    }

    pub fn percent(&self, page: u32, pages: u32) -> u8 {
        const WHOLE: u64 = 100;
        let (read, all) = match self.counted(0..pages) {
            0 => (page + 1, pages.max(1)),
            all => (self.counted(0..page + 1), all),
        };
        (u64::from(read) * WHOLE / u64::from(all)).min(WHOLE) as u8
    }

    /// The pages still to be read after `page`, up to `end`.
    pub fn left(&self, page: u32, end: u32) -> u32 {
        self.counted((page + 1).min(end)..end)
    }
}

#[cfg(test)]
mod tests {
    use std::iter;

    use super::*;

    fn contents(list: &[(u32, u32, &str)]) -> Vec<Chapter> {
        list.iter()
            .map(|&(depth, page, title)| Chapter {
                depth,
                page,
                title: title.into(),
                place: String::new(),
            })
            .collect()
    }

    #[test]
    fn a_saved_share_leads_back_to_its_page() {
        for pages in [1, 3, 10, 333, 4096] {
            for page in 0..pages {
                let share = f64::from(page + 1) / f64::from(pages);
                assert_eq!(page_of_share(share, pages), page);
            }
        }
        assert_eq!((page_of_share(0.0, 9), page_of_share(7.0, 9)), (0, 8));
        assert_eq!(page_of_share(0.5, 0), 0);
    }

    #[test]
    fn notes_at_the_end_do_not_count() {
        let book = contents(&[
            (1, 0, "One"),
            (1, 40, "Two"),
            (1, 80, "NOTES"),
            (1, 95, "Index"),
        ]);
        let notes = NotePages::of(&book);
        assert_eq!((notes.0.len(), &notes.0[0]), (1, &(80..95)));
        assert_eq!(notes.percent(79, 100), 94);
        assert_eq!(notes.percent(85, 100), 94, "among the notes");
        assert_eq!(notes.percent(99, 100), 100);
        assert_eq!(notes.left(39, 100), 45);
        assert_eq!(notes.left(99, 100), 0);
    }

    #[test]
    fn notes_of_each_chapter_and_in_three_languages_are_found() {
        let book = contents(&[
            (1, 0, "One"),
            (2, 18, "Notes"),
            (1, 20, "Two"),
            (2, 38, "টীকা"),
            (1, 40, "حواشی"),
        ]);
        assert_eq!(NotePages::of(&book).0, [19..20, 39..40, 40..u32::MAX]);
    }

    #[test]
    fn other_books_count_whole() {
        for list in [
            &[(1, 0, "Notes"), (1, 50, "The end")][..],
            &[(1, 0, "One"), (1, 50, "Notes from Underground")],
            &[],
        ] {
            let notes = NotePages::of(&contents(list));
            assert_eq!(notes, NotePages::default(), "{list:?}");
            assert_eq!(notes.percent(49, 100), 50);
        }
        // Nothing but notes is read like any other book.
        let only = NotePages(iter::once(0..u32::MAX).collect());
        assert_eq!(only.percent(49, 100), 50);
    }
}
