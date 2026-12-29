//! Taking over KOReader's data once, then reading the book list, on their own
//! thread, so that a slow one can be shown
//! and left.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use reading_data::import::Import;
use ui::draw::{Refresh as Ink, Retained};
use ui::waiting;
use ui::widgets::ScreenSize;

use crate::app::Event;
use crate::canvas::{Canvas, Rect};
use crate::cover_cache::CoverCache;
use crate::screens::{Context, Screen, ScreenRequest, draw_with_ui, exit_area, logo, top_bar};

/// Where the bar stands while books are read, of 1000, and how much more of
/// it taking over from KOReader fills
const READING_FAR: u16 = 500;
const TAKING_OVER_PART: usize = 300;

/// Work shorter than this is not announced.
pub const UNNOTICED: Duration = Duration::from_millis(500);
/// The least time between two changes of the text.
const BETWEEN: Duration = Duration::from_secs(1);

/// The start screen, as the launcher draws it before the app takes over.
pub struct Waiting {
    pub message: String,
    /// The line below, such as a count.
    pub detail: String,
    /// How far the start is, in thousandths. It never goes back.
    pub done: u16,
}

impl Waiting {
    /// The words and the bar at the bottom: the only part that changes.
    pub fn draw_lines(&self, canvas: &mut Canvas, context: &mut Context) -> Rect {
        let shape = context.metrics.screen;
        let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
        draw_with_ui(canvas, context.fonts, |canvas, fonts| {
            let nodes = waiting::bottom(screen, &self.message, &self.detail, Some(self.done));
            Retained::default().render(screen, canvas, fonts, &(), nodes, Ink::Normal);
        });
        let area = waiting::area(screen);
        Rect::new(area.x, area.y, area.w, area.h)
    }
}

impl Screen for Waiting {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        // The launcher's picture stays, so that nothing jumps.
        logo::draw(canvas, context.fonts, context.metrics.screen);
        top_bar(canvas, context, "", 0, false);
        self.draw_lines(canvas, context);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if exit_area(&context.metrics).contains(x, y) {
            ScreenRequest::Exit
        } else {
            ScreenRequest::Nothing
        }
    }
}

pub struct Loading {
    done: Receiver<CoverCache>,
    found: Arc<AtomicUsize>,
    takeover: Arc<Takeover>,
    pub screen: Waiting,
    /// When the text is next looked at.
    pub due: Instant,
    pub shown: bool,
}

/// Books done and in all while KOReader's data is taken over; 0 in all when
/// it is not.
#[derive(Default)]
struct Takeover {
    done: AtomicUsize,
    total: AtomicUsize,
    /// It failed because the disk is full.
    no_space: AtomicBool,
}

const TAKING_OVER: &str = "Bringing over your KOReader library";
const READING: &str = "Reading your books";
const NO_SPACE: &str = "Not enough space to bring over your KOReader library. \
    Reading places are not saved yet.";

/// A failure is tried again at the next start; no titles go to the log.
fn take_over(import: &Import, takeover: &Takeover) {
    let result = import.run(&mut |done, total| {
        takeover.done.store(done, Ordering::Relaxed);
        takeover.total.store(total, Ordering::Relaxed);
    });
    match result {
        Ok(Some(report)) => eprintln!(
            "KOReader's data taken over: {} of {} books had some, {} could not be read",
            report.taken, report.books, report.skipped
        ),
        Ok(None) => {}
        Err(reading_data::Error::Io { action, source, .. }) => {
            if source.kind() == std::io::ErrorKind::StorageFull {
                takeover.no_space.store(true, Ordering::Relaxed);
            }
            eprintln!("KOReader's data not taken over: could not {action}: {source}");
        }
        Err(_) => eprintln!("KOReader's data not taken over"),
    }
    takeover.total.store(0, Ordering::Relaxed);
}

/// Starts listing. `fresh` forgets the kept covers, for a changed layout.
/// `events` is told when the list is there.
pub fn start(
    books: PathBuf,
    cache: Option<PathBuf>,
    fresh: bool,
    import: Option<Import>,
    events: Sender<Event>,
) -> Loading {
    let (sender, done) = mpsc::channel();
    let found = Arc::new(AtomicUsize::new(0));
    let counter = found.clone();
    let takeover = Arc::new(Takeover::default());
    let shared = takeover.clone();
    std::thread::spawn(move || {
        if let Some(import) = &import {
            take_over(import, &shared);
        }
        let data = import
            .map(|i| i.data)
            .filter(|d| reading_data::import::is_done(d));
        let covers = CoverCache::open_at_start(&books, cache, data, &counter);
        if fresh {
            covers.clear_cache();
        }
        if sender.send(covers).is_ok() {
            let _ = events.send(Event::Listed);
        }
    });
    Loading {
        takeover,
        ..Loading::new(done, found)
    }
}

impl Loading {
    pub fn new(done: Receiver<CoverCache>, found: Arc<AtomicUsize>) -> Loading {
        Loading {
            done,
            found,
            takeover: Arc::default(),
            screen: Waiting {
                message: READING.into(),
                detail: String::new(),
                done: READING_FAR,
            },
            due: Instant::now() + UNNOTICED,
            shown: false,
        }
    }

    /// What the user has to be told, once the list is there.
    pub fn warning(&self) -> Option<&'static str> {
        self.takeover
            .no_space
            .load(Ordering::Relaxed)
            .then_some(NO_SPACE)
    }

    /// The list, if it arrives within `wait`.
    pub fn take(&self, wait: Duration) -> Option<CoverCache> {
        self.done.recv_timeout(wait).ok()
    }

    /// Looks at the count. True if the text has changed or was never shown.
    pub fn update(&mut self) -> bool {
        self.due = Instant::now() + BETWEEN;
        let total = self.takeover.total.load(Ordering::Relaxed);
        let done = self.takeover.done.load(Ordering::Relaxed);
        let taken = (TAKING_OVER_PART * done.min(total)).checked_div(total);
        let (message, detail, far) = if let Some(taken) = taken {
            let far = usize::from(READING_FAR) + taken;
            (TAKING_OVER, format!("{done} of {total}"), far as u16)
        } else {
            let found = match self.found.load(Ordering::Relaxed) {
                0 => String::new(),
                1 => "1 book found".into(),
                found => format!("{found} books found"),
            };
            (READING, found, READING_FAR)
        };
        self.screen.done = self.screen.done.max(far);
        // Another message needs the whole screen drawn.
        if self.screen.message != message {
            self.screen.message = message.into();
            self.shown = false;
        }
        let changed = detail != self.screen.detail;
        self.screen.detail = detail;
        changed || !self.shown
    }
}
