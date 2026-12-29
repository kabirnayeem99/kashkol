//! A book's pages. The page on screen is drawn by the engine straight into the
//! canvas; the next one, in the direction of turning, is drawn in idle time.
//! The place is kept in Kashkol's own data folder.

mod book;
mod close;
mod controls;
mod light;
mod mark;
mod open;
mod parts;
mod place;
mod plan;
mod screen;
mod sections;

use std::borrow::Cow;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use kashkol_engine::{Document, PageStyle};
use reading_data::{AppSettings, FullRefresh};
use ui::draw::{Refresh as Ink, Retained};
use ui::widgets::{self, Kind, Node, ReadingLine};

use self::mark::MarkInMargin;
use self::parts::{LayoutProcess, SectionOnly, wake_in};
use self::place::{Asked, Timed};
use crate::canvas::{Canvas, Rect, WHITE};
use crate::counted::NotePages;
use crate::gesture_actions::status_line_shown;
use crate::layout::ScreenMetrics;
use crate::reading_time;
use crate::screens::book_search::Found;
use crate::screens::links::Links;
use crate::screens::pages::FixedBook;
use crate::screens::settings::{battery, clock_and_date, now};
use crate::screens::words::Words;
use crate::screens::{Context, Refresh, Screen, ScreenRequest, draw_with_ui, toolbar};
use crate::section_log::SectionLog;

pub(crate) use open::is_laid_out;
pub use open::{LAYOUT_CACHE, NOT_OPENABLE, openable};
pub(crate) use parts::available_memory_kb;
pub(crate) use plan::LayoutPlan;

/// The height of the line under the page, with its progress bar.
fn reading_line_height(metrics: &ScreenMetrics) -> i32 {
    metrics.scale(56)
}

const LOW_BATTERY: &str = "The battery is at 15% or less. Charge the Kindle soon.";
/// Percent, as the settings' switch says.
const WARN_AT: u32 = 15;

pub(crate) const FORCED_FONTS: &str =
    "This book uses an old Bangla encoding and needs its own font.";

/// How long a screenful is waited for in silence.
const PATIENCE: Duration = Duration::from_millis(600);

pub struct OpenBook {
    /// `None` for fixed pages, and while being dropped.
    document: Option<Document>,
    /// A book of fixed pages instead.
    fixed: Option<Box<FixedBook>>,
    /// How to show the screenful that is being drawn.
    awaited: Option<Refresh>,
    section_only: Option<SectionOnly>,
    /// `None` where no second process can be had.
    preparer: Option<LayoutProcess>,
    /// Reading of this book that the statistics have not been told of.
    log: SectionLog,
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
    record: Option<reading_data::ReadingRecord>,
    path: PathBuf,
    language: String,
    style: PageStyle,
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
    /// The pages of notes among them.
    notes: NotePages,
    mark: MarkInMargin,
    /// The page drawn in advance, and which it is.
    spare: Vec<u8>,
    ready: Option<u32>,
    /// A page that could not be prepared, and is not tried again.
    gave_up: Option<u32>,
    forward: bool,
    turns: u32,
    toolbar: bool,
    /// The light as swiped along the left edge.
    edge_light: light::EdgeLight,
    /// What the toolbar last drew, for taps.
    bar: toolbar::Targets,
    /// The toolbar appeared or went, and the panel does not know yet.
    bar_changed: bool,
    unsaved: bool,
    /// What the statistics know of this book.
    details: reading_time::BookDetails,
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
    toast: Option<&'static str>,
    /// The low battery has been said for this opening of the book.
    warned: bool,
}

impl OpenBook {
    fn chapter(&self, page: u32) -> Option<usize> {
        self.chapters.iter().rposition(|c| c.0 <= page)
    }

    /// The pages that do not count, as the settings have it.
    fn notes_left_out(&self, settings: &AppSettings) -> Cow<'_, NotePages> {
        if settings.leave_out_notes {
            Cow::Borrowed(&self.notes)
        } else {
            Cow::Owned(NotePages::default())
        }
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

    fn turn(&mut self, forward: bool, settings: &AppSettings) -> ScreenRequest {
        self.forward = forward;
        self.leave_mark_behind(forward);
        let chapter = if let Some(fixed) = &mut self.fixed {
            let Some(next) = fixed.turn(self.page, forward) else {
                return ScreenRequest::Nothing;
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
                return ScreenRequest::Nothing;
            };
            if !self.show_section(number, !forward) {
                return self.lost().unwrap_or(ScreenRequest::Nothing);
            }
            true
        };
        self.toast = None;
        self.edge_light.forget();
        self.warn_of_battery(settings, battery());
        self.spare_battery(battery());
        self.turns += 1;
        self.words.page_changed();
        self.links.page_changed();
        self.mark_place_unsaved();
        self.note_share(settings);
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

    fn turn_and_wake(&mut self, forward: bool, context: &mut Context) -> ScreenRequest {
        let request = self.turn(forward, &context.shared.settings);
        if self.awaited.is_some() {
            // To say so if it takes long.
            wake_in(PATIENCE, context.shared.post.clone());
        }
        request
    }

    /// A swipe to the side turns the page, if the settings want it.
    fn turn_sideways(&mut self, dx: i32, context: &mut Context) -> ScreenRequest {
        if self.toolbar || self.links.is_over() || !context.shared.settings.swipe_pages {
            return ScreenRequest::Nothing;
        }
        let rtl = self.fixed.as_ref().is_some_and(|f| f.view().rtl);
        self.turn_and_wake((dx < 0) != rtl, context)
    }

    /// The new page at once if it is drawn, else when it comes.
    fn show_when_drawn(&mut self, refresh: Refresh) -> ScreenRequest {
        self.awaited = None;
        let post = self.fixed.as_ref().filter(|f| !f.ready(self.page));
        if post.is_none() {
            return ScreenRequest::Redraw(refresh);
        }
        self.awaited = Some(refresh);
        ScreenRequest::Nothing
    }

    /// The line under the page, as the settings have it.
    fn draw_reading_line(&self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        let (width, height) = (metrics.screen.width, metrics.screen.height);
        let top = height - reading_line_height(&metrics);
        canvas.fill(Rect::new(0, top, width, height - top), WHITE);
        let settings = &context.shared.settings;
        if !status_line_shown(settings) {
            return;
        }
        let fixed = context.shared.fixed;
        let (now, charge) = match fixed {
            Some(fixed) => (fixed.time, fixed.battery),
            None => (now(), battery()),
        };
        // It comes from the pace of real reading: no part of a fixed picture.
        let left = self.left.filter(|_| fixed.is_none());
        let percent = i64::from(self.notes_left_out(settings).percent(self.page, self.pages));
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
            inset: self.style.margin_x as i32,
        };
        // Of a section alone no share of the book is known.
        if self.section_only.is_some() {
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
        let screen = widgets::ScreenSize::new(width, height, metrics.screen.dpi);
        let area = ui::canvas::Rect::new(0, top, width, height - top);
        draw_with_ui(canvas, context.fonts, |canvas, fonts| {
            let nodes = vec![Node::new(area, Kind::ReadingLine(line))];
            Retained::default().render(screen, canvas, fonts, &(), nodes, Ink::Normal);
        });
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

impl OpenBook {
    /// Warns once, on turning a page, that the battery is nearly empty.
    fn warn_of_battery(&mut self, settings: &AppSettings, battery: Option<(u32, bool)>) {
        let low = matches!(battery, Some((percent, false)) if percent <= WARN_AT);
        if low && settings.low_battery_warning && !self.warned {
            self.warned = true;
            self.toast = Some(LOW_BATTERY);
        }
    }
}

impl Drop for OpenBook {
    fn drop(&mut self) {
        self.save_now();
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
