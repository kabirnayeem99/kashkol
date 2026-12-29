//! Lays out the books most likely to be opened next, while the Kindle is not
//! touched, so that their first opening is as quick as a later one. One book
//! at a time, in the same low priority process as a book's own first opening.
//! It halts while the screen is touched, and goes when a book is opened or the
//! Kindle sleeps.
//!
//! The idea, and which books to choose, come from Verso (AGPL,
//! github.com/ShaderCompilation/Verso).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use reading_data::AppSettings;

use reading_data::Progress;

use crate::catalogue::{Book, ReadingStatus};
use crate::device::events::Post;
use crate::device::hardware::battery;
use crate::layout::ScreenMetrics;
use crate::log;
use crate::reader::layout_job::Job;
use crate::screens::Sources;
use crate::screens::reading::{LayoutPlan, available_memory_kb, is_laid_out};

/// Books looked at in one go.
const MAX_BOOKS: usize = 8;
const RECENTLY_READ: usize = 3;
const NEWEST_UNREAD: usize = 3;
/// Thousandths of a book read, from which the next of its series is likely.
const NEXT_AFTER: Progress = Progress(500);
/// The engine keeps no layout of a smaller file: it opens at once anyway.
const SMALLEST_FILE: u64 = 30_000;
/// Without a touch for this long, the next books are looked at.
pub const QUIET: Duration = Duration::from_secs(20);
/// Halted by a touch, the work goes on after this long without another.
const PAUSE: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(250);
/// Left alone with less free memory: the open book comes first.
const NEEDED_MEMORY_KB: u64 = 80 << 10;
/// Percent, unless it is being charged.
const NEEDED_BATTERY: u32 = 30;

/// The books to lay out, the most likely first: those read last, the next of
/// the series being read, and the newest ones not begun.
pub fn likely_books(books: &[Book]) -> Vec<&Path> {
    let begun = |b: &&Book| b.opened || b.status == ReadingStatus::Reading;
    let mut newest_first: Vec<&Book> = books.iter().filter(|b| gains(b)).collect();
    newest_first.sort_by_key(|b| std::cmp::Reverse(b.read));
    let newest_first = newest_first.into_iter();
    let read = newest_first
        .clone()
        .filter(|b| begun(b) || b.status == ReadingStatus::Finished);
    let last = read.clone().next();
    let next = last
        .filter(|b| b.status == ReadingStatus::Finished || b.progress >= NEXT_AFTER)
        .and_then(|b| next_of_series(books, b));
    let unread = newest_first.filter(|b| b.status == ReadingStatus::Unread && !b.opened);
    let mut likely: Vec<&Path> = Vec::new();
    let all = read
        .filter(begun)
        .take(RECENTLY_READ)
        .chain(next)
        .chain(unread.take(NEWEST_UNREAD));
    for book in all {
        if !likely.contains(&book.path.as_path()) {
            likely.push(book.path.as_path());
        }
    }
    likely.truncate(MAX_BOOKS);
    likely
}

/// Whether a layout made ahead saves anything for this book.
fn gains(book: &Book) -> bool {
    book.size >= SMALLEST_FILE && is_laid_out(book.path.as_path())
}

fn next_of_series<'a>(books: &'a [Book], after: &Book) -> Option<&'a Book> {
    if after.series.is_empty() {
        return None;
    }
    books
        .iter()
        .filter(|b| gains(b) && b.series == after.series && b.series_index > after.series_index)
        .min_by(|a, b| a.series_index.total_cmp(&b.series_index))
}

/// What the thread at work and the app share.
struct Work {
    stopped: AtomicBool,
    ended: AtomicBool,
    touched: Mutex<Instant>,
    job: Mutex<Option<Job>>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a round of work is started with.
pub struct Round {
    pub books: Vec<PathBuf>,
    pub sources: Sources,
    pub settings: AppSettings,
    pub metrics: ScreenMetrics,
}

#[derive(Default)]
pub struct LayoutAhead {
    work: Option<Arc<Work>>,
    /// When to look at the next books; none once that was done.
    due: Option<Instant>,
}

impl LayoutAhead {
    /// The next books may be others now: a book was opened or closed, or the
    /// Kindle woke.
    pub fn look_again(&mut self) {
        self.due = Some(Instant::now() + QUIET);
    }

    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    pub fn touched(&mut self) {
        let now = Instant::now();
        if self.due.is_some() {
            self.due = Some(now + QUIET);
        }
        if let Some(work) = &self.work {
            *lock(&work.touched) = now;
            if let Some(job) = &*lock(&work.job) {
                job.halt(true);
            }
        }
    }

    /// Ends the work at once and frees its memory.
    pub fn stop(&mut self) {
        if let Some(work) = self.work.take() {
            work.stopped.store(true, Ordering::Release);
            drop(lock(&work.job).take());
        }
    }

    pub fn is_working(&self) -> bool {
        self.work
            .as_ref()
            .is_some_and(|w| !w.ended.load(Ordering::Acquire))
    }

    /// The second process, while it runs. For the tests.
    pub fn process(&self) -> Option<u32> {
        lock(&self.work.as_ref()?.job).as_ref().map(Job::id)
    }

    pub fn start(&mut self, round: Round) {
        self.due = None;
        if self.is_working() || round.books.is_empty() {
            return;
        }
        let work = Arc::new(Work {
            stopped: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            // Long enough ago for the work to begin.
            touched: Mutex::new(
                Instant::now()
                    .checked_sub(PAUSE)
                    .unwrap_or_else(Instant::now),
            ),
            job: Mutex::new(None),
        });
        self.work = Some(work.clone());
        // The second process ends with the thread that started it, so this one
        // stays until the work is over. Without a thread books open as ever.
        let _ = thread::Builder::new()
            .name("layout-ahead".into())
            .spawn(move || {
                for book in &round.books {
                    if !work.lay_out(book, &round) {
                        break;
                    }
                }
                work.ended.store(true, Ordering::Release);
            });
    }
}

impl Drop for LayoutAhead {
    fn drop(&mut self) {
        self.stop();
    }
}

fn can_spare() -> bool {
    let charged = battery().is_none_or(|(percent, charging)| charging || percent >= NEEDED_BATTERY);
    charged && available_memory_kb().is_none_or(|free| free >= NEEDED_MEMORY_KB)
}

impl Work {
    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn is_quiet(&self) -> bool {
        lock(&self.touched).elapsed() >= PAUSE
    }

    /// Lays one book out, if there is no layout of it. False when no more
    /// books are to follow.
    fn lay_out(&self, book: &Path, round: &Round) -> bool {
        while !self.is_quiet() && !self.is_stopped() {
            thread::sleep(POLL);
        }
        if self.is_stopped() || !can_spare() {
            return false;
        }
        let Some(mut plan) = LayoutPlan::new(book, &round.sources, &round.settings, &round.metrics)
        else {
            return true;
        };
        let started = Instant::now();
        let Some(job) = plan.start(Post::default()) else {
            return true;
        };
        *lock(&self.job) = Some(job);
        loop {
            thread::sleep(POLL);
            let mut job = lock(&self.job);
            // Also stopped before the job was put there.
            if self.is_stopped() {
                drop(job.take());
                return false;
            }
            let Some(running) = &*job else {
                return false;
            };
            let Some(well) = running.ended() else {
                running.halt(!self.is_quiet());
                continue;
            };
            // Taking the layout over takes a while, and a touch must not wait
            // for the lock meanwhile.
            let finished = job.take();
            drop(job);
            if well && finished.is_some_and(|job| plan.adopt(&job)) {
                let seconds = started.elapsed().as_secs();
                log::note(&format!("laid out ahead in {seconds} s"));
            } else {
                plan.failed();
            }
            return true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LARGE: u64 = 1 << 20;

    fn book(name: &str, read: i64, status: ReadingStatus) -> Book {
        Book {
            path: format!("{name}.epub").into(),
            read,
            status,
            size: LARGE,
            ..Book::default()
        }
    }

    fn names(books: &[Book]) -> Vec<&str> {
        likely_books(books)
            .into_iter()
            .map(|p| p.file_stem().unwrap().to_str().unwrap())
            .collect()
    }

    #[test]
    fn what_is_read_comes_first_then_the_newest_unread() {
        use ReadingStatus::{Reading, SetAside, Unread};
        let mut opened = book("opened", 80, Unread);
        opened.opened = true;
        let mut small = book("small", 99, Unread);
        small.size = 100;
        let mut pdf = book("pages", 98, Unread);
        pdf.path = "pages.pdf".into();
        let books = [
            book("old", 1, Unread),
            book("new", 70, Unread),
            book("newer", 75, Unread),
            book("aside", 95, SetAside),
            book("reading", 90, Reading),
            opened,
            small,
            pdf,
        ];
        assert_eq!(names(&books), ["reading", "opened", "newer", "new", "old"]);
    }

    #[test]
    fn the_next_of_a_series_follows_a_book_half_read() {
        let part = |name: &str, index: f32| Book {
            series: "Saga".into(),
            series_index: index,
            ..book(name, 0, ReadingStatus::Unread)
        };
        let mut second = part("2", 2.0);
        (second.read, second.status) = (50, ReadingStatus::Reading);
        let others = [book("other", 10, ReadingStatus::Unread)];
        let mut books: Vec<Book> = [part("4", 4.0), part("3", 3.0), second].into();
        books.extend(others);
        assert_eq!(names(&books), ["2", "other", "4", "3"]);
        books[2].progress = NEXT_AFTER;
        assert_eq!(names(&books), ["2", "3", "other", "4"]);
        // Finished, it is not laid out itself.
        books[2].status = ReadingStatus::Finished;
        assert_eq!(names(&books), ["3", "other", "4"]);
    }
}
