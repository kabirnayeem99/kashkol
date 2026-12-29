//! The event loop: one channel of events in, pictures out. It knows nothing of
//! the hardware, so the desktop backend drives the same code as the Kindle.

mod books;
mod gestures;
mod limits;
mod network;
mod run;
mod sleep;
mod stack;

use std::io;
use std::time::{Duration, Instant, SystemTime};

use gestures::{Followed, LightFinger, Press};
pub use limits::{Ended, Limits};

use crate::canvas::{Canvas, Rect};
use crate::cover_cache::CoverCache;
use crate::device::Device;
use crate::device::idle::Idle;
use crate::device::light::Light;
use crate::device::refresh;
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::loading::Loading;
use crate::log::{Log, clock};
use crate::screens::library::LibraryScreen;
use crate::screens::untested::Untested;
use crate::screens::{Context, Screen, Shared, Sources, TestPageFacts};
use crate::text::Fonts;

pub struct App {
    pub fonts: Fonts,
    pub covers: CoverCache,
    pub facts: TestPageFacts,
    pub canvas: Canvas,
    pub log: Log,
    pub metrics: ScreenMetrics,
    library_screen: LibraryScreen,
    /// What screens have drawn since the display was last told, and how to show
    /// it.
    unshown: Option<(Rect, Refresh)>,
    /// When the screen in front draws what it left for a resting finger.
    rest: Option<Instant>,
    /// Set while the book list is still being read.
    loading: Option<Loading>,
    /// What screens share.
    pub shared: Shared,
    /// Set when touches queued during slow work are to be thrown away.
    drop_touches: bool,
    /// Where the launcher's guard looks for a hung program.
    pub beat: Option<std::path::PathBuf>,
    beats: u64,
    /// A turned page or scrolled list not yet drawn, and when it was asked for.
    pending: Option<(Refresh, Instant)>,
    /// Touched since the Kindle was last told.
    used: bool,
    /// The screens on top of the library, the last one in front.
    stack: Vec<Layer>,
    /// What deferred work has drawn and not yet shown.
    dirty: Option<Rect>,
    /// The finger now down.
    press: Option<Press>,
    /// Where it last came down.
    down: Option<(i32, i32)>,
    /// The light is following the finger now down.
    light_finger: Option<LightFinger>,
    /// The screen in front goes along with the finger now down.
    followed: Option<Followed>,
    /// A book's reading time is being counted.
    timing: bool,
    /// The statistics were looked at for entries to make one.
    tidied: bool,
    /// How long a minute of the time before sleep is: shorter in tests.
    pub minute: Duration,
    /// The time of day, which runs on while the Kindle is suspended.
    pub wall: Box<dyn Fn() -> SystemTime>,
    idle: Idle,
    light: Light,
    /// The panel's sleep button was tapped: the panel is to be closed.
    closing: bool,
    /// When the search for a network was last looked at.
    looked: Instant,
}

struct Layer {
    screen: Box<dyn Screen>,
    /// For a screen with an area: the canvas before it was drawn, and all of
    /// it that has ever been covered.
    under: Vec<u8>,
    covered: Rect,
}

const MINUTE: Duration = Duration::from_secs(60);
/// The rank of the way to show a change that leaves the least behind
const CLEANEST: u8 = 3;
// Parts of a minute, which the tests shorten: how long the Kindle has to fall
// asleep, and how long the page is up before the light
const SLEEP_WAIT_PART: u32 = 12;
const PAGE_FIRST_PART: u32 = 100;

/// The smallest rectangle holding both.
fn union(a: Option<Rect>, b: Rect) -> Rect {
    let Some(a) = a else {
        return b;
    };
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        (a.x + a.w).max(b.x + b.w) - x,
        (a.y + a.h).max(b.y + b.h) - y,
    )
}

/// The cleaner of two ways to show a change.
fn stronger(a: Refresh, b: Refresh) -> Refresh {
    let rank = |r| match r {
        Refresh::Fast => 0,
        Refresh::Partial => 1,
        Refresh::Page => 2,
        Refresh::Full => CLEANEST,
    };
    if rank(a) >= rank(b) { a } else { b }
}

impl App {
    pub fn new(
        fonts: Fonts,
        covers: CoverCache,
        facts: TestPageFacts,
        log: Log,
        metrics: ScreenMetrics,
    ) -> Self {
        let shared = Shared::new(Sources {
            fonts: fonts.folder().to_owned(),
            ..Sources::default()
        });
        App {
            shared,
            stack: Vec::new(),
            dirty: None,
            press: None,
            down: None,
            light_finger: None,
            followed: None,
            timing: false,
            tidied: false,
            light: Light::default(),
            closing: false,
            looked: Instant::now(),
            minute: MINUTE,
            wall: Box::new(SystemTime::now),
            idle: Idle::new(MINUTE, Instant::now()),
            drop_touches: false,
            beat: None,
            beats: 0,
            pending: None,
            used: false,
            fonts,
            covers,
            facts,
            log,
            canvas: Canvas::new(metrics.screen.width, metrics.screen.height),
            metrics,
            library_screen: LibraryScreen::default(),
            unshown: None,
            rest: None,
            loading: None,
        }
    }

    /// Puts a screen over the library before the app runs.
    pub fn start_with(&mut self, screen: Box<dyn Screen>) {
        self.stack.push(Layer {
            screen,
            under: Vec::new(),
            covered: Rect::new(0, 0, 0, 0),
        });
    }

    /// Asks for a tap before anything else, on a Kindle not tried yet.
    pub fn warn_untested(&mut self) {
        self.start_with(Box::new(Untested));
    }

    /// Waits for the book list, with a text if it takes long.
    pub fn wait_for_books(&mut self, loading: Loading) {
        self.loading = Some(loading);
    }

    pub fn top_row(&self) -> usize {
        self.library_screen.top_row()
    }

    /// Runs `f` on the screen in layer `at`, or on the library, with the book
    /// of a screen below it.
    fn with_layer<T>(
        &mut self,
        at: Option<usize>,
        f: impl FnOnce(&mut dyn Screen, &mut Canvas, &mut Context) -> T,
    ) -> T {
        let (screen, book): (&mut dyn Screen, _) = match at {
            Some(at) => {
                let (below, from) = self.stack.split_at_mut(at);
                let book = below.iter_mut().rev().find_map(|l| l.screen.book());
                (from[0].screen.as_mut(), book)
            }
            None => (&mut self.library_screen, None),
        };
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: self.metrics,
            shared: &mut self.shared,
            book,
        };
        f(screen, &mut self.canvas, &mut context)
    }

    /// Runs `f` on the screen in front.
    fn with_screen<T>(
        &mut self,
        f: impl FnOnce(&mut dyn Screen, &mut Canvas, &mut Context) -> T,
    ) -> T {
        if let Some(loading) = &mut self.loading {
            let mut context = Context {
                fonts: &mut self.fonts,
                covers: &mut self.covers,
                facts: &self.facts,
                metrics: self.metrics,
                shared: &mut self.shared,
                book: None,
            };
            return f(&mut loading.screen, &mut self.canvas, &mut context);
        }
        self.with_layer(self.stack.len().checked_sub(1), f)
    }

    /// Runs `f` for something that comes to lie over the screen in front, so
    /// that a book in front is the open book for it.
    fn above<T>(&mut self, f: impl FnOnce(&mut Canvas, &mut Context) -> T) -> T {
        let book = self.stack.iter_mut().rev().find_map(|l| l.screen.book());
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: self.metrics,
            shared: &mut self.shared,
            book,
        };
        f(&mut self.canvas, &mut context)
    }

    /// Draws everything visible onto the canvas.
    fn compose(&mut self) {
        self.canvas.clear();
        if self.loading.is_some() {
            self.with_screen(|s, canvas, context| s.draw(canvas, context));
            return;
        }
        let metrics = self.metrics;
        let base = self
            .stack
            .iter()
            .rposition(|l| l.screen.area(&metrics).is_none());
        self.with_layer(base, |s, canvas, context| s.draw(canvas, context));
        for at in base.map_or(0, |b| b + 1)..self.stack.len() {
            self.stack[at].under.clone_from(&self.canvas.pixels);
            if let Some(area) = self.stack[at].screen.area(&metrics) {
                let covered = self.stack[at].covered;
                self.stack[at].covered = union(Some(covered).filter(|c| c.w > 0), area);
            }
            self.with_layer(Some(at), |s, canvas, context| s.draw(canvas, context));
        }
    }

    fn redraw(&mut self, device: &mut dyn Device, refresh: Refresh) -> io::Result<u64> {
        let started = Instant::now();
        // What was still to be drawn is part of this.
        self.pending = None;
        self.dirty = None;
        self.unshown = None;
        self.facts.memory = memory();
        self.fonts.start_screen();
        self.compose();
        self.fonts.end_screen();
        device.set_night(self.shared.settings.night_mode);
        device.set_faster(self.shared.settings.faster_refresh);
        device.show(&self.canvas, refresh)?;
        Ok(started.elapsed().as_millis() as u64)
    }

    /// Shows a part of the canvas.
    fn show_part(
        &mut self,
        device: &mut dyn Device,
        area: Rect,
        refresh: Refresh,
    ) -> io::Result<()> {
        device.set_night(self.shared.settings.night_mode);
        device.set_faster(self.shared.settings.faster_refresh);
        // What was drawn and not yet shown goes with it: one change of the
        // display, not two that wait for each other.
        let (area, refresh) = match self.unshown.take() {
            Some((other, how)) => (union(Some(other), area), stronger(how, refresh)),
            None => (area, refresh),
        };
        debug_assert!(
            refresh != Refresh::Fast || refresh::black_and_white(&self.canvas, area),
            "grey in an area shown in black and white"
        );
        if area == Rect::new(0, 0, self.canvas.width, self.canvas.height) {
            device.show(&self.canvas, refresh)
        } else {
            device.show_area(&self.canvas, area, refresh)
        }
    }

    /// Notes what the screen in front has drawn, to be shown.
    fn drawn(&mut self, areas: Vec<Rect>, refresh: Refresh) {
        let Some(area) = areas.into_iter().fold(None, |a, b| Some(union(a, b))) else {
            return;
        };
        if let Some(top) = self.stack.last_mut() {
            top.covered = union(Some(top.covered).filter(|c| c.w > 0), area);
        }
        self.unshown = Some(match self.unshown {
            Some((other, how)) => (union(Some(other), area), stronger(how, refresh)),
            None => (area, refresh),
        });
    }

    /// Puts the Kindle to sleep, or holds its own timer back, whichever is
    /// due.
    fn idle_due(&mut self, device: &mut dyn Device) {
        let after = self.shared.settings.sleep_after_minutes;
        let now = Instant::now();
        if self.idle.sleep_at(after).is_some_and(|due| now >= due) {
            let wanted = self.wants_awake(now);
            if self.idle.sleeps(now, after, wanted) {
                self.log.line(&format!("idle, to sleep at {}", clock()));
                device.go_to_sleep();
            }
        }
        if self.idle.keeps(now, after) {
            device.user_active();
        }
    }

    /// Draws what is pending.
    fn flush(&mut self, device: &mut dyn Device) -> io::Result<()> {
        let Some((refresh, since)) = self.pending else {
            if let Some((area, how)) = self.unshown.take() {
                self.show_part(device, area, how)?;
            }
            return Ok(());
        };
        let took = self.redraw(device, refresh)?;
        let waited = since.elapsed().as_millis();
        if refresh == Refresh::Full {
            self.facts.full_ms = Some(took);
            self.log.line(&format!(
                "full refresh {took} ms, {waited} ms after the touch"
            ));
        } else {
            self.log
                .line(&format!("turn {took} ms, {waited} ms after the touch"));
        }
        Ok(())
    }

    fn first_screen(
        &mut self,
        device: &mut dyn Device,
        started: Instant,
        launch_ms: Option<u64>,
    ) -> io::Result<()> {
        self.redraw(device, Refresh::Full)?;
        let took = started.elapsed().as_millis() as u64;
        self.facts.first_screen_ms = Some(took);
        self.facts.start_ms = launch_ms.map(|before| before + took);
        self.log.line(&format!(
            "first screen {took} ms, from the launcher's start {:?} ms, {}, {} books",
            self.facts.start_ms,
            self.facts.memory,
            self.covers.books.len()
        ));
        Ok(())
    }
}

/// This program's memory, from the kernel.
pub fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .map(|v| v.trim().to_owned())
    };
    match (field("VmRSS:"), field("VmHWM:")) {
        (Some(now), Some(peak)) => format!("{now} now, {peak} peak"),
        _ => "not known on this system".into(),
    }
}
