//! What the statistics show and how it is got: the figures of each view from
//! the statistics thread, and the covers beside the book rows.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use crate::cover_cache::{CachedCover, CoverCache};
use crate::decorations;
use crate::layout::ScreenMetrics;
use crate::screens::Shared;
use crate::screens::settings::now;
use crate::statistics::{self, BookPage, BookRow, Books, Calendar, Day, Overview, Times};
use kashkol_services::stats::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Overview,
    Time,
    Books,
    /// So many months back.
    Calendar(u32),
    Day(Date),
    Book(i64),
}

impl View {
    /// Whether the figures shown may stay until those of `next` are there: a
    /// month keeps its place until the next one comes.
    pub fn keeps_figures(self, next: View) -> bool {
        matches!((self, next), (View::Calendar(_), View::Calendar(_)))
    }
}

#[derive(Clone)]
pub enum Figures {
    Overview(Overview),
    Time(Times),
    Books(Books),
    Calendar(Calendar),
    Day(Day),
    Book(Option<Box<BookPage>>),
    /// The database cannot be read.
    Failed,
}

/// What the statistics thread found for a view.
pub struct Found(pub View, pub Cell<Option<Figures>>);

/// Has the figures for `view` worked out and posted.
pub fn ask(view: View, shared: &Shared) {
    let post = shared.post.clone();
    let Some(workers) = &shared.workers else {
        post.send(Found(view, Cell::new(Some(Figures::Failed))));
        return;
    };
    let now = now();
    // The answer comes by the post, so the task itself is not needed.
    drop(workers.statistics.run(move |recording, _| {
        let s = &recording.statistics;
        let found = match view {
            View::Overview => statistics::overview(s, now).map(Figures::Overview),
            View::Time => statistics::times(s, now).map(Figures::Time),
            View::Books => statistics::books(s, now).map(Figures::Books),
            View::Calendar(back) => statistics::calendar(s, now, back).map(Figures::Calendar),
            View::Day(date) => statistics::day(s, date).map(Figures::Day),
            View::Book(id) => statistics::book(s, id, now).map(|b| Figures::Book(b.map(Box::new))),
        };
        recording.statistics.release();
        let found = found.unwrap_or(Figures::Failed);
        post.send(Found(view, Cell::new(Some(found))));
    }));
}

/// The covers of `books` among those kept, and the rows of those that still
/// have to be looked into. A book without a cover has a pattern.
pub fn kept_covers(
    books: &[BookRow],
    size: (usize, usize),
    covers: &mut CoverCache,
    metrics: &ScreenMetrics,
    (data, cache): (Option<&Path>, Option<&Path>),
) -> (Vec<Vec<u8>>, Vec<(usize, PathBuf)>) {
    let mut unread = Vec::new();
    let found = (books.iter().enumerate())
        .map(|(row, book)| {
            let path = data.and_then(|data| reading_data::book_of_fingerprint(data, &book.md5));
            let kept = path.as_ref().map_or(CachedCover::NoCover, |path| {
                covers.cached_cover(path, metrics, size)
            });
            match kept {
                CachedCover::Cover(pixels) => pixels,
                CachedCover::NoCover => decorations::title_cover_art(cache, &book.title, size),
                CachedCover::Unknown => {
                    unread.extend(path.map(|path| (row, path)));
                    Vec::new()
                }
            }
        })
        .collect();
    (found, unread)
}

/// Reads the cover of the book at `path`, or draws its pattern.
pub fn read_cover(
    path: &Path,
    book: Option<&BookRow>,
    size: (usize, usize),
    covers: &mut CoverCache,
    cache: Option<&Path>,
) -> Option<Vec<u8>> {
    let read = covers.cover_job(path, size).run();
    read.or_else(|| Some(decorations::title_cover_art(cache, &book?.title, size)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_another_month_keeps_the_figures_in_place() {
        assert!(View::Calendar(0).keeps_figures(View::Calendar(1)));
        assert!(!View::Calendar(0).keeps_figures(View::Time));
        assert!(!View::Time.keeps_figures(View::Books));
    }
}
