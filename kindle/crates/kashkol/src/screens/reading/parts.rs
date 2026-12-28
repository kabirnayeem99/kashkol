//! The second process: while only one chapter is laid out, the whole book is
//! prepared beside it and then put in its place.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use kashkol_engine::{Document, Look, Setup, Which};
use reading_data::Place as Saved;

use super::open::{chapters_of, count};
use super::{Reading, WARN_AT};
use crate::chapter_log::STRIKES;
use crate::log;
use crate::screens::Post;
use crate::screens::preparing::{Job, Order};
use crate::screens::settings::battery;

/// Below this much free memory no page is prepared.
const SPARE_NEEDS_KB: u64 = 32 << 10;

pub(super) fn memory_is_low() -> bool {
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
        return false;
    };
    text.lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))
        .and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok())
        .is_some_and(|free| free < SPARE_NEEDS_KB)
}

/// Posted when the whole book could not be opened, nor the chapter again.
pub(super) struct Lost;

/// How long after a touch the whole book is not opened: it takes a while, and
/// pages may be turning.
pub(super) const SETTLE: Duration = Duration::from_millis(1500);

/// Sends a message after a while, so that idle work is looked at again.
pub(super) fn wake_in(time: Duration, post: Post) {
    drop(std::thread::Builder::new().spawn(move || {
        std::thread::sleep(time);
        post.send(Settled);
    }));
}

/// The message of [`wake_in`].
pub(super) struct Settled;

/// The book while only one chapter of it is laid out.
pub(super) struct Part {
    pub(super) number: usize,
    pub(super) count: usize,
    /// The program the second process runs, and where books are laid out.
    program: PathBuf,
    cache: PathBuf,
    setup: Setup,
    pub(super) job: Option<Job>,
    pub(super) failed: bool,
    /// The battery is too low for a second process.
    pub(super) low: bool,
    /// The whole book can be opened at once.
    pub(super) ready: bool,
    /// The chapter and page last noted in the log.
    pub(super) seen: Option<(usize, u32)>,
    /// When the second process was started.
    started: Instant,
}

impl Part {
    pub(super) fn new(chapter: kashkol_engine::OneChapter, with: &Preparer) -> Part {
        let (program, cache, setup) = with.clone();
        Part {
            number: chapter.number,
            count: chapter.count,
            program,
            cache,
            setup,
            job: None,
            failed: false,
            low: false,
            ready: false,
            seen: None,
            started: Instant::now(),
        }
    }

    /// A second process is to be started.
    pub(super) fn waiting(&self) -> bool {
        self.job.is_none() && !self.failed && !self.ready && !self.low
    }
}

/// What a second process is started with: the program it runs, where books are
/// laid out and how the engine is set up.
pub(super) type Preparer = (PathBuf, PathBuf, Setup);

impl Reading {
    /// Whether the last touch is long enough ago for work that takes a while.
    pub(super) fn settled(&self) -> bool {
        self.touched.is_none_or(|at| at.elapsed() >= SETTLE)
    }

    /// Whether the whole book is to be opened now, if it is ready.
    pub(super) fn due(&self) -> bool {
        self.links.waiting() || self.settled()
    }

    /// A touch came: the whole book waits a little, and is asked for again.
    pub(super) fn note_touch(&mut self, post: &Post) {
        self.touched = Some(Instant::now());
        if let Some(fixed) = &mut self.fixed {
            fixed.set_post(post);
        }
        if self.part.as_ref().is_some_and(|p| p.ready) {
            wake_in(SETTLE, post.clone());
        }
    }

    /// Makes the next attempt to open the whole book fail. For the tests.
    #[doc(hidden)]
    pub fn fail_next_whole(&mut self) {
        self.fail_whole = true;
    }

    /// Starts the second process, unless there is nothing left for it to do.
    pub(super) fn prepare(&mut self, post: Post) {
        self.spare_battery(battery());
        if !self.part.as_ref().is_some_and(Part::waiting) {
            return;
        }
        let Some(part) = &mut self.part else {
            return;
        };
        if kashkol_engine::has_layout(&self.path, &self.look) {
            part.ready = true;
            return;
        }
        let order = Order {
            program: &part.program,
            cache: &part.cache,
            book: &self.path,
            language: &self.language,
            dom_version: self.dom,
            setup: &part.setup,
            look: &self.look,
        };
        part.started = Instant::now();
        part.job = Job::start(&order, post);
        part.failed = part.job.is_none();
    }

    /// Stops the second process while the battery is nearly empty.
    pub(super) fn spare_battery(&mut self, battery: Option<(u32, bool)>) {
        if let Some(part) = &mut self.part {
            part.low = matches!(battery, Some((percent, false)) if percent <= WARN_AT);
            if part.low {
                part.job = None;
            }
        }
    }

    /// Takes over the layout of a second process that has ended.
    pub(super) fn take_layout(&mut self) {
        let Some(part) = &mut self.part else {
            return;
        };
        let Some(well) = part.job.as_ref().and_then(Job::ended) else {
            return;
        };
        // The folder goes with the job, so this comes first.
        if let Some(job) = part.job.take() {
            // No memory for it: the next opening lays it out whole.
            if job.killed() {
                self.log.strike(STRIKES);
                self.log.save();
            }
            part.ready = well && kashkol_engine::adopt(&job.folder, &self.path);
        }
        part.failed = !part.ready;
        if part.ready {
            let spent = part.started.elapsed().as_secs();
            log::note(&format!("prepared in {spent} s"));
        }
    }

    /// The second process, while it runs. For the tests.
    pub fn preparing_process(&self) -> Option<u32> {
        self.part.as_ref()?.job.as_ref().map(Job::id)
    }

    /// Lays out only the chapter on the page with a new look, as at a first
    /// opening, and leaves the rest to the second process, so that the page is
    /// soon there. False where that cannot be or nothing is gained, and the
    /// book is as it was.
    pub(super) fn chapter_first(&mut self, look: &Look, at: Option<&str>) -> bool {
        // An empty place would be taken for the start of the book.
        let at = at.filter(|p| !p.is_empty());
        let (Some(with), Some(at), None) = (&self.preparer, at, &self.part) else {
            return false;
        };
        // Contrast and hinting only draw anew.
        let drawn_anew = Look {
            gamma: look.gamma,
            hinting: look.hinting,
            ..self.look.clone()
        };
        if drawn_anew == *look
            || self.log.given_up()
            || kashkol_engine::has_layout(&self.path, look)
        {
            return false;
        }
        let started = Instant::now();
        let which = Which::Place(at);
        let one = Document::open_chapter(&self.path, look, &self.language, self.dom, which);
        let Ok(Some(one)) = one else {
            return false;
        };
        let Some(chapter) = one.chapter() else {
            return false;
        };
        self.part = Some(Part::new(chapter, with));
        self.document = Some(one);
        log::note(&format!(
            "chapter first {} ms",
            started.elapsed().as_millis()
        ));
        true
    }

    /// Puts the whole book in the chapter's place, at the same place in it.
    pub(super) fn open_whole(&mut self) {
        let Some(number) = self.part.as_ref().map(|p| p.number) else {
            return;
        };
        let Some(at) = self.document.as_ref().and_then(|d| d.place(self.page).ok()) else {
            return;
        };
        let started = Instant::now();
        self.document = None;
        let whole = if std::mem::take(&mut self.fail_whole) {
            Err(kashkol_engine::Error::Engine)
        } else {
            Document::open(&self.path, &self.look, &self.language, self.dom)
                .and_then(|d| Ok((d.page_count()?, d)))
        };
        let Ok((pages, document)) = whole else {
            if let Some(part) = &mut self.part {
                part.ready = false;
                part.failed = true;
            }
            self.links.give_up();
            // The chapter again, at the page it was.
            let which = Which::Number(number);
            let again =
                Document::open_chapter(&self.path, &self.look, &self.language, self.dom, which);
            if let Ok(Some(one)) = again
                && let Ok(pages) = count(&one)
            {
                let page = one.page_of_place(&at).unwrap_or(self.page);
                self.page = page.min(pages.saturating_sub(1));
                self.pages = pages;
                self.document = Some(one);
            }
            self.forget_pages();
            return;
        };
        let page = document.page_of_place(&at);
        self.page = page.unwrap_or(0).min(pages.saturating_sub(1));
        self.pages = pages;
        self.chapters = chapters_of(&document);
        self.part = None;
        // The place stays as it was saved; only its share of the book is new.
        if let Some(place) = &mut self.place
            && !self.peek
            && let Some(xpointer) = place.position().xpointer
        {
            let saved = Saved::Xpointer {
                xpointer,
                dom_version: document.dom_version(),
            };
            place.set_position(&saved, f64::from(self.page + 1) / f64::from(pages.max(1)));
            self.unsaved = true;
        }
        self.document = Some(document);
        self.forget_pages();
        self.note_chapter();
        let spent = started.elapsed().as_millis();
        log::note(&format!("whole book in place {spent} ms"));
    }
}
