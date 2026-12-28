//! A book's pages. The page on screen is drawn by the engine straight into the
//! canvas; the next one, in the direction of turning, is drawn in idle time.
//! The place is kept in Kashkol's own data folder.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kashkol_engine::{Document, Look, Opening, Setup, Which};
use kashkol_services::stats::Seen;
use kashkol_services::{Lane, Recording, Task};
use reading_data::{AppSettings, FullRefresh, Locations, Place as Saved, ReadingStatus};
use ui::draw::{Refresh as Ink, Retained};
use ui::reading::Tap;
use ui::widgets::{self, Kind, Node, ReadingLine};

use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::chapter_log::{ChapterLog, Entry, STRIKES};
use crate::decorations::chapter_star;
use crate::layout::Layout;
use crate::log;
use crate::reading_look::{Language, page_look};
use crate::reading_time;
use crate::screens::book_search::{Bar, Found};
use crate::screens::bookmarks::Places;
use crate::screens::busy::Busy;
use crate::screens::links::{self, Linked, Links};
use crate::screens::pages::{self, FixedView, Pages};
use crate::screens::preparing::{Job, Order, Prepared};
use crate::screens::settings::{battery, clock_and_date, now};
use crate::screens::words::Words;
use crate::screens::{Book, Context, Outcome, Place, Post, Preparation, Refresh, Screen, Sources};
use crate::screens::{bookmarks, toolbar};

/// The endings of the kinds of book the engine may open.
const OPENABLE: [&str; 12] = [
    ".epub", ".fb2", ".fb2.zip", ".fb3", ".mobi", ".txt", ".html", ".htm", ".rtf", ".docx", ".odt",
    ".pdf",
];

/// Whether it is worth trying to open a book of this name.
pub fn openable(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase());
    name.is_some_and(|n| OPENABLE.iter().any(|kind| n.ends_with(kind)))
}

pub const NOT_OPENABLE: &str = "Kashkol cannot open this kind of book yet. Open it in KOReader.";

/// Laid out books are kept up to this size.
pub const LAYOUT_CACHE: u32 = 32 << 20;
/// Below this much free memory no page is prepared.
const SPARE_NEEDS_KB: u64 = 32 << 10;
/// An answer from the statistics later than this is not waited for.
const ANSWER_WAIT: Duration = Duration::from_secs(2);
/// The time left, on its way.
type Asked = Task<Option<(u64, u64)>, ()>;
const FONTS: [&str; 5] = [
    "Mutala-Regular.ttf",
    "Mutala-Bold.ttf",
    "Mutala-Italic.ttf",
    "Mutala-BoldItalic.ttf",
    "NotoNastaliqUrdu-Regular.ttf",
];

/// The height of the line under the page, with its progress bar.
fn status_height(layout: &Layout) -> i32 {
    layout.scale(56)
}

/// The look the settings and the book give this language.
fn look(
    settings: &AppSettings,
    language: &str,
    place: Option<&reading_data::Book>,
    layout: &Layout,
) -> Look {
    let base = Look {
        width: layout.key.width as u32,
        height: (layout.key.height - status_height(layout)) as u32,
        ..Look::default()
    };
    let book = place.map(reading_data::Book::look).unwrap_or_default();
    let language = Language::of(language);
    let dpi = layout.key.dpi as u32;
    black_on_white(page_look(settings, language, &book, &base, dpi))
}

/// Night is made by inverting the whole screen, so pages are not.
fn black_on_white(look: Look) -> Look {
    Look {
        paper: 255,
        ink: 0,
        ..look
    }
}

const LOW_BATTERY: &str = "The battery is at 15% or less. Charge the Kindle soon.";
/// Percent, as the settings' switch says.
const WARN_AT: u32 = 15;

pub(crate) const FORCED_FONTS: &str =
    "This book uses an old Bangla encoding and needs its own font.";

fn memory_is_low() -> bool {
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
        return false;
    };
    text.lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))
        .and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok())
        .is_some_and(|free| free < SPARE_NEEDS_KB)
}

/// The book's own title and authors, by which the statistics know it.
fn details_of(path: &Path) -> reading_time::Details {
    let Ok(meta) = book_meta::read_file(path) else {
        return reading_time::Details::default();
    };
    reading_time::Details {
        title: meta.title,
        authors: meta.authors,
        series: meta.series,
        series_index: meta.series_index.map(|n| n.to_string()),
        language: meta.language,
        ..reading_time::Details::default()
    }
}

/// Why a book cannot be shown, in words for the screen.
fn words(error: &kashkol_engine::Error) -> &'static str {
    use kashkol_engine::Error;
    match error {
        Error::Protected => "This book is copy-protected and cannot be opened here.",
        Error::CannotOpen => "This book cannot be opened. It may be damaged.",
        Error::NoFonts | Error::NotSetUp | Error::BadFont => "Kashkol's fonts cannot be read.",
        Error::Engine | Error::Buffer => "Kashkol could not show this book.",
        Error::Cancelled => "Opening the book was stopped.",
        Error::NotWhole => "The book is still being prepared.",
    }
}

fn chapters_of(document: &Document) -> Vec<(u32, String)> {
    let mut chapters: Vec<(u32, String)> = document
        .contents()
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.page, c.title))
        .collect();
    chapters.sort_by_key(|c| c.0);
    chapters
}

/// The hyphenation patterns: beside the fonts on the Kindle, and with the
/// engine when run from the source tree.
fn hyphenation_folder(fonts: &Path) -> Option<PathBuf> {
    [
        fonts.with_file_name("hyph"),
        fonts.with_file_name("crates/engine/hyph"),
    ]
    .into_iter()
    .find(|folder| folder.is_dir())
}

/// Starts the engine, if it has not started, and says with what.
fn set_up(path: &Path, sources: &Sources) -> Result<Setup, &'static str> {
    if !path.is_file() {
        return Err("This book is no longer there.");
    }
    if !openable(path) {
        return Err(NOT_OPENABLE);
    }
    let setup = Setup {
        fonts: FONTS.iter().map(|f| sources.fonts.join(f)).collect(),
        cache: sources.cache.clone().map(|c| (c, LAYOUT_CACHE)),
        hyphenation_folder: hyphenation_folder(&sources.fonts),
        ..Setup::default()
    };
    kashkol_engine::set_up(&setup).map_err(|e| words(&e))?;
    Ok(setup)
}

/// The pages of the whole book, or those of the only chapter there is.
fn count(document: &Document) -> Result<u32, kashkol_engine::Error> {
    match document.chapter() {
        Some(chapter) => Ok(chapter.last_page + 1),
        None => document.page_count(),
    }
}

/// Posted when the whole book could not be opened, nor the chapter again.
struct Lost;

/// How long after a touch the whole book is not opened: it takes a while, and
/// pages may be turning.
const SETTLE: Duration = Duration::from_millis(1500);

/// Sends a message after a while, so that idle work is looked at again.
fn wake_in(time: Duration, post: Post) {
    drop(std::thread::Builder::new().spawn(move || {
        std::thread::sleep(time);
        post.send(Settled);
    }));
}

/// The message of [`wake_in`].
struct Settled;

/// The book while only one chapter of it is laid out.
struct Part {
    number: usize,
    count: usize,
    /// The program the second process runs, and where books are laid out.
    program: PathBuf,
    cache: PathBuf,
    setup: Setup,
    job: Option<Job>,
    failed: bool,
    /// The battery is too low for a second process.
    low: bool,
    /// The whole book can be opened at once.
    ready: bool,
    /// The chapter and page last noted in the log.
    seen: Option<(usize, u32)>,
    /// When the second process was started.
    started: Instant,
}

impl Part {
    fn new(chapter: kashkol_engine::OneChapter, with: &Preparer) -> Part {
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
    fn waiting(&self) -> bool {
        self.job.is_none() && !self.failed && !self.ready && !self.low
    }
}

/// What a second process is started with: the program it runs, where books are
/// laid out and how the engine is set up.
type Preparer = (PathBuf, PathBuf, Setup);

/// How long a screenful is waited for in silence.
const PATIENCE: Duration = Duration::from_millis(600);

/// Books of fixed pages.
const FIXED: [&str; 1] = [".pdf"];

fn fixed_pages(path: &Path) -> bool {
    let name = path.to_string_lossy().to_ascii_lowercase();
    FIXED.iter().any(|kind| name.ends_with(kind))
}

pub struct Reading {
    /// `None` for fixed pages, and while being dropped.
    document: Option<Document>,
    /// A book of fixed pages instead.
    fixed: Option<Box<Pages>>,
    /// How to show the screenful that is being drawn.
    awaited: Option<Refresh>,
    part: Option<Part>,
    /// `None` where no second process can be had.
    preparer: Option<Preparer>,
    /// Reading of this book that the statistics have not been told of.
    log: ChapterLog,
    /// The last touch, which opening the whole book keeps clear of.
    touched: Option<Instant>,
    /// Makes the next attempt to open the whole book fail. For the tests.
    fail_whole: bool,
    /// Opened at a place to look at it, and no page turned since.
    peek: bool,
    /// Where to note that this finished book is read on, until it has been.
    again: Option<PathBuf>,
    /// The version of the engine's reading of books this one is read with.
    dom: Option<u32>,
    place: Option<reading_data::Book>,
    path: PathBuf,
    language: String,
    look: Look,
    words: Words,
    links: Links,
    /// A search whose results are being stepped through.
    found: Option<Found>,
    /// Turned or laid out again by a screen above.
    changed: bool,
    area: Rect,
    page: u32,
    pages: u32,
    /// Where each chapter starts, with its title.
    chapters: Vec<(u32, String)>,
    /// The page drawn in advance, and which it is.
    spare: Vec<u8>,
    ready: Option<u32>,
    /// A page that could not be prepared, and is not tried again.
    gave_up: Option<u32>,
    forward: bool,
    turns: u32,
    toolbar: bool,
    /// What the toolbar last drew, for taps.
    bar: toolbar::Targets,
    /// The toolbar appeared or went, and the panel does not know yet.
    bar_changed: bool,
    unsaved: bool,
    /// What the statistics know of this book.
    details: reading_time::Details,
    timed: Option<Timed>,
    /// Seconds left in the chapter and in the book, at the pace it is read;
    /// nothing until enough of it has been timed.
    left: Option<(u64, u64)>,
    /// Seconds a page takes, from the same answer, for pages gone to on the
    /// toolbar.
    pace: Option<f64>,
    /// The question behind `left`, and when it was put.
    asked: Option<(Asked, Instant, u32)>,
    /// Words over the page, until the next tap or turn.
    notice: Option<&'static str>,
    /// The low battery has been said for this opening of the book.
    warned: bool,
}

/// What was last told to the statistics.
struct Timed {
    page: u32,
    pages: u32,
    paused: bool,
}

impl Reading {
    /// Opens the book where it was left.
    pub fn open(
        path: &Path,
        sources: &Sources,
        settings: &AppSettings,
        layout: &Layout,
    ) -> Result<Reading, &'static str> {
        Reading::open_watched(path, sources, settings, layout, &Opening::new())
    }

    /// As [`Reading::open`], followed and stopped through `watch`.
    pub fn open_watched(
        path: &Path,
        sources: &Sources,
        settings: &AppSettings,
        layout: &Layout,
        watch: &Opening,
    ) -> Result<Reading, &'static str> {
        let data = sources
            .data
            .as_deref()
            .filter(|d| reading_data::import::is_done(d));
        // Without it the book is read, and only its place is not kept.
        let mut place = data
            .zip(path.to_str())
            .and_then(|(data, p)| Locations::own(data).open(p).ok());
        // Saved with the place, so that a replaced file is followed.
        let before = place
            .as_mut()
            .and_then(|p| p.renew_fingerprint().ok())
            .unwrap_or_default();
        let dom = place
            .as_ref()
            .and_then(|p| p.table().number("cre_dom_version"))
            .map(|v| v as u32);
        let language = crate::library::language(path);
        let look = look(settings, &language, place.as_ref(), layout);
        let log = ChapterLog::load(data, path);
        let at = place.as_ref().map(reading_data::Book::position);
        let height = layout.key.height - status_height(layout);
        let mut preparer = None;
        let (document, fixed, part, pages, page, chapters) = if fixed_pages(path) {
            if !path.is_file() {
                return Err("This book is no longer there.");
            }
            // A place chosen in a list is a page number.
            let chosen = sources.at.as_ref().and_then(|p| p.parse().ok());
            let number = chosen.or_else(|| at.as_ref().and_then(|p| p.page));
            let fraction = at.as_ref().and_then(|p| p.fraction);
            let kept = sources.data.as_deref();
            let (fixed, page) =
                Pages::open(path, place.as_ref(), number, fraction, layout, height, kept)
                    .map_err(pages::words)?;
            let (count, chapters) = (fixed.count(), fixed.chapters());
            (None, Some(Box::new(fixed)), None, count, page, chapters)
        } else {
            let setup = set_up(path, sources)?;
            let saved = at.as_ref().and_then(|p| p.xpointer.clone());
            let xpointer = sources.at.clone().or(saved);
            // A fraction alone does not say which chapter.
            let chapter_known = xpointer.is_some()
                || at
                    .as_ref()
                    .and_then(|p| p.fraction)
                    .is_none_or(|f| f <= 0.0);
            let mut part = None;
            let mut document = None;
            let started = Instant::now();
            let at_hand = sources.preparer.clone().zip(sources.cache.clone());
            preparer = at_hand.map(|(program, cache)| (program, cache, setup));
            if let Some(with) = &preparer
                && chapter_known
                && !log.given_up()
                && !kashkol_engine::has_layout(path, &look)
            {
                let which = Which::Place(xpointer.as_deref().unwrap_or_default());
                // Anything that cannot be opened so is opened whole.
                if let Ok(Some(one)) = Document::open_chapter(path, &look, &language, dom, which)
                    && let Some(chapter) = one.chapter()
                {
                    part = Some(Part::new(chapter, with));
                    document = Some(one);
                    log::note(&format!(
                        "chapter shown {} ms",
                        started.elapsed().as_millis()
                    ));
                }
            }
            let document = match document {
                Some(document) => document,
                None => Document::open_watched(path, &look, &language, dom, watch)
                    .map_err(|e| words(&e))?,
            };
            let pages = count(&document).map_err(|e| words(&e))?;
            let page = xpointer
                .as_deref()
                .and_then(|p| document.page_of_place(p))
                .or_else(|| Some((at?.fraction? * f64::from(pages)) as u32))
                .unwrap_or(0)
                .min(pages.saturating_sub(1));
            let chapters = chapters_of(&document);
            (Some(document), None, part, pages, page, chapters)
        };
        if let Some((data, path)) = data.zip(path.to_str()) {
            let now = std::time::UNIX_EPOCH
                .elapsed()
                .map_or(0, |d| d.as_secs() as i64);
            // Only the order of the library depends on it.
            let _ = reading_data::note_read(data, path, now);
        }
        let awaited = fixed
            .as_ref()
            .is_some_and(|f| !f.ready(page))
            .then_some(Refresh::Partial);
        let mut reading = Reading {
            document,
            fixed,
            awaited,
            part,
            preparer,
            log,
            touched: None,
            fail_whole: false,
            peek: sources.at.is_some(),
            again: data
                .filter(|_| {
                    let status = place.as_ref().and_then(reading_data::Book::status);
                    status == Some(ReadingStatus::Finished)
                })
                .map(Path::to_owned),
            dom,
            place,
            path: path.to_owned(),
            language,
            area: Rect::new(0, 0, layout.key.width, height),
            look,
            words: Words::default(),
            links: Links::default(),
            found: None,
            changed: false,
            page,
            pages,
            chapters,
            spare: Vec::new(),
            ready: None,
            gave_up: None,
            forward: true,
            turns: 0,
            toolbar: false,
            bar: toolbar::Targets::default(),
            bar_changed: false,
            unsaved: false,
            details: reading_time::Details {
                before,
                ..details_of(path)
            },
            timed: None,
            left: None,
            pace: None,
            asked: None,
            notice: None,
            warned: false,
        };
        reading.tell_forced_fonts();
        Ok(reading)
    }

    fn chapter(&self, page: u32) -> Option<usize> {
        self.chapters.iter().rposition(|c| c.0 <= page)
    }

    /// The page the next turn would most likely show.
    fn neighbour(&self) -> Option<u32> {
        if self.forward {
            Some(self.page + 1).filter(|&p| p < self.pages)
        } else {
            self.page.checked_sub(1)
        }
    }

    /// The page still to be prepared.
    fn wanted(&self) -> Option<u32> {
        if self.fixed.is_some() {
            return None;
        }
        self.neighbour()
            .filter(|&n| self.ready != Some(n) && self.gave_up != Some(n))
    }

    fn turn(&mut self, forward: bool, settings: &AppSettings) -> Outcome {
        self.forward = forward;
        let chapter = if let Some(fixed) = &mut self.fixed {
            let Some(next) = fixed.turn(self.page, forward) else {
                return Outcome::Nothing;
            };
            let chapter = self.chapter(next) != self.chapter(self.page);
            self.page = next;
            chapter
        } else if let Some(next) = self.neighbour() {
            let chapter = self.chapter(next) != self.chapter(self.page);
            self.page = next;
            chapter
        } else {
            let Some(number) = self.beside(forward) else {
                return Outcome::Nothing;
            };
            if !self.show_chapter(number, !forward) {
                return self.lost().unwrap_or(Outcome::Nothing);
            }
            true
        };
        self.notice = None;
        self.warn_of_battery(settings, battery());
        self.spare_battery(battery());
        self.turns += 1;
        self.words.page_changed();
        self.links.page_changed();
        self.note_place();
        let every = match settings.full_refresh {
            FullRefresh::EveryPage => 1,
            FullRefresh::Every12Pages => 12,
            FullRefresh::ChapterOnly => u32::MAX,
        };
        let refresh =
            if self.turns.is_multiple_of(every) || (chapter && settings.refresh_at_chapter) {
                self.turns = 0;
                Refresh::Full
            } else {
                Refresh::Page
            };
        self.show_when_drawn(refresh)
    }

    fn turn_and_wake(&mut self, forward: bool, context: &mut Context) -> Outcome {
        let outcome = self.turn(forward, &context.shared.settings);
        if self.awaited.is_some() {
            // To say so if it takes long.
            wake_in(PATIENCE, context.shared.post.clone());
        }
        outcome
    }

    /// The new page at once if it is drawn, else when it comes.
    fn show_when_drawn(&mut self, refresh: Refresh) -> Outcome {
        self.awaited = None;
        let post = self.fixed.as_ref().filter(|f| !f.ready(self.page));
        if post.is_none() {
            return Outcome::Redraw(refresh);
        }
        self.awaited = Some(refresh);
        Outcome::Nothing
    }

    /// Puts the chapter's title beside the place, for the library.
    fn note_chapter(&mut self) {
        if self.peek {
            return;
        }
        // A chapter alone has no list of chapters: the saved title stays
        // until the whole book is there.
        if self.part.is_some() {
            return;
        }
        let chapter = self.chapter(self.page);
        if let Some(place) = &mut self.place {
            place.set_chapter_title(chapter.map_or("", |c| &self.chapters[c].1));
            place.set_pages(self.pages);
        }
    }

    /// The number of the chapter after or before the only one laid out.
    fn beside(&self, forward: bool) -> Option<usize> {
        let part = self.part.as_ref()?;
        let number = if forward {
            part.number + 1
        } else {
            part.number - 1
        };
        (1..=part.count).contains(&number).then_some(number)
    }

    /// Lays out another chapter instead, and goes to its start or end. If it
    /// cannot, the one in view comes back; if that cannot either, there is no
    /// document: see [`Reading::lost`].
    fn show_chapter(&mut self, number: usize, at_end: bool) -> bool {
        let Some(part) = &mut self.part else {
            return false;
        };
        let at = self.document.as_ref().and_then(|d| d.place(self.page).ok());
        // One book at a time in memory.
        self.document = None;
        let open = |which| {
            Document::open_chapter(&self.path, &self.look, &self.language, self.dom, which)
                .ok()
                .flatten()
                .and_then(|d| Some((count(&d).ok()?, d)))
        };
        let (opened, moved) = match open(Which::Number(number)) {
            Some(opened) => (Some(opened), true),
            None => (open(Which::Number(part.number)), false),
        };
        let Some((pages, document)) = opened else {
            return false;
        };
        if moved {
            part.number = number;
            self.page = if at_end { pages.saturating_sub(1) } else { 0 };
        } else {
            let page = at.and_then(|p| document.page_of_place(&p));
            self.page = page.unwrap_or(0).min(pages.saturating_sub(1));
        }
        self.pages = pages;
        self.document = Some(document);
        self.forget_pages();
        moved
    }

    /// What takes the screen's place when the book can no longer be shown.
    /// Its place is saved as this screen goes.
    fn lost(&self) -> Option<Outcome> {
        self.document.is_none().then(|| {
            Outcome::Replace(Box::new(Busy {
                message: words(&kashkol_engine::Error::Engine).into(),
                detail: String::new(),
                close: true,
            }))
        })
    }

    /// Whether the last touch is long enough ago for work that takes a while.
    fn settled(&self) -> bool {
        self.touched.is_none_or(|at| at.elapsed() >= SETTLE)
    }

    /// Whether the whole book is to be opened now, if it is ready.
    fn due(&self) -> bool {
        self.links.waiting() || self.settled()
    }

    /// A touch came: the whole book waits a little, and is asked for again.
    fn note_touch(&mut self, post: &Post) {
        self.touched = Some(Instant::now());
        if let Some(fixed) = &mut self.fixed {
            fixed.set_post(post);
        }
        if self.part.as_ref().is_some_and(|p| p.ready) {
            wake_in(SETTLE, post.clone());
        }
    }

    /// The words on the card of a note or an address. For the tests.
    /// The words last copied, for the tests.
    #[doc(hidden)]
    pub fn copied_text(&self) -> &str {
        self.words.copied()
    }

    #[doc(hidden)]
    pub fn card_text(&self) -> Option<String> {
        self.links.card_text()
    }

    /// Makes the next attempt to open the whole book fail. For the tests.
    #[doc(hidden)]
    pub fn fail_next_whole(&mut self) {
        self.fail_whole = true;
    }

    /// Nothing drawn or selected before holds for the pages now.
    fn forget_pages(&mut self) {
        self.ready = None;
        self.gave_up = None;
        self.spare = Vec::new();
        self.words.forget_layout();
    }

    /// Starts the second process, unless there is nothing left for it to do.
    fn prepare(&mut self, post: Post) {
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
    fn spare_battery(&mut self, battery: Option<(u32, bool)>) {
        if let Some(part) = &mut self.part {
            part.low = matches!(battery, Some((percent, false)) if percent <= WARN_AT);
            if part.low {
                part.job = None;
            }
        }
    }

    /// Takes over the layout of a second process that has ended.
    fn take_layout(&mut self) {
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
    fn chapter_first(&mut self, look: &Look, at: Option<&str>) -> bool {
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
    fn open_whole(&mut self) {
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

    /// Tells the statistics what was read before the pages could be counted.
    fn tell_log(&mut self, lane: &Lane<Recording>) {
        let Some(document) = &self.document else {
            return;
        };
        let mut unended = None;
        let log = self.log.take();
        let told = log
            .entries()
            .iter()
            .map(|(at, entry)| {
                let seen = match entry {
                    Entry::Shown(place) => match document.page_of_place(place) {
                        Some(page) => {
                            unended = Some((page, false));
                            Seen::Page(page + 1)
                        }
                        None => {
                            unended = None;
                            Seen::Unknown
                        }
                    },
                    Entry::Hidden => {
                        if let Some((_, paused)) = &mut unended {
                            *paused = true;
                        }
                        Seen::Hidden
                    }
                    Entry::Opened => {
                        unended = None;
                        Seen::Opened
                    }
                };
                (*at, seen)
            })
            .collect();
        let file = log.file().map(Path::to_owned);
        let details = self.details.clone();
        drop(reading_time::replay(
            lane,
            self.path.clone(),
            details,
            self.pages,
            told,
            file,
            now(),
        ));
        self.timed = unended.map(|(page, paused)| Timed {
            page,
            pages: self.pages,
            paused,
        });
    }

    /// Marks the place as changed. It is written later, in idle time.
    fn note_place(&mut self) {
        self.peek = false;
        if let Some(data) = self.again.take()
            && let Some(path) = self.path.to_str()
        {
            // Only the library's first place depends on it.
            let _ = reading_data::set_read_again(&data, path, true);
        }
        self.note_chapter();
        if let (Some(fixed), Some(place)) = (&self.fixed, &mut self.place) {
            let read = f64::from(self.page + 1) / f64::from(self.pages.max(1));
            place.set_position(&Saved::Page(self.page + 1), read);
            fixed.keep(place);
            self.unsaved = true;
            return;
        }
        let (Some(place), Some(document)) = (&mut self.place, &self.document) else {
            return;
        };
        let Ok(xpointer) = document.place(self.page) else {
            return;
        };
        if xpointer.is_empty() {
            return;
        }
        let at = Saved::Xpointer {
            xpointer,
            dom_version: document.dom_version(),
        };
        // Of a chapter alone no share of the book is known: the old one stays.
        let read = match self.part {
            Some(_) => f64::NAN,
            None => f64::from(self.page + 1) / f64::from(self.pages.max(1)),
        };
        place.set_position(&at, read);
        self.unsaved = true;
    }

    fn page_area(layout: &Layout) -> usize {
        layout.key.width as usize * (layout.key.height - status_height(layout)) as usize
    }

    fn at(&self) -> toolbar::At<'_> {
        toolbar::At {
            language: &self.language,
            page: self.page,
            pages: self.pages,
            chapters: &self.chapters,
            preparing: self
                .part
                .as_ref()
                .map(|_| (self.beside(false).is_some(), self.beside(true).is_some())),
            marked: self
                .place
                .as_ref()
                .zip(self.places())
                .map(|(place, p)| self.toolbar && bookmarks::is_marked(place, p, self.page)),
            pace: self.pace,
            fixed: self.fixed.is_some(),
        }
    }

    /// How the bookmarks' places are told.
    fn places(&self) -> Option<Places<'_>> {
        match &self.document {
            Some(document) => Some(Places::Laid(document)),
            None => self.fixed.as_ref().map(|_| Places::Fixed),
        }
    }

    pub fn toolbar_open(&self) -> bool {
        self.toolbar
    }

    fn show_toolbar(&mut self, open: bool) -> Outcome {
        self.toolbar = open;
        self.bar_changed = true;
        self.touch_pages();
        Outcome::Update(Refresh::Partial)
    }

    /// Goes where the toolbar says, and stays open.
    fn browse(&mut self, page: u32) -> Outcome {
        if page == self.page {
            return Outcome::Nothing;
        }
        self.go_to(page);
        self.changed = false;
        self.toolbar = true;
        Outcome::Redraw(Refresh::Partial)
    }

    fn toggle_bookmark(&mut self, settings: &AppSettings) -> Outcome {
        let chapter = self.chapter_title().to_owned();
        let places = match &self.document {
            Some(document) => Some(Places::Laid(document)),
            None => self.fixed.as_ref().map(|_| Places::Fixed),
        };
        if let (Some(place), Some(places)) = (&mut self.place, places) {
            let offset = settings.offset_minutes(now());
            bookmarks::toggle(place, places, self.page, &chapter, offset);
        }
        self.show_toolbar(true)
    }

    /// A tap on the bar of a search's results.
    fn found_tap(&mut self, x: i32, y: i32, context: &mut Context) -> Option<Outcome> {
        // Its results are in chapters that may not be there.
        if self.part.is_some() {
            return None;
        }
        let mut found = self.found.take()?;
        let bar = found.tap(self, x, y, context);
        if !matches!(bar, Some(Bar::Closed)) {
            self.found = Some(found);
        }
        Some(match bar? {
            Bar::Moved | Bar::Closed => {
                self.changed = false;
                Outcome::Redraw(Refresh::Partial)
            }
            Bar::List(screen) => Outcome::Push(screen),
        })
    }

    fn toolbar_tap(&mut self, x: i32, y: i32, layout: &Layout) -> Outcome {
        if let Some(tap) = self.bar.hit(x, y) {
            return self.toolbar_act(tap);
        }
        if toolbar::areas(layout).iter().any(|a| a.contains(x, y)) {
            Outcome::Nothing
        } else {
            self.show_toolbar(false)
        }
    }

    /// What is being prepared gives way to what was asked for.
    fn touch_pages(&mut self) {
        if let Some(fixed) = &mut self.fixed {
            fixed.touched();
        }
    }

    fn toolbar_act(&mut self, tap: Tap) -> Outcome {
        self.touch_pages();
        match tap {
            Tap::Back => Outcome::Back,
            Tap::Appearance => Outcome::Open(Place::Appearance),
            Tap::Contents => Outcome::Open(Place::Contents),
            Tap::Search => Outcome::Open(Place::BookSearch),
            Tap::QuickPanel => Outcome::Open(Place::QuickPanel),
            Tap::Previous | Tap::Next if self.part.is_some() => {
                let Some(number) = self.beside(tap == Tap::Next) else {
                    return Outcome::Nothing;
                };
                if !self.show_chapter(number, false) {
                    return self.lost().unwrap_or(Outcome::Nothing);
                }
                self.note_place();
                Outcome::Redraw(Refresh::Partial)
            }
            Tap::Previous => {
                let page = self.at().previous();
                page.map_or(Outcome::Nothing, |p| self.browse(p))
            }
            Tap::Next => {
                let page = self.at().next();
                page.map_or(Outcome::Nothing, |p| self.browse(p))
            }
            Tap::Seek(permille) => {
                let page = self.at().page_at(permille);
                self.browse(page)
            }
            // The three dots, as the design has them.
            Tap::Menu => Outcome::Open(Place::Statistics),
            // A tap's own business: see `tap`.
            Tap::Bookmark => Outcome::Nothing,
        }
    }

    /// A star in the empty foot of a chapter's last page.
    fn star(&self, page: u32, pixels: &mut [u8], layout: &Layout) {
        let last = page + 1 == self.pages || self.chapters.iter().any(|c| c.0 == page + 1);
        // A chapter alone has no list of chapters, and ends on its last page.
        let ends = match self.part {
            Some(_) => page + 1 == self.pages,
            None => last && !self.chapters.is_empty(),
        };
        if ends {
            let width = layout.key.width as usize;
            chapter_star(pixels, width, pixels.len() / width.max(1));
        }
    }

    /// The line under the page, as the settings have it.
    fn draw_status(&self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let (width, height) = (layout.key.width, layout.key.height);
        let top = height - status_height(&layout);
        canvas.fill(Rect::new(0, top, width, height - top), WHITE);
        let settings = &context.shared.settings;
        let fixed = context.shared.fixed;
        let (now, charge) = match fixed {
            Some(fixed) => (fixed.time, fixed.battery),
            None => (now(), battery()),
        };
        // It comes from the pace of real reading: no part of a fixed picture.
        let left = self.left.filter(|_| fixed.is_none());
        let percent =
            (u64::from(self.page + 1) * 100 / u64::from(self.pages.max(1))).min(100) as i64;
        let mut line = ReadingLine {
            clock: settings
                .status_clock
                .then(|| clock_and_date(now, settings).0),
            percent: settings.status_read_percent.then_some(percent),
            chapter: left
                .filter(|_| settings.status_chapter_left)
                .map(|(chapter, _)| time_words(chapter)),
            book: left
                .filter(|_| settings.status_book_left)
                .map(|(_, book)| time_words(book)),
            battery: charge.and_then(|(charge, _)| {
                let low = settings.status_low_battery && charge <= settings.battery_shown_at;
                low.then(|| i64::from(charge))
            }),
            bar: settings.status_progress_bar.then_some(percent),
            inset: self.look.margin_x as i32,
        };
        // Of a chapter alone no share of the book is known.
        if self.part.is_some() {
            let told = settings.status_read_percent
                || settings.status_chapter_left
                || settings.status_book_left;
            line.percent = None;
            line.chapter = told.then(|| "…".to_owned());
            line.book = None;
            line.bar = None;
        }
        // The way back has the left end.
        if self.links.has_back() {
            line.clock = None;
            line.chapter = None;
            line.book = None;
            line.battery = None;
        }
        let look = widgets::Look::new(width, height, layout.key.dpi);
        let area = ui::canvas::Rect::new(0, top, width, height - top);
        context.shared.with_ui(canvas, |canvas, fonts| {
            let nodes = vec![Node::new(area, Kind::ReadingLine(line))];
            Retained::default().render(look, canvas, fonts, &(), nodes, Ink::Normal);
        });
    }

    /// Asks how long the rest will take, after the page shown has been told
    /// to the statistics.
    fn ask_time_left(&mut self, context: &Context) {
        let Some(services) = &context.shared.services else {
            return;
        };
        let next = self.chapters.iter().map(|c| c.0).find(|&p| p > self.page);
        let after = |end: u32| end.saturating_sub(self.page + 1);
        let (chapter, book) = (after(next.unwrap_or(self.pages)), after(self.pages));
        let task = reading_time::time_left(&services.statistics, chapter, book);
        self.asked = Some((task, Instant::now(), book));
    }

    /// Takes the answer if it has come. The line is drawn again only when
    /// it had no times before: after that they wait for the next page.
    fn hear_time_left(&mut self, canvas: &mut Canvas, context: &mut Context) -> Option<Rect> {
        let &(ref task, at, pages) = self.asked.as_ref()?;
        let Some(left) = task.try_take() else {
            if at.elapsed() > ANSWER_WAIT {
                self.asked = None;
            }
            return None;
        };
        self.asked = None;
        let first = self.left.is_none() && left.is_some();
        self.left = left;
        // The last page has nothing left to tell the pace by.
        match left {
            Some((_, seconds)) if pages > 0 => self.pace = Some(seconds as f64 / f64::from(pages)),
            Some(_) => {}
            None => self.pace = None,
        }
        let settings = &context.shared.settings;
        let told = settings.status_chapter_left || settings.status_book_left;
        let covered = self.toolbar || self.found.is_some() || self.notice.is_some();
        if !first || !told || covered || self.words.is_over() {
            return None;
        }
        self.draw_status(canvas, context);
        let layout = context.layout;
        let height = status_height(&layout);
        Some(Rect::new(
            0,
            layout.key.height - height,
            layout.key.width,
            height,
        ))
    }
}

/// A length of time, as short as the line under the page needs it.
pub(crate) fn time_words(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60);
    match (minutes / 60, minutes % 60) {
        _ if seconds < 60 => "<1m".to_owned(),
        (0, minutes) => format!("{minutes}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

/// A box over the page.
fn draw_notice(canvas: &mut Canvas, context: &mut Context, words: &str) {
    let layout = context.layout;
    let (margin, inner) = (layout.scale(90), layout.scale(50));
    let (top, height) = (layout.key.height / 3, layout.scale(300));
    let width = layout.key.width - 2 * margin;
    let line = layout.scale(6).max(1);
    canvas.fill(Rect::new(margin, top, width, height), BLACK);
    let inside = Rect::new(
        margin + line,
        top + line,
        width - 2 * line,
        height - 2 * line,
    );
    canvas.fill(inside, WHITE);
    let style = context.style(40);
    context.fonts.paragraph(
        canvas,
        words,
        style,
        (margin + inner, top + inner),
        width - 2 * inner,
        top + height - inner,
        true,
    );
}

impl Reading {
    /// Warns once, on turning a page, that the battery is nearly empty.
    fn warn_of_battery(&mut self, settings: &AppSettings, battery: Option<(u32, bool)>) {
        let low = matches!(battery, Some((percent, false)) if percent <= WARN_AT);
        if low && settings.low_battery_warning && !self.warned {
            self.warned = true;
            self.notice = Some(LOW_BATTERY);
        }
    }

    /// Says once for each book that its own fonts stay on.
    fn tell_forced_fonts(&mut self) {
        if !self.fonts_forced() {
            return;
        }
        match &mut self.place {
            Some(place) if place.told_own_fonts() => {}
            Some(place) => {
                place.tell_own_fonts();
                self.unsaved = true;
                self.notice = Some(FORCED_FONTS);
            }
            // Nowhere to remember it.
            None => self.notice = Some(FORCED_FONTS),
        }
    }

    /// Goes to a place or a link of the book, in whatever chapter it is.
    fn reach(&mut self, to: &str) -> bool {
        let number = self.part.as_ref().map(|p| p.number);
        if let Some(chapter) = kashkol_engine::chapter_of(to)
            && number.is_some_and(|n| n != chapter)
            && !self.show_chapter(chapter, false)
        {
            return false;
        }
        let Some(page) = self.document.as_ref().and_then(|d| d.page_of_place(to)) else {
            return false;
        };
        self.page = page.min(self.pages.saturating_sub(1));
        self.words.page_changed();
        self.note_place();
        true
    }

    /// Whether a place is on the page shown.
    fn shows(&self, place: &str) -> bool {
        let chapter = kashkol_engine::chapter_of(place);
        self.part.as_ref().is_none_or(|p| chapter == Some(p.number))
            && self.document.as_ref().and_then(|d| d.page_of_place(place)) == Some(self.page)
    }

    /// Does what a touch on a link, its card or the way back asks for.
    fn follow(&mut self, act: links::Act) -> Outcome {
        match act {
            links::Act::Redraw => {
                // No whole book is on its way for the note.
                if self.part.as_ref().is_some_and(|p| p.failed || p.low) {
                    self.links.give_up();
                }
                Outcome::Update(Refresh::Partial)
            }
            links::Act::Forget => Outcome::Update(Refresh::Partial),
            links::Act::Copy(text) => {
                self.words.copy(text);
                Outcome::Update(Refresh::Partial)
            }
            links::Act::Notice(notice) => {
                self.notice = Some(notice);
                Outcome::Redraw(Refresh::Partial)
            }
            links::Act::Return(to) => {
                self.reach(&to);
                self.lost().unwrap_or(Outcome::Redraw(Refresh::Page))
            }
            links::Act::Go(to) => {
                let from = self.document.as_ref().and_then(|d| d.place(self.page).ok());
                let was = (self.part.as_ref().map(|p| p.number), self.page);
                if !self.reach(&to) {
                    self.notice = Some(links::BROKEN);
                } else if let Some(from) = from
                    && was != (self.part.as_ref().map(|p| p.number), self.page)
                {
                    let mut links = std::mem::take(&mut self.links);
                    links.jumped(from, |last| self.shows(last));
                    self.links = links;
                }
                self.lost().unwrap_or(Outcome::Redraw(Refresh::Page))
            }
        }
    }

    /// Lets `words` act on the book it belongs to.
    fn ask<T>(&mut self, f: impl FnOnce(&mut Words, &mut dyn Book) -> T) -> T {
        let mut words = std::mem::take(&mut self.words);
        let result = f(&mut words, self);
        self.words = words;
        result
    }
}

impl Book for Reading {
    fn path(&self) -> &Path {
        &self.path
    }

    fn language(&self) -> &str {
        &self.language
    }

    fn page(&self) -> u32 {
        self.page
    }

    fn pages(&self) -> u32 {
        self.pages
    }

    fn chapter_title(&self) -> &str {
        self.chapter(self.page)
            .map_or("", |c| self.chapters[c].1.as_str())
    }

    fn page_area(&self) -> Rect {
        self.area
    }

    fn document(&self) -> Option<&Document> {
        self.document.as_ref()
    }

    fn sidecar(&mut self) -> Option<&mut reading_data::Book> {
        self.place.as_mut()
    }

    fn go_to(&mut self, page: u32) {
        let page = page.min(self.pages.saturating_sub(1));
        if page != self.page {
            self.forward = page > self.page;
            self.page = page;
            self.changed = true;
            // Chosen on a screen over the toolbar.
            self.toolbar = false;
            self.words.page_changed();
            self.links.page_changed();
            if let Some(fixed) = &mut self.fixed {
                fixed.go_to(page);
                self.awaited = (!fixed.ready(page)).then_some(Refresh::Partial);
            }
            self.note_place();
        }
    }

    fn contents(&self) -> Vec<kashkol_engine::Chapter> {
        match (&self.document, &self.fixed) {
            (Some(document), _) => document.contents().unwrap_or_default(),
            (None, Some(fixed)) => fixed
                .contents()
                .iter()
                .map(|e| kashkol_engine::Chapter {
                    depth: e.depth,
                    page: e.page,
                    title: e.title.clone(),
                    place: (e.page + 1).to_string(),
                })
                .collect(),
            (None, None) => Vec::new(),
        }
    }

    fn page_of_place(&self, place: &str) -> Option<u32> {
        self.places()?.page_of(place)
    }

    fn fixed_view(&self) -> Option<FixedView> {
        self.fixed.as_ref().map(|f| f.view())
    }

    fn page_ready(&mut self) -> bool {
        let Some(fixed) = &mut self.fixed else {
            return false;
        };
        fixed.collect(self.page);
        fixed.ready(self.page)
    }

    fn set_fixed_view(&mut self, view: FixedView) {
        let Some(fixed) = &mut self.fixed else {
            return;
        };
        fixed.set_view(view, self.page);
        self.awaited = (!fixed.ready(self.page)).then_some(Refresh::Partial);
        if let Some(place) = &mut self.place {
            fixed.keep(place);
            self.unsaved = true;
        }
        self.changed = true;
    }

    fn show_found(&mut self, found: Found) {
        self.found = Some(found);
        self.toolbar = false;
        self.changed = true;
    }

    fn look(&self) -> &Look {
        &self.look
    }

    fn fonts_forced(&self) -> bool {
        self.document
            .as_ref()
            .is_some_and(Document::book_fonts_forced)
    }

    fn set_look(&mut self, look: Look) -> bool {
        let Some(document) = &self.document else {
            return false;
        };
        let look = black_on_white(look);
        let at = document.place(self.page).ok();
        if !self.chapter_first(&look, at.as_deref()) {
            let Some(document) = &self.document else {
                return false;
            };
            if document.set_look(&look).is_err() {
                return false;
            }
        }
        let Some(document) = &self.document else {
            return false;
        };
        let Ok(pages) = count(document) else {
            return false;
        };
        let page = at.and_then(|p| document.page_of_place(&p));
        self.chapters = chapters_of(document);
        self.look = look;
        self.pages = pages;
        self.page = page.unwrap_or(self.page).min(pages.saturating_sub(1));
        self.ready = None;
        self.gave_up = None;
        self.spare = Vec::new();
        self.changed = true;
        self.words.page_changed();
        // The second process is laying out the old look.
        if let Some(part) = &mut self.part {
            part.job = None;
            part.failed = false;
            part.ready = false;
        }
        self.tell_forced_fonts();
        true
    }

    fn preparing(&self) -> Option<Preparation> {
        self.part.as_ref().map(|p| {
            if p.failed {
                Preparation::Failed
            } else {
                Preparation::Running
            }
        })
    }

    fn take_changed(&mut self) -> bool {
        let looked = self.words.end_lookup();
        std::mem::take(&mut self.changed) || looked
    }
}

impl Screen for Reading {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let area = Self::page_area(&layout);
        let mut unshown = None;
        let drawn = if let Some(fixed) = &mut self.fixed {
            // Drawn while another screen was in front.
            fixed.collect(self.page);
            if fixed.ready(self.page) {
                self.awaited = None;
            }
            unshown = fixed.draw(self.page, &mut canvas.pixels[..area]);
            // Slow enough to be said.
            if fixed.waiting(self.page).is_some_and(|t| t >= PATIENCE) {
                unshown = Some("Drawing the page…");
            }
            Ok(())
        } else if self.ready == Some(self.page) {
            canvas.pixels[..area].copy_from_slice(&self.spare);
            Ok(())
        } else {
            self.document
                .as_ref()
                .map_or(Err(kashkol_engine::Error::Engine), |d| {
                    d.draw_into(self.page, &mut canvas.pixels[..area])
                })
                .map(|()| self.star(self.page, &mut canvas.pixels[..area], &layout))
        };
        if let Err(error) = drawn {
            canvas.clear();
            let style = context.style(36);
            context.fonts.label_centred(
                canvas,
                words(&error),
                style,
                layout.key.width / 2,
                layout.key.height * 2 / 5,
            );
            self.toolbar = true;
        }
        if !self.toolbar {
            self.draw_status(canvas, context);
            self.links.draw_back(canvas, context);
        }
        if let Some(words) = unshown {
            draw_notice(canvas, context, words);
        }
        let mut words = std::mem::take(&mut self.words);
        words.draw_over(self, canvas, context);
        self.words = words;
        if !self.toolbar {
            self.links.draw_card(canvas, context);
        }
        if let Some(words) = self.notice.filter(|_| !self.toolbar) {
            draw_notice(canvas, context, words);
        }
        if !self.toolbar
            && self.part.is_none()
            && let Some((found, document)) = self.found.as_mut().zip(self.document.as_ref())
        {
            found.draw(canvas, context, document, self.page);
        }
        if self.toolbar {
            self.bar = toolbar::draw(canvas, context, &self.at());
        }
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        canvas.clear();
        self.draw(canvas, context);
        let mut damage = self.words.take_damage();
        damage.extend(self.links.take_damage());
        if std::mem::take(&mut self.bar_changed) {
            damage.extend(toolbar::areas(&context.layout));
        }
        damage
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        if self.toolbar || self.links.is_over() {
            return Outcome::Nothing;
        }
        self.ask(|words, book| words.hold(book, x, y, context))
            .unwrap_or(Outcome::Nothing)
    }

    fn drag(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        if self.toolbar {
            return Outcome::Nothing;
        }
        self.ask(|words, book| words.drag(book, x, y, context))
            .unwrap_or(Outcome::Nothing)
    }

    fn lift(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        if self.toolbar {
            return Outcome::Nothing;
        }
        self.ask(|words, book| words.lift(book, x, y, context))
            .unwrap_or(Outcome::Nothing)
    }

    fn book(&mut self) -> Option<&mut dyn Book> {
        Some(self)
    }

    fn seen(&mut self, visible: bool, context: &mut Context) {
        if let Some(fixed) = &mut self.fixed {
            fixed.set_post(&context.shared.post);
            // What came before there was anybody to tell.
            if self.awaited.is_some() && fixed.collect(self.page) {
                context.shared.post.send(pages::Paged);
            }
        }
        // The statistics count pages of the whole book.
        if let Some(part) = &mut self.part {
            let here = (visible && !self.toolbar).then_some((part.number, self.page));
            if part.seen != here {
                part.seen = here;
                let place = here
                    .zip(self.document.as_ref())
                    .and_then(|((_, page), d)| d.place(page).ok());
                self.log
                    .push(now(), place.map_or(Entry::Hidden, Entry::Shown));
            }
            return;
        }
        let Some(services) = &context.shared.services else {
            return;
        };
        let lane = &services.statistics;
        if !self.log.entries().is_empty() {
            self.tell_log(lane);
        }
        // The toolbar covers the page.
        let visible = visible && !self.toolbar;
        let (page, pages, at) = (self.page, self.pages, now());
        let mut told = false;
        match &mut self.timed {
            // Opened, or laid out again with another number of pages.
            timed if visible && timed.as_ref().is_none_or(|t| t.pages != pages) => {
                let details = self.details.clone();
                drop(reading_time::open(
                    lane,
                    self.path.clone(),
                    details,
                    pages,
                    page,
                    at,
                ));
                *timed = Some(Timed {
                    page,
                    pages,
                    paused: false,
                });
                told = true;
            }
            Some(timed) if visible => {
                if std::mem::take(&mut timed.paused) {
                    drop(reading_time::resume(lane, at));
                }
                if timed.page != page {
                    timed.page = page;
                    drop(reading_time::turn(lane, page, at));
                    told = true;
                }
            }
            Some(timed) if !timed.paused => {
                timed.paused = true;
                drop(reading_time::pause(lane, at));
            }
            _ => {}
        }
        if told {
            self.ask_time_left(context);
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        let layout = context.layout;
        if self.notice.take().is_some() {
            return Outcome::Redraw(Refresh::Page);
        }
        if self.toolbar {
            if self.bar.hit(x, y) == Some(Tap::Bookmark) {
                return self.toggle_bookmark(&context.shared.settings);
            }
            return self.toolbar_tap(x, y, &layout);
        }
        // A card first; the way back not from under a selection.
        if (self.links.is_over() || !self.words.is_over())
            && let Some(act) = self.links.tap_over(x, y, &layout)
        {
            return self.follow(act);
        }
        if let Some(outcome) = self.found_tap(x, y, context) {
            return outcome;
        }
        if let Some(outcome) = self.ask(|words, book| words.tap(book, x, y, context)) {
            return outcome;
        }
        let linked: Option<&dyn Linked> = match &self.document {
            Some(document) => Some(document),
            None => self.fixed.as_deref().map(|f| f as &dyn Linked),
        };
        if let Some(book) = linked {
            let part = self.part.as_ref().map(|p| p.number);
            if let Some(act) = self.links.tap_page(book, self.page, part, x, y, &layout) {
                return self.follow(act);
            }
        }
        let (width, height) = (layout.key.width, layout.key.height);
        let middle = (width / 3..width - width / 3).contains(&x)
            && (height / 3..height - height / 3).contains(&y);
        if middle || y < height / 8 {
            return self.show_toolbar(true);
        }
        // The left third goes back, the rest on, in every language; a book of
        // fixed pages may be told to run from the right.
        let rtl = self.fixed.as_ref().is_some_and(|f| f.view().rtl);
        let forward = if rtl {
            x < width - width / 3
        } else {
            x >= width / 3
        };
        self.turn_and_wake(forward, context)
    }

    /// The position bar: the page turns once, where the finger is let go.
    fn slide(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        context: &mut Context,
    ) -> Option<Outcome> {
        self.note_touch(&context.shared.post);
        if !self.toolbar {
            return None;
        }
        let tap = self.bar.slid(from, to.0)?;
        Some(self.toolbar_act(tap))
    }

    fn side(&mut self, dx: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        if self.toolbar || self.links.is_over() || !context.shared.settings.swipe_pages {
            return Outcome::Nothing;
        }
        let rtl = self.fixed.as_ref().is_some_and(|f| f.view().rtl);
        self.turn_and_wake((dx < 0) != rtl, context)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        if self.links.swipe(dy < 0) {
            Outcome::Update(Refresh::Partial)
        } else {
            Outcome::Nothing
        }
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> Outcome {
        if event.is::<Prepared>() {
            // The whole book is opened when there is nothing else to do.
            self.take_layout();
            if self.part.as_ref().is_some_and(|p| p.ready) && !self.settled() {
                wake_in(SETTLE, context.shared.post.clone());
            }
            if self.links.waiting() && self.part.as_ref().is_some_and(|p| p.failed) {
                self.links.give_up();
                return Outcome::Update(Refresh::Partial);
            }
        }
        if event.is::<pages::Paged>()
            && self.page_ready()
            && let Some(refresh) = self.awaited.take()
        {
            return Outcome::Redraw(refresh);
        }
        if event.is::<Settled>() && self.awaited.is_some() {
            // Still not drawn: said over the page that was there.
            return Outcome::Redraw(Refresh::Partial);
        }
        if event.is::<Lost>() {
            return self.lost().unwrap_or(Outcome::Nothing);
        }
        Outcome::Nothing
    }

    /// Asleep, the memory and the battery are not for a second process.
    fn release(&mut self) {
        // Before sleep: a second process stopped now is begun again from the
        // start, but not for ever.
        if let Some(part) = &mut self.part
            && part.job.take().is_some()
        {
            self.log.strike(1);
        }
        self.log.save();
        if let Some(fixed) = &mut self.fixed {
            fixed.release(self.page);
        }
    }

    fn busy(&self) -> bool {
        let part = self.part.as_ref();
        let ahead = self.fixed.as_ref().and_then(|f| f.unprepared(self.page));
        (ahead.is_some() && !memory_is_low())
            || self.unsaved
            || self.asked.is_some()
            || self.wanted().is_some()
            || part.is_some_and(Part::waiting)
            // Not from under a finger's selection.
            // A note waited for does not wait for the touches to settle.
            || part.is_some_and(|p| p.ready) && self.words.idle() && self.due()
    }

    fn work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let line = self.hear_time_left(canvas, context);
        if self.part.as_ref().is_some_and(|p| p.ready) && self.words.idle() && self.due() {
            let before = canvas.pixels.clone();
            self.open_whole();
            if self.document.is_none() {
                context.shared.post.send(Lost);
                return Vec::new();
            }
            if let Some(document) = &self.document
                && let Some(act) = self.links.resolve(document)
            {
                self.follow(act);
            }
            canvas.clear();
            self.draw(canvas, context);
            self.links.take_damage();
            return changed(&before, &canvas.pixels, &context.layout);
        }
        if self.part.as_ref().is_some_and(Part::waiting) {
            self.prepare(context.shared.post.clone());
            return line.into_iter().collect();
        }
        if std::mem::take(&mut self.unsaved) {
            let interval =
                Duration::from_secs(context.shared.settings.save_interval_seconds.into());
            // What was read is written at the place's moments. A save that
            // fails is tried again after the next turn and on closing.
            if let Some(place) = &mut self.place
                && place
                    .save_if_due(Instant::now(), interval)
                    .is_ok_and(|saved| !matches!(saved, reading_data::Saved::No))
            {
                self.log.save();
            }
        }
        if let Some(fixed) = &mut self.fixed
            && !memory_is_low()
        {
            fixed.prepare(self.page);
        }
        let Some(next) = self.wanted() else {
            return line.into_iter().collect();
        };
        let drawn = !memory_is_low()
            && self.document.as_ref().is_some_and(|document| {
                self.spare.resize(Self::page_area(&context.layout), WHITE);
                document.draw_into(next, &mut self.spare).is_ok()
            });
        if drawn {
            let mut spare = std::mem::take(&mut self.spare);
            self.star(next, &mut spare, &context.layout);
            self.spare = spare;
            self.ready = Some(next);
        } else {
            self.spare = Vec::new();
            self.ready = None;
            self.gave_up = Some(next);
        }
        line.into_iter().collect()
    }

    fn pause(&mut self) {
        if let Some(part) = &mut self.part {
            part.seen = None;
            self.log.push(now(), Entry::Hidden);
        }
        self.log.save();
        // Also of a book left without a page turned.
        if self.document.is_some() || self.fixed.is_some() {
            self.note_chapter();
        }
        if let Some(place) = &mut self.place
            && place.save().is_err()
        {
            // The old file stays as it was.
        }
    }
}

/// The parts of the screen that differ: none, the line under the page, or all.
fn changed(before: &[u8], after: &[u8], layout: &Layout) -> Vec<Rect> {
    let (width, height) = (layout.key.width, layout.key.height);
    let page = Reading::page_area(layout);
    if before == after {
        Vec::new()
    } else if before.get(..page) == after.get(..page) {
        let top = height - status_height(layout);
        vec![Rect::new(0, top, width, height - top)]
    } else {
        vec![Rect::new(0, 0, width, height)]
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.pause();
        self.document = None;
        // Refused if another book were open.
        kashkol_engine::release_caches();
    }
}

#[cfg(test)]
mod status_tests {
    use super::time_words;

    #[test]
    fn the_time_left_is_short() {
        for (seconds, said) in [
            (0, "<1m"),
            (59, "<1m"),
            (60, "1m"),
            (331, "6m"),
            (3600, "1h"),
            (9000, "2h 30m"),
        ] {
            assert_eq!(time_words(seconds), said, "{seconds}");
        }
    }
}
