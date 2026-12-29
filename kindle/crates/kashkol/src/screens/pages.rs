//! A book of fixed pages (PDF) on the reading screen: which screenful is
//! wanted, those drawn, and the next one made ready while nothing happens.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kashkol_fixed::{Drawn, Failure, LAST, PageFit, Screenful, Viewer};

use crate::device::events::Post;
use crate::layout::ScreenMetrics;
use crate::picture;
use crate::reader::counted::page_of_share;
use crate::reader::link_following::Linked;
use crate::screens::Screen;
use crate::screens::busy::Busy;

/// How long the first screenful is waited for while the book opens.
const FIRST: Duration = Duration::from_secs(8);
/// What one screen keeps for itself: the one shown, the next and the last.
const KEPT: usize = 3;
/// Left around a page whose margins were cut, at 300 pixels an inch.
const MARGIN: i32 = 24;

/// The message that a screenful has been drawn.
pub(super) struct Paged;

/// How a book's pages are shown, kept with the book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BookPageFit {
    pub by_width: bool,
    pub trim: bool,
    /// Read from right to left: the left third goes on.
    pub rtl: bool,
}

const WIDTH: &str = "kashkol_by_width";
const UNCUT: &str = "kashkol_keep_margins";
const RTL: &str = "kashkol_rtl";
const STEP: &str = "kashkol_step";

impl BookPageFit {
    fn of(record: Option<&reading_data::ReadingRecord>) -> BookPageFit {
        let on = |key| record.and_then(|p| p.extra(key)) == Some(1.0);
        BookPageFit {
            by_width: on(WIDTH),
            trim: !on(UNCUT),
            rtl: on(RTL),
        }
    }

    fn keep(self, record: &mut reading_data::ReadingRecord) {
        let number = |on| f64::from(u8::from(on));
        record.set_extra(WIDTH, number(self.by_width));
        record.set_extra(UNCUT, number(!self.trim));
        record.set_extra(RTL, number(self.rtl));
    }

    fn options(self) -> PageFit {
        PageFit {
            by_width: self.by_width,
            trim: self.trim,
        }
    }
}

/// Where a book is being read: its page is the reading screen's.
pub(super) struct FixedBook {
    viewer: Viewer,
    view: BookPageFit,
    /// The step of the page, or [`LAST`] until it is drawn.
    step: u32,
    forward: bool,
    /// The steps of the last page drawn: a guess for one that is not yet.
    steps: u32,
    /// Screenfuls drawn, the newest last.
    drawn: Vec<Drawn>,
    /// What is on the screen, kept while the one wanted is being drawn.
    shown: Vec<u8>,
    /// The neighbour asked for and not yet drawn.
    ahead: Option<Screenful>,
    post: Arc<Mutex<Option<Post>>>,
    asked: Instant,
    /// There until the first screenful is drawn: left behind, the app ended
    /// while this book was being opened.
    marker: Marker,
}

/// The file that says a book is being opened.
const MARKER: &str = "opening-book";

/// Removed when it goes, which a crash does not let happen.
struct Marker(Option<PathBuf>);

impl Marker {
    fn set(data: Option<&Path>, book: &Path) -> Marker {
        let file = data.map(|d| d.join(MARKER));
        // Without it a crash is only not told of.
        if let Some(file) = &file {
            let _ = fs::write(file, book.as_os_str().as_encoded_bytes());
        }
        Marker(file)
    }

    fn clear(&mut self) {
        if let Some(file) = self.0.take() {
            let _ = fs::remove_file(file);
        }
    }
}

impl Drop for Marker {
    fn drop(&mut self) {
        self.clear();
    }
}

/// What to show at the start if the app ended while a book was being opened.
/// It is shown once, over the library; the book opens again when it is tapped.
pub fn ended_while_opening(data: &Path) -> Option<Box<dyn Screen>> {
    fs::remove_file(data.join(MARKER)).ok()?;
    Some(Box::new(Busy {
        message: "Kashkol stopped while it opened the last book.".to_owned(),
        detail: "Tap the book to try again.".to_owned(),
        close: true,
    }))
}

/// Links of fixed pages are not read yet.
impl Linked for FixedBook {}

/// What a damaged or locked book is told with.
pub(super) fn words(failure: Failure) -> &'static str {
    match failure {
        Failure::Password => "This file is locked with a password, which Kashkol cannot enter yet.",
        Failure::TooLarge => "This book is too large to open.",
        _ => "This file is damaged and cannot be opened.",
    }
}

fn page_words(failure: Failure) -> &'static str {
    match failure {
        Failure::TooLarge => "This page is too large to show.",
        _ => "This page is damaged and cannot be shown.",
    }
}

impl FixedBook {
    /// Opens the book at `page`, and draws its first screenful.
    pub(super) fn open(
        path: &Path,
        record: Option<&reading_data::ReadingRecord>,
        page: Option<u32>,
        fraction: Option<f64>,
        metrics: &ScreenMetrics,
        height: i32,
        data: Option<&Path>,
    ) -> Result<(FixedBook, u32), Failure> {
        let marker = Marker::set(data, path);
        let post: Arc<Mutex<Option<Post>>> = Arc::default();
        let theirs = post.clone();
        let size = (metrics.screen.width as u32, height as u32);
        let margin = metrics.scale(MARGIN).max(0) as u32;
        let viewer = Viewer::open(path, size, margin, picture::dither, move || {
            let post = theirs.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(post) = post.as_ref() {
                post.send(Paged);
            }
        })?;
        let count = viewer.pages();
        let page = page
            .map(|p| p.saturating_sub(1))
            .or_else(|| Some(page_of_share(fraction?, count)))
            .unwrap_or(0)
            .min(count.saturating_sub(1));
        let mut pages = FixedBook {
            viewer,
            view: BookPageFit::of(record),
            step: record.and_then(|p| p.extra(STEP)).map_or(0, |s| s as u32),
            forward: true,
            steps: 1,
            drawn: Vec::new(),
            shown: Vec::new(),
            ahead: None,
            post,
            asked: Instant::now(),
            marker,
        };
        let wanted = pages.wanted(page);
        pages.viewer.show(wanted, pages.view.options());
        let first = pages.viewer.wait(wanted, FIRST);
        pages.take(page, first);
        Ok((pages, page))
    }

    pub(super) fn count(&self) -> u32 {
        self.viewer.pages()
    }

    /// Where each chapter starts, with its title.
    pub(super) fn chapters(&self) -> Vec<(u32, String)> {
        let mut chapters: Vec<(u32, String)> = self
            .viewer
            .contents()
            .iter()
            .map(|e| (e.page, e.title.clone()))
            .collect();
        chapters.sort_by_key(|c| c.0);
        chapters
    }

    pub(super) fn contents(&self) -> &[kashkol_fixed::ContentsEntry] {
        self.viewer.contents()
    }

    pub(super) fn view(&self) -> BookPageFit {
        self.view
    }

    fn wanted(&self, page: u32) -> Screenful {
        Screenful {
            page,
            step: self.step,
        }
    }

    fn find(&self, screenful: Screenful) -> Option<&Drawn> {
        self.find_at(screenful).map(|i| &self.drawn[i])
    }

    fn find_at(&self, screenful: Screenful) -> Option<usize> {
        let options = self.view.options();
        self.drawn.iter().rposition(|d| {
            d.options == options
                && d.asked.page == screenful.page
                && (d.asked.step == screenful.step || d.step == screenful.step)
        })
    }

    /// Whether the screenful wanted has been drawn.
    pub(super) fn ready(&self, page: u32) -> bool {
        self.find(self.wanted(page)).is_some()
    }

    /// Takes in what was drawn. True if the wanted one is among it.
    fn take(&mut self, page: u32, new: Vec<Drawn>) -> bool {
        let wanted = self.wanted(page);
        let mut came = false;
        for drawn in new {
            if drawn.options != self.view.options() {
                continue;
            }
            if Some(drawn.asked) == self.ahead {
                self.ahead = None;
            }
            came |= drawn.asked == wanted;
            self.marker.clear();
            self.drawn.retain(|d| d.asked != drawn.asked);
            self.drawn.push(drawn);
        }
        // The one wanted stays, whatever came after it.
        while self.drawn.len() > KEPT {
            let at = self.drawn.iter().position(|d| d.asked != wanted);
            self.drawn.remove(at.unwrap_or(0));
        }
        if let Some((step, steps)) = self.find(wanted).map(|d| (d.step, d.steps)) {
            (self.step, self.steps) = (step, steps);
        }
        came
    }

    /// Takes in what the thread posted. True if the screen should be drawn.
    pub(super) fn collect(&mut self, page: u32) -> bool {
        let new = self.viewer.take();
        self.take(page, new)
    }

    /// The step before or after, as `(page, step)`; `None` at either end.
    fn beside(&self, page: u32, forward: bool) -> Option<Screenful> {
        // Quick taps go through pages that were never drawn.
        let steps = self.find(self.wanted(page)).map_or(self.steps, |d| d.steps);
        let step = self.step.min(steps.saturating_sub(1));
        if forward {
            if step + 1 < steps {
                return Some(Screenful {
                    page,
                    step: step + 1,
                });
            }
            (page + 1 < self.count()).then_some(Screenful {
                page: page + 1,
                step: 0,
            })
        } else {
            if step > 0 {
                return Some(Screenful {
                    page,
                    step: step - 1,
                });
            }
            page.checked_sub(1)
                .map(|page| Screenful { page, step: LAST })
        }
    }

    /// Turns a screenful on or back. The page now shown, or `None` at an end.
    pub(super) fn turn(&mut self, page: u32, forward: bool) -> Option<u32> {
        let next = self.beside(page, forward)?;
        self.forward = forward;
        self.step = next.step;
        self.request(next.page);
        Some(next.page)
    }

    /// Goes to the start of a page.
    pub(super) fn go_to(&mut self, page: u32) {
        self.step = 0;
        self.request(page);
    }

    /// Asks for what is wanted now, unless it is there.
    pub(super) fn request(&mut self, page: u32) {
        let wanted = self.wanted(page);
        self.asked = Instant::now();
        if let Some(step) = self.find(wanted).map(|d| d.step) {
            self.step = step;
        } else {
            self.ahead = None;
            self.viewer.show(wanted, self.view.options());
        }
    }

    /// For how long the wanted screenful has been waited for.
    pub(super) fn waiting(&self, page: u32) -> Option<Duration> {
        (!self.ready(page)).then(|| self.asked.elapsed())
    }

    /// The neighbour still to be made ready.
    pub(super) fn unprepared(&self, page: u32) -> Option<Screenful> {
        if !self.ready(page) {
            return None;
        }
        let next = self.beside(page, self.forward)?;
        (self.ahead != Some(next) && self.find(next).is_none()).then_some(next)
    }

    pub(super) fn prepare(&mut self, page: u32) {
        if let Some(next) = self.unprepared(page) {
            self.ahead = Some(next);
            self.viewer.prepare(next, self.view.options());
        }
    }

    /// Something else than a turn is wanted: preparing gives way.
    pub(super) fn touched(&mut self) {
        self.viewer.stop_preparing();
        self.ahead = None;
    }

    pub(super) fn set_post(&mut self, post: &Post) {
        let mut slot = self.post.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(post.clone());
        }
    }

    /// Shows the pages another way, from the same page's start.
    pub(super) fn set_view(&mut self, view: BookPageFit, page: u32) {
        if view.options() != self.view.options() {
            self.drawn.clear();
            self.step = 0;
        }
        self.view = view;
        self.request(page);
    }

    pub(super) fn keep(&self, record: &mut reading_data::ReadingRecord) {
        self.view.keep(record);
        if self.step != LAST {
            record.set_extra(STEP, f64::from(self.step));
        }
    }

    /// Draws into the page's part of the screen; what was shown stays until
    /// the new one is there. The words to say in place of a page, if any.
    pub(super) fn draw(&mut self, page: u32, area: &mut [u8]) -> Option<&'static str> {
        let wanted = self.wanted(page);
        let at = self.find_at(wanted);
        match at.map(|i| &self.drawn[i].pixels) {
            Some(Ok(pixels)) if pixels.len() == area.len() => {
                area.copy_from_slice(pixels);
                self.shown.clone_from(pixels);
                None
            }
            Some(Err(failure)) => {
                area.fill(crate::canvas::WHITE);
                self.shown = Vec::new();
                Some(page_words(*failure))
            }
            _ => {
                if self.shown.len() == area.len() {
                    area.copy_from_slice(&self.shown);
                }
                None
            }
        }
    }

    /// Frees what can be drawn again, before sleep.
    pub(super) fn release(&mut self, page: u32) {
        let wanted = self.wanted(page);
        let options = self.view.options();
        self.drawn
            .retain(|d| d.options == options && d.asked == wanted);
        self.touched();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHILD: &str = "KASHKOL_DIES_IN";

    #[test]
    fn a_process_that_dies_while_opening_is_told_of_once() {
        // The child of this test: it dies with the marker set.
        if let Some(data) = std::env::var_os(CHILD) {
            let _marker = Marker::set(Some(Path::new(&data)), Path::new("hostile.pdf"));
            std::process::abort();
        }
        let data = tempfile::tempdir().unwrap();
        let name = "screens::pages::tests::a_process_that_dies_while_opening_is_told_of_once";
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact"])
            .env(CHILD, data.path())
            .output()
            .unwrap();
        assert!(!child.status.success());
        assert!(ended_while_opening(data.path()).is_some());
        assert!(ended_while_opening(data.path()).is_none());
        // A book that is closed leaves nothing behind.
        drop(Marker::set(Some(data.path()), Path::new("fine.pdf")));
        assert!(ended_while_opening(data.path()).is_none());
    }
}
