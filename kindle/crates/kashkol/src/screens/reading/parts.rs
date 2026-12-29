//! The second process: while only one section is laid out, the whole book is
//! prepared beside it and then put in its place.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use kashkol_engine::{Document, PageStyle, Setup, WhichSection};
use reading_data::Place as Saved;

use super::OpenBook;
use super::open::{chapters_of, count};
use crate::device::events::Post;
use crate::device::hardware::battery;
use crate::log;
use crate::reader::layout_job::{Job, Order};
use crate::reader::reading_page::nearly_empty;
use crate::reader::section_log::STRIKES;

/// Below this much free memory no page is prepared.
const SPARE_NEEDS_KB: u64 = 32 << 10;

/// None where the system does not say.
pub(crate) fn available_memory_kb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?;
    line.split_whitespace().next()?.parse().ok()
}

pub(super) fn memory_is_low() -> bool {
    available_memory_kb().is_some_and(|free| free < SPARE_NEEDS_KB)
}

/// Posted when the whole book could not be opened, nor the section again.
pub(super) struct ReopenFailed;

/// How long after a touch the whole book is not opened: it takes a while, and
/// pages may be turning.
pub(super) const SETTLE: Duration = Duration::from_millis(1500);

/// Sends a message after a while, so that idle work is looked at again.
pub(super) fn wake_in(time: Duration, post: Post) {
    drop(std::thread::Builder::new().spawn(move || {
        std::thread::sleep(time);
        post.send(WakeUp);
    }));
}

/// The message of [`wake_in`].
pub(super) struct WakeUp;

/// The book while only one section of it is laid out.
pub(super) struct SectionOnly {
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
    /// The section and page last noted in the log.
    pub(super) seen: Option<(usize, u32)>,
    /// When the second process was started.
    started: Instant,
}

impl SectionOnly {
    pub(super) fn new(section: kashkol_engine::OneSection, with: &LayoutProcess) -> SectionOnly {
        let (program, cache, setup) = with.clone();
        SectionOnly {
            number: section.number,
            count: section.count,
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
pub(super) type LayoutProcess = (PathBuf, PathBuf, Setup);

impl OpenBook {
    /// Whether the last touch is long enough ago for work that takes a while.
    pub(super) fn is_touch_idle(&self) -> bool {
        self.touched.is_none_or(|at| at.elapsed() >= SETTLE)
    }

    /// Whether the whole book is to be opened now, if it is ready.
    pub(super) fn should_open_whole(&self) -> bool {
        self.links.waiting() || self.is_touch_idle()
    }

    /// A touch came: the whole book waits a little, and is asked for again.
    pub(super) fn record_touch(&mut self, post: &Post) {
        self.touched = Some(Instant::now());
        if let Some(fixed) = &mut self.fixed {
            fixed.set_post(post);
        }
        if self.section_only.as_ref().is_some_and(|p| p.ready) {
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
        if !self.section_only.as_ref().is_some_and(SectionOnly::waiting) {
            return;
        }
        let Some(part) = &mut self.section_only else {
            return;
        };
        if kashkol_engine::has_layout(&self.path, &self.style) {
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
            style: &self.style,
        };
        part.started = Instant::now();
        part.job = Job::start(&order, post);
        part.failed = part.job.is_none();
    }

    /// Stops the second process while the battery is nearly empty.
    pub(super) fn spare_battery(&mut self, battery: Option<(u32, bool)>) {
        if let Some(part) = &mut self.section_only {
            part.low = nearly_empty(battery);
            if part.low {
                part.job = None;
            }
        }
    }

    /// Takes over the layout of a second process that has ended.
    pub(super) fn take_layout(&mut self) {
        let Some(part) = &mut self.section_only else {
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
        self.section_only.as_ref()?.job.as_ref().map(Job::id)
    }

    /// Lays out only the section on the page with a new style, as at a first
    /// opening, and leaves the rest to the second process, so that the page is
    /// soon there. False where that cannot be or nothing is gained, and the
    /// book is as it was.
    pub(super) fn section_first(&mut self, style: &PageStyle, at: Option<&str>) -> bool {
        // An empty place would be taken for the start of the book.
        let at = at.filter(|p| !p.is_empty());
        let (Some(with), Some(at), None) = (&self.preparer, at, &self.section_only) else {
            return false;
        };
        // Contrast and hinting only draw anew.
        let drawn_anew = PageStyle {
            gamma: style.gamma,
            hinting: style.hinting,
            ..self.style.clone()
        };
        if drawn_anew == *style
            || self.log.given_up()
            || kashkol_engine::has_layout(&self.path, style)
        {
            return false;
        }
        let started = Instant::now();
        let which = WhichSection::Place(at);
        let one = Document::open_section(&self.path, style, &self.language, self.dom, which);
        let Ok(Some(one)) = one else {
            return false;
        };
        let Some(section) = one.section() else {
            return false;
        };
        self.section_only = Some(SectionOnly::new(section, with));
        self.document = Some(one);
        log::note(&format!(
            "chapter first {} ms",
            started.elapsed().as_millis()
        ));
        true
    }

    /// Puts the whole book in the section's place, at the same place in it.
    pub(super) fn open_whole(&mut self) {
        let Some(number) = self.section_only.as_ref().map(|p| p.number) else {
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
            Document::open(&self.path, &self.style, &self.language, self.dom)
                .and_then(|d| Ok((d.page_count()?, d)))
        };
        let Ok((pages, document)) = whole else {
            if let Some(part) = &mut self.section_only {
                part.ready = false;
                part.failed = true;
            }
            self.links.give_up();
            // The section again, at the page it was.
            let which = WhichSection::Number(number);
            let again =
                Document::open_section(&self.path, &self.style, &self.language, self.dom, which);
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
        (self.chapters, self.notes) = chapters_of(&document);
        self.section_only = None;
        // The place stays as it was saved; only its share of the book is new.
        if let Some(place) = &mut self.record
            && !self.peek
            && let Some(xpointer) = place.saved_place().xpointer
        {
            let saved = Saved::Xpointer {
                xpointer,
                dom_version: document.dom_version(),
            };
            place.set_place(&saved, f64::from(self.page + 1) / f64::from(pages.max(1)));
            self.unsaved = true;
        }
        self.document = Some(document);
        self.forget_pages();
        self.note_chapter();
        let spent = started.elapsed().as_millis();
        log::note(&format!("whole book in place {spent} ms"));
    }
}
