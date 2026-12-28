//! The event loop: one channel of events in, pictures out. It knows nothing of
//! the hardware, so the desktop backend drives the same code as the Kindle.

use std::io;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kashkol_services::Services;
use ui::quick::Wifi;

use crate::backlight::Backlight;
use crate::canvas::{Canvas, Rect};
use crate::idle::{self, Idle};
use crate::layout::Layout;
use crate::library::Library;
use crate::loading::Loading;
use crate::log::{Log, clock};
use crate::reading_time;
use crate::screens::busy::Busy;
use crate::screens::hardware::Report;
use crate::screens::library::LibraryScreen;
use crate::screens::opening;
use crate::screens::reading::{NOT_OPENABLE, openable};
use crate::screens::registry;
use crate::screens::settings::StorageFree;
use crate::screens::settings::now;
use crate::screens::settings_data::storage_free;
use crate::screens::untested::Untested;
use crate::screens::{Context, Message, Outcome, Place, Refresh, Screen, Shared, Sources, Stats};
use crate::text::Fonts;
use crate::touch::Gesture;

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Touch(Gesture),
    Sleep,
    Wake,
    /// The book list has been read.
    Listed,
    /// The touchscreen can no longer be read.
    InputLost,
    /// A result for the screens.
    Message(Message),
    /// The desktop script has ended.
    Quit,
}

pub trait Device {
    fn show(&mut self, canvas: &Canvas, refresh: Refresh) -> io::Result<()>;
    /// Shows a change that is all inside `area`.
    fn show_area(&mut self, canvas: &Canvas, _area: Rect, refresh: Refresh) -> io::Result<()> {
        self.show(canvas, refresh)
    }
    /// Takes the touchscreen for the app alone, or gives it back.
    fn grab(&mut self, on: bool) -> io::Result<()>;
    /// Called when going to sleep and, before anything is drawn, after waking.
    fn sleeping(&mut self, _on: bool) {}
    /// Whether the Kindle shows its own sleep screen, as those with ads do.
    /// The app then draws none and gives the touchscreen back while asleep.
    fn system_sleeps(&self) -> bool {
        false
    }
    /// Called when the screen is complete and there is nothing to do but wait.
    fn idle(&mut self) {}
    /// Starts the Kindle's sleep timer anew: the reader touched the screen,
    /// which it does not see by itself, or the app means to stay awake longer
    /// than it. It must not wait for anything.
    fn user_active(&mut self) {}
    /// Whether the battery is being charged.
    fn charging(&self) -> bool {
        false
    }
    /// Puts the Kindle to sleep, the time without a touch being over. It must
    /// not wait for anything.
    fn go_to_sleep(&mut self) {}
    /// Whether everything is shown inverted from now on.
    fn set_night(&mut self, _on: bool) {}
    /// Whether the settings ask for "Faster" page turns, not "Clean" ones.
    fn set_faster(&mut self, _on: bool) {}
    /// Returns once the panel has taken the last change, so that the next one
    /// can be written.
    fn wait(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct Limits {
    /// Ends the program after this long without a touch.
    pub idle: Duration,
    /// Ends the program after this long in any case.
    pub total: Duration,
}

impl Default for Limits {
    /// None: the Kindle puts itself to sleep, and a hang is the launcher's to
    /// notice.
    fn default() -> Self {
        Limits {
            idle: Duration::MAX,
            total: Duration::MAX,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    Exit,
    Idle,
    TimeLimit,
    InputLost,
    Quit,
}

pub struct App {
    pub fonts: Fonts,
    pub library: Library,
    pub stats: Stats,
    pub canvas: Canvas,
    pub log: Log,
    pub layout: Layout,
    library_screen: LibraryScreen,
    /// What screens have drawn since the panel was last told, and how to show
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
    /// A book's reading time is being counted.
    timing: bool,
    /// The statistics were looked at for entries to make one.
    tidied: bool,
    /// How long a minute of the time before sleep is: shorter in tests.
    pub minute: Duration,
    /// The time of day, which runs on while the Kindle is suspended.
    pub wall: Box<dyn Fn() -> SystemTime>,
    idle: Idle,
    light: Backlight,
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

struct Press {
    /// When the finger counts as held.
    due: Instant,
    held: bool,
    at: (i32, i32),
}

/// After waking on a Kindle with ads, when its screen may still be drawn over
/// the app's: the page is drawn once more, as KOReader does.
const DRAWN_AGAIN: Duration = Duration::from_secs(3);

/// A Kindle asleep longer than this has hibernated, and its "waking up"
/// banner may be left at the bottom of the page: that part is shown once more,
/// this long after waking, as KOReader does.
const HIBERNATED: Duration = Duration::from_secs(3600);
const BANNER_GONE: Duration = Duration::from_millis(1500);

const MINUTE: Duration = Duration::from_secs(60);

/// Minutes Wi-Fi may search for a network before it is switched off.
const SEARCHES: u32 = 2;

/// How Wi-Fi stands, asked while it may be searching.
struct Searched {
    state: Wifi,
    /// The count of choices when asked.
    asked: u32,
}

/// How long a finger stays still to be a hold.
const HOLD: Duration = Duration::from_millis(600);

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
        Refresh::Full => 3,
    };
    if rank(a) >= rank(b) { a } else { b }
}

impl App {
    pub fn new(fonts: Fonts, library: Library, stats: Stats, log: Log, layout: Layout) -> Self {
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
            timing: false,
            tidied: false,
            light: Backlight::default(),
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
            library,
            stats,
            log,
            canvas: Canvas::new(layout.key.width, layout.key.height),
            layout,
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
            library: &mut self.library,
            stats: &self.stats,
            layout: self.layout,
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
                library: &mut self.library,
                stats: &self.stats,
                layout: self.layout,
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
            library: &mut self.library,
            stats: &self.stats,
            layout: self.layout,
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
        let layout = self.layout;
        let base = self
            .stack
            .iter()
            .rposition(|l| l.screen.area(&layout).is_none());
        self.with_layer(base, |s, canvas, context| s.draw(canvas, context));
        for at in base.map_or(0, |b| b + 1)..self.stack.len() {
            self.stack[at].under.clone_from(&self.canvas.pixels);
            if let Some(area) = self.stack[at].screen.area(&layout) {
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
        self.stats.memory = memory();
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
        // panel, not two that wait for each other.
        let (area, refresh) = match self.unshown.take() {
            Some((other, how)) => (union(Some(other), area), stronger(how, refresh)),
            None => (area, refresh),
        };
        if area == Rect::new(0, 0, self.canvas.width, self.canvas.height) {
            device.show(&self.canvas, refresh)
        } else {
            device.show_area(&self.canvas, area, refresh)
        }
    }

    /// Puts a screen in front.
    fn push(
        &mut self,
        screen: Box<dyn Screen>,
        device: &mut dyn Device,
        refresh: Refresh,
    ) -> io::Result<()> {
        let mut screen = screen;
        let area = screen.area(&self.layout);
        let book = screen.book().is_some();
        let refresh = if book { Refresh::Full } else { refresh };
        self.drop_touches |= book;
        self.stack.push(Layer {
            screen,
            under: Vec::new(),
            covered: area.unwrap_or(Rect::new(0, 0, 0, 0)),
        });
        let Some(area) = area else {
            self.redraw(device, refresh)?;
            return Ok(());
        };
        // What is under it is on the canvas already.
        if let Some(top) = self.stack.last_mut() {
            top.under.clone_from(&self.canvas.pixels);
        }
        self.with_screen(|s, canvas, context| s.draw(canvas, context));
        // One that drew nothing, as with unreadable fonts, would take every
        // touch unseen.
        if self
            .stack
            .last()
            .is_some_and(|top| top.under == self.canvas.pixels)
        {
            self.stack.pop();
            self.log.line("a screen drew nothing and was closed");
            return Ok(());
        }
        self.show_part(device, area, refresh)
    }

    /// Closes the screen in front.
    fn pop(&mut self, device: &mut dyn Device) -> io::Result<()> {
        let Some(mut layer) = self.stack.pop() else {
            return Ok(());
        };
        layer.screen.pause();
        let book_changed = self
            .stack
            .iter_mut()
            .rev()
            .find_map(|l| l.screen.book())
            .is_some_and(|b| b.take_changed());
        let overlay = layer.screen.area(&self.layout).is_some();
        drop(layer.screen);
        if overlay && !book_changed && layer.under.len() == self.canvas.pixels.len() {
            // Put back, not drawn again.
            self.canvas.pixels = layer.under;
            self.show_part(device, layer.covered, Refresh::Partial)
        } else {
            self.redraw(device, Refresh::Partial)?;
            Ok(())
        }
    }

    /// Closes the screen in front and gives its tap to the one under it,
    /// showing only what that leads to.
    fn tap_under(&mut self, x: i32, y: i32, device: &mut dyn Device) -> io::Result<bool> {
        let Some(mut layer) = self.stack.pop() else {
            return Ok(false);
        };
        layer.screen.pause();
        drop(layer.screen);
        let kept = layer.under.len() == self.canvas.pixels.len();
        if kept {
            self.canvas.pixels = layer.under;
        }
        match self.with_screen(|s, _, context| s.tap(x, y, context)) {
            Outcome::Update(refresh) if kept => {
                self.fonts.start_screen();
                let mut areas = self.with_screen(|s, canvas, context| s.update(canvas, context));
                self.fonts.end_screen();
                areas.push(layer.covered);
                self.drawn(areas, refresh);
                Ok(false)
            }
            // A whole screen is drawn and shows the rest.
            outcome @ Outcome::Push(_) => self.apply(outcome, device),
            _ => {
                self.redraw(device, Refresh::Partial)?;
                Ok(false)
            }
        }
    }

    /// Does what a screen asked for. True to end the app.
    fn apply(&mut self, outcome: Outcome, device: &mut dyn Device) -> io::Result<bool> {
        match outcome {
            Outcome::Nothing => {}
            Outcome::Exit => return Ok(true),
            // Drawn once the panel is free, so that of several quick taps
            // only where they end is drawn.
            Outcome::Redraw(refresh @ (Refresh::Page | Refresh::Full)) => {
                let (before, since) = self.pending.unwrap_or((refresh, Instant::now()));
                let full = before == Refresh::Full || refresh == Refresh::Full;
                let refresh = if full { Refresh::Full } else { refresh };
                self.pending = Some((refresh, since));
            }
            Outcome::Redraw(refresh) => {
                let refresh = self.pending.map_or(refresh, |p| p.0);
                self.redraw(device, refresh)?;
            }
            // Shown once no touch is waiting: of presses made while the panel
            // is busy only where they end is shown, all of it in one change.
            Outcome::Update(refresh) => {
                self.fonts.start_screen();
                let areas = self.with_screen(|s, canvas, context| s.update(canvas, context));
                self.fonts.end_screen();
                self.drawn(areas, refresh);
            }
            Outcome::Push(screen) => self.push(screen, device, Refresh::Partial)?,
            Outcome::Replace(screen) => {
                if let Some(layer) = self.stack.pop()
                    && layer.under.len() == self.canvas.pixels.len()
                {
                    self.canvas.pixels = layer.under;
                }
                self.push(screen, device, Refresh::Partial)?;
            }
            Outcome::Open(place) => return self.open_place(place, device),
            Outcome::Read(path) => self.read(&path, false, device)?,
            Outcome::ReadAt(path, at) => {
                self.shared.sources.at = Some(at);
                let read = self.read(&path, false, device);
                self.shared.sources.at = None;
                read?;
            }
            Outcome::ReadWhole(path) => {
                self.pause_screen();
                self.stack.clear();
                self.read(&path, true, device)?;
            }
            Outcome::Back => self.pop(device)?,
            Outcome::Under(x, y) => return self.tap_under(x, y, device),
            Outcome::Home => {
                self.pause_screen();
                self.stack.clear();
                self.redraw(device, Refresh::Partial)?;
            }
        }
        Ok(false)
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

    fn open_place(&mut self, place: Place, device: &mut dyn Device) -> io::Result<bool> {
        let screen = self.above(|_, context| registry::open(place, context));
        if let Some(screen) = screen {
            self.push(screen, device, Refresh::Partial)?;
        }
        Ok(false)
    }

    /// Tells the open book whether its page is in view, and ends the count of
    /// one that was closed.
    fn watch_reading(&mut self, asleep: bool) {
        match self
            .stack
            .iter_mut()
            .rposition(|l| l.screen.book().is_some())
        {
            Some(at) => {
                let visible = !asleep && at + 1 == self.stack.len();
                self.with_layer(Some(at), |s, _, context| s.seen(visible, context));
                self.timing = true;
            }
            None => {
                if std::mem::take(&mut self.timing)
                    && let Some(services) = &self.shared.services
                {
                    // Written in its turn; nobody waits for it.
                    drop(reading_time::close(&services.statistics, now()));
                }
            }
        }
    }

    fn gesture(&mut self, gesture: Gesture, device: &mut dyn Device) -> io::Result<bool> {
        match gesture {
            Gesture::Press { x, y } => {
                self.down = Some((x, y));
                self.press = Some(Press {
                    due: Instant::now() + HOLD,
                    held: false,
                    at: (x, y),
                });
                return Ok(false);
            }
            Gesture::Move { x, y } => {
                return match &mut self.press {
                    Some(press) if press.held => {
                        press.at = (x, y);
                        let outcome = self.with_screen(|s, _, context| s.drag(x, y, context));
                        self.apply(outcome, device)
                    }
                    // It moved before it was held: a swipe, perhaps.
                    _ => {
                        self.press = None;
                        Ok(false)
                    }
                };
            }
            _ => {}
        }
        // The end of a held finger is its lifting, whatever it looks like.
        if let Some(press) = self.press.take().filter(|p| p.held) {
            let (x, y) = match gesture {
                Gesture::Lift { x, y } if (x, y) != (0, 0) => (x, y),
                _ => press.at,
            };
            let outcome = self.with_screen(|s, _, context| s.lift(x, y, context));
            return self.apply(outcome, device);
        }
        let started = Instant::now();
        // From the top edge downwards, anywhere: the quick panel.
        if let Gesture::Swipe { y, dy, .. } = gesture
            && dy > 0
            && y < self.layout.key.height * 8 / 100
            && self.loading.is_none()
            && !self.stack.last().is_some_and(|l| l.screen.is_quick_panel())
        {
            let ended = self.open_place(Place::QuickPanel, device)?;
            let light = self.shared.light.map_or("not known", |_| "known");
            self.log.line(&format!(
                "quick panel shown {} ms after the swipe, light {light}",
                started.elapsed().as_millis()
            ));
            return Ok(ended);
        }
        let travel = match gesture {
            Gesture::Swipe { x, y, dy } => Some(((x, y), (x, y + dy))),
            Gesture::Side { x, y, dx } => Some(((x, y), (x + dx, y))),
            Gesture::Lift { x, y } if (x, y) != (0, 0) => self.down.map(|from| (from, (x, y))),
            _ => None,
        };
        if let Some((from, to)) = travel
            && let Some(outcome) = self.with_screen(|s, _, context| s.slide(from, to, context))
        {
            return self.apply(outcome, device);
        }
        let outcome = match gesture {
            Gesture::Tap { x, y } => {
                self.stats.touch = Some((x, y));
                let layout = self.layout;
                let outside = self
                    .stack
                    .last()
                    .and_then(|top| top.screen.area(&layout))
                    .is_some_and(|area| !area.contains(x, y));
                match self.with_screen(|s, _, context| s.tap(x, y, context)) {
                    // Every screen over another can be left this way.
                    Outcome::Nothing if outside => Outcome::Back,
                    outcome => outcome,
                }
            }
            Gesture::Swipe { dy, .. } => self.with_screen(|s, _, context| s.swipe(dy, context)),
            Gesture::Side { dx, .. } => self.with_screen(|s, _, context| s.side(dx, context)),
            // Lifted before the app saw that it was held.
            Gesture::Hold { x, y } => {
                let held = self.with_screen(|s, _, context| s.hold(x, y, context));
                if self.apply(held, device)? {
                    return Ok(true);
                }
                self.with_screen(|s, _, context| s.lift(x, y, context))
            }
            Gesture::Press { .. } | Gesture::Move { .. } | Gesture::Lift { .. } => Outcome::Nothing,
        };
        let scrolled = matches!(gesture, Gesture::Swipe { .. })
            && matches!(outcome, Outcome::Redraw(Refresh::Partial));
        let ended = self.apply(outcome, device)?;
        if scrolled {
            let took = started.elapsed().as_millis() as u64;
            self.stats.scroll_ms = Some(took);
            self.log.line(&format!("scroll {took} ms"));
        }
        Ok(ended)
    }

    /// The finger has been still long enough.
    fn hold_due(&mut self, device: &mut dyn Device) -> io::Result<bool> {
        let Some(press) = &mut self.press else {
            return Ok(false);
        };
        if press.held || Instant::now() < press.due {
            return Ok(false);
        }
        press.held = true;
        let (x, y) = press.at;
        let outcome = self.with_screen(|s, _, context| s.hold(x, y, context));
        self.apply(outcome, device)
    }

    /// Gives a result from another thread to the screens.
    fn message(&mut self, message: &Message, device: &mut dyn Device) -> io::Result<bool> {
        // What the Kindle says is kept, whoever is there to hear it.
        let report = message.0.downcast_ref::<Report>();
        let wifi = self.shared.wifi;
        if let Some(report) = report {
            self.shared.note(report);
        }
        if let Some(found) = message.0.downcast_ref::<Searched>() {
            self.searched(found);
        }
        if let Some(free) = message.0.downcast_ref::<StorageFree>() {
            self.shared.storage_free = Some(free.0.clone());
        }
        let mut outcome = Outcome::Nothing;
        for at in [None].into_iter().chain((0..self.stack.len()).map(Some)) {
            let answer = self.with_layer(at, |s, _, context| s.event(message.0.as_ref(), context));
            // Only the screen in front may change what is shown.
            if at == self.stack.len().checked_sub(1) {
                outcome = answer;
            } else if let (Some(at), Outcome::Replace(screen)) = (at, answer) {
                // A book can finish opening under the quick panel. It takes
                // its place there, and shows once the panel closes.
                self.stack[at].screen = screen;
                if let Some(above) = self.stack.get_mut(at + 1) {
                    above.under.clear();
                }
            }
        }
        let exit = self.apply(outcome, device)?;
        if self.shared.wifi != wifi {
            self.show_wifi(device)?;
        }
        Ok(exit)
    }

    /// Draws the status line again where one is in view.
    fn show_wifi(&mut self, device: &mut dyn Device) -> io::Result<()> {
        if let Some(top) = self.stack.last_mut()
            && top.screen.is_quick_panel()
        {
            // What lies under the panel is drawn again when it closes.
            top.under.clear();
            return Ok(());
        }
        if self.pending.is_some() || self.loading.is_some() {
            return Ok(());
        }
        let height = self.layout.scale(crate::screens::STATUS);
        let line = Rect::new(0, 0, self.layout.key.width, height);
        let length = (self.layout.key.width * height) as usize;
        let before = self.canvas.pixels[..length].to_vec();
        self.compose();
        if self.canvas.pixels[..length] != before {
            self.show_part(device, line, Refresh::Partial)?;
        }
        Ok(())
    }

    /// Until when what is under way wants the Kindle awake: something that
    /// sleep would break.
    fn wants_awake(&self, now: Instant) -> Option<Instant> {
        let touched = self.idle.last_touch();
        let busy = self.loading.is_some()
            || self.library.shelf.control().is_some()
            || (self.shared.services.as_ref()).is_some_and(Services::network_busy);
        let busy = busy.then(|| touched + self.minute * idle::LIMIT);
        (self.stack.iter())
            .filter_map(|l| l.screen.stays_awake(touched, self.minute))
            .chain(busy)
            .filter(|&until| now < until)
            .max()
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

    /// When to see next whether Wi-Fi has found a network: once a minute
    /// while it is on.
    fn search_due(&self) -> Option<Instant> {
        let shared = &self.shared;
        let wanted = shared.settings.wifi_stop_searching && shared.tools.is_some();
        let from = shared.searching_since.max(Some(self.looked));
        (wanted && shared.wifi_may_search())
            .then(|| from.map(|at| at + self.minute))
            .flatten()
    }

    /// Whether something is under way that needs Wi-Fi to stay as it is.
    fn wifi_needed(&self) -> bool {
        self.wants_awake(Instant::now()).is_some()
            || self.stack.iter().any(|l| l.screen.needs_wifi())
    }

    /// Asks how the search for a network goes, off the event loop.
    fn search_look(&mut self) {
        let now = Instant::now();
        if self.search_due().is_none_or(|due| now < due) {
            return;
        }
        self.looked = now;
        let Some(tools) = self.shared.tools.clone() else {
            return;
        };
        if self.wifi_needed() {
            self.shared.search_anew();
        } else if tools.linked() {
            self.shared.searching_since = None;
        } else {
            let (post, asked) = (self.shared.post.clone(), self.shared.changes);
            // Without a thread it is left as it is.
            let _ = std::thread::Builder::new()
                .name("wifi".into())
                .spawn(move || {
                    if let Some(state) = tools.wifi() {
                        post.send(Searched { state, asked });
                    }
                });
        }
    }

    /// Takes what was asked: after 2 minutes without a network Wi-Fi is
    /// switched off.
    fn searched(&mut self, found: &Searched) {
        // Chosen since, or no longer the question.
        if found.asked != self.shared.changes || self.search_due().is_none() {
            return;
        }
        match found.state {
            Wifi::Off => self.shared.note(&Report::done(Wifi::Off)),
            Wifi::Connected { .. } => self.shared.searching_since = None,
            _ if self.wifi_needed() => self.shared.search_anew(),
            _ => match self.shared.searching_since {
                // Lost, or never there: the 2 minutes start.
                None => self.shared.search_anew(),
                Some(since) if since.elapsed() >= self.minute * SEARCHES => {
                    self.log
                        .line(&format!("no network, Wi-Fi off at {}", clock()));
                    self.shared.stop_searching();
                }
                Some(_) => {}
            },
        }
    }

    /// Switches off the Wi-Fi that was switched on here and is not used.
    fn wifi_due(&mut self) {
        let now = Instant::now();
        let due = self.shared.wifi_off_at(self.minute);
        if due.is_some_and(|due| now >= due) {
            if self.wants_awake(now).is_some() {
                self.shared.network_in_use();
            } else {
                self.log.line(&format!("Wi-Fi unused, off at {}", clock()));
                self.shared.switch_wifi_off();
            }
        }
    }

    /// Reads the link, which costs one small file.
    fn read_link(&mut self) {
        if let Some(tools) = &self.shared.tools {
            self.shared.wifi = tools.linked();
        }
    }

    /// Asks the Kindle for what screens show of it, off the event loop: after
    /// the first screen and after waking.
    fn ask_kindle(&self) {
        let key = self.layout.key;
        self.shared.prepare_sleep(key.width, key.height);
        let Some(tools) = self.shared.tools.clone() else {
            return;
        };
        let post = self.shared.post.clone();
        let changes = self.shared.changes;
        let data = self.shared.sources.data.clone();
        tools.check_wifi(&post, changes);
        // Without a thread the screens ask when they open.
        let _ = std::thread::Builder::new().spawn(move || {
            tools.report_light(&post, changes);
            let place = data.as_deref().unwrap_or(std::path::Path::new("."));
            if let Some(free) = storage_free(place) {
                post.send(StorageFree(free));
            }
        });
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
            self.stats.full_ms = Some(took);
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
        self.stats.first_screen_ms = Some(took);
        self.stats.start_ms = launch_ms.map(|before| before + took);
        self.log.line(&format!(
            "first screen {took} ms, from the launcher's start {:?} ms, {}, {} books",
            self.stats.start_ms,
            self.stats.memory,
            self.library.books.len()
        ));
        Ok(())
    }

    /// Shows the waiting text, or brings its count up to date.
    fn announce(&mut self, device: &mut dyn Device) -> io::Result<()> {
        let Some(loading) = &mut self.loading else {
            return Ok(());
        };
        if !loading.update() {
            return Ok(());
        }
        if !std::mem::replace(&mut loading.shown, true) {
            self.redraw(device, Refresh::Partial)?;
            return Ok(());
        }
        let mut context = Context {
            fonts: &mut self.fonts,
            library: &mut self.library,
            stats: &self.stats,
            layout: self.layout,
            shared: &mut self.shared,
            book: None,
        };
        let lines = loading.screen.draw_lines(&mut self.canvas, &mut context);
        device.show_area(&self.canvas, lines, Refresh::Partial)
    }

    /// Opens a book. The tap is answered at once, and an opening screen is
    /// shown only if it takes long.
    fn read(&mut self, path: &Path, whole: bool, device: &mut dyn Device) -> io::Result<()> {
        // Said at once, without trying.
        if !openable(path) {
            self.log.line("not opened: kind");
            let screen = Box::new(Busy::failure(NOT_OPENABLE));
            return self.push(screen, device, Refresh::Partial);
        }
        let index = self.library.books.iter().position(|b| b == path);
        // Only what the library has: nothing is unpacked here.
        let info = index.map(|i| self.library.name_only(i));
        let authors = info
            .as_ref()
            .map_or_else(String::new, |i| i.authors.clone());
        let title = match info {
            Some(info) => info.title,
            None => path
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let started = Instant::now();
        let mut sources = self.shared.sources.clone();
        if whole {
            sources.preparer = None;
        }
        let mut opening = opening::start(
            path.to_owned(),
            title.clone(),
            sources,
            self.shared.settings.clone(),
            self.layout,
            self.shared.post.clone(),
        );
        self.fonts.start_screen();
        let mut context = Context {
            fonts: &mut self.fonts,
            library: &mut self.library,
            stats: &self.stats,
            layout: self.layout,
            shared: &mut self.shared,
            book: None,
        };
        let lines = opening.draw_lines(&mut self.canvas, &mut context);
        self.fonts.end_screen();
        self.show_part(device, lines, Refresh::Fast)?;
        // With nobody to tell it later, it is waited for.
        let patience = if self.shared.post.is_set() {
            opening::UNNOTICED
        } else {
            Duration::MAX
        };
        match opening.wait(patience) {
            Some(Ok(book)) => self.push(book, device, Refresh::Full)?,
            Some(Err(why)) => {
                self.log.line(&format!("not opened: {why}"));
                self.push(Box::new(Busy::failure(why)), device, Refresh::Partial)?;
            }
            None => {
                // Only now is a cover worth looking for.
                let mut context = Context {
                    fonts: &mut self.fonts,
                    library: &mut self.library,
                    stats: &self.stats,
                    layout: self.layout,
                    shared: &mut self.shared,
                    book: None,
                };
                opening.find_cover(path, authors, &mut context);
                opening.count(self.shared.post.clone());
                self.push(Box::new(opening), device, Refresh::Partial)?;
            }
        }
        self.log.line(&format!(
            "opening {} ms, {}",
            started.elapsed().as_millis(),
            memory()
        ));
        Ok(())
    }

    /// After a book has appeared: a second tap made while it was opening is
    /// not for its first page.
    fn drop_queued_touches(&mut self, events: &Receiver<Event>, deferred: &mut Option<Event>) {
        if !std::mem::take(&mut self.drop_touches) {
            return;
        }
        while deferred.is_none() {
            match events.try_recv() {
                Ok(Event::Touch(_)) => {}
                Ok(other) => *deferred = Some(other),
                Err(_) => break,
            }
        }
    }

    /// Tells the launcher's guard that work is under way, or that it is over.
    /// It restores the Kindle if the same work never ends.
    fn beat(&mut self, working: bool) {
        if let Some(file) = &self.beat {
            self.beats += 1;
            let mark = if working {
                format!("{}\n", self.beats)
            } else {
                String::new()
            };
            // Without it only the guard's check for a hang is lost.
            let _ = std::fs::write(file, mark);
        }
    }

    /// Once in a run, asks for the statistics' entries of one book to be made
    /// one; they are looked at only if that was never done.
    fn tidy_statistics(&mut self) {
        if std::mem::replace(&mut self.tidied, true) {
            return;
        }
        let sources = &self.shared.sources;
        if let (Some(services), Some(data)) = (&self.shared.services, &sources.data)
            && reading_data::import::is_done(data)
        {
            drop(reading_time::merge_duplicates(
                &services.statistics,
                data.clone(),
            ));
        }
    }

    /// Writes what the screens must not lose.
    fn pause_screen(&mut self) {
        for layer in &mut self.stack {
            layer.screen.pause();
        }
    }

    /// Runs until something ends the program. `started` is when it began, and
    /// `launch_ms` how long the launcher had taken before that.
    pub fn run(
        &mut self,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        limits: Limits,
        started: Instant,
        launch_ms: Option<u64>,
    ) -> io::Result<Ended> {
        let result = self.serve(device, events, limits, started, launch_ms);
        self.light.back();
        self.pause_screen();
        self.beat(false);
        let _ = device.wait();
        // Whatever happened, the touchscreen goes back.
        let _ = device.grab(false);
        result
    }

    /// Puts the frontlight out, the first thing on the way to sleep.
    fn light_out(&mut self, since: Instant) {
        let data = self.shared.sources.data.clone();
        if let Some(tools) = &self.shared.tools
            && self.light.out(&tools.backlight, data.as_deref())
        {
            let ms = since.elapsed().as_millis();
            self.log.line(&format!("light out after {ms} ms"));
        }
    }

    /// Takes the panel off the stack without showing anything: the sleep
    /// picture or the next page goes over it.
    fn close_unseen(&mut self) {
        if std::mem::take(&mut self.closing)
            && let Some(mut layer) = self.stack.pop()
        {
            layer.screen.pause();
            if layer.under.len() == self.canvas.pixels.len() {
                self.canvas.pixels = layer.under;
            }
        }
    }

    /// Reads the zone to tell the time and the days by.
    fn use_zone(&mut self) {
        let place = self.shared.settings.use_zone();
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let minutes = self.shared.settings.offset_minutes(now);
        self.log
            .line(&format!("time zone: {place}, {minutes} minutes east"));
    }

    fn serve(
        &mut self,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        limits: Limits,
        started: Instant,
        launch_ms: Option<u64>,
    ) -> io::Result<Ended> {
        device.grab(true)?;
        self.shared.system_sleeps = device.system_sleeps();
        self.use_zone();
        self.read_link();
        // While the list is being read, the launcher's words stay up for a moment.
        if self.loading.is_none() {
            self.first_screen(device, started, launch_ms)?;
            self.ask_kindle();
        }

        let mut touched = Instant::now();
        self.idle = Idle::new(self.minute, touched);
        self.looked = touched;
        self.shared.search_anew();
        let mut asleep = false;
        // When to draw once more after waking.
        let mut again: Option<Instant> = None;
        // When the Kindle went to sleep, and when to show the bottom of the
        // page once more after a long one.
        let mut slept: Option<SystemTime> = None;
        let mut banner: Option<Instant> = None;
        // Results that came while asleep, for after waking.
        let mut kept = Vec::new();
        // An event met while throwing touches away.
        let mut deferred = None;
        loop {
            if self.hold_due(device)? {
                return Ok(Ended::Exit);
            }
            if started.elapsed() >= limits.total {
                return Ok(Ended::TimeLimit);
            }
            if !asleep && touched.elapsed() >= limits.idle {
                return Ok(Ended::Idle);
            }
            if self.pending.is_some() || self.unshown.is_some() {
                let mut next = deferred.take().or_else(|| events.try_recv().ok());
                if next.is_none() {
                    // Taps made while the panel is busy are taken first.
                    device.wait()?;
                    next = events.try_recv().ok();
                }
                let another = matches!(next, Some(Event::Touch(_)));
                deferred = next;
                if !another {
                    self.flush(device)?;
                    continue;
                }
            }
            if again.is_some_and(|due| Instant::now() >= due) {
                again = None;
                self.redraw(device, Refresh::Full)?;
            }
            if self.light.due.is_some_and(|due| Instant::now() >= due) {
                self.light.back();
                // The Kindle did not go to sleep.
                if std::mem::take(&mut self.closing) {
                    self.pop(device)?;
                }
            }
            if banner.is_some_and(|due| Instant::now() >= due) {
                banner = None;
                let (width, height) = (self.canvas.width, self.canvas.height);
                let tenth = (height + 9) / 10;
                let bottom = Rect::new(0, height - tenth, width, tenth);
                self.show_part(device, bottom, Refresh::Partial)?;
            }
            if !asleep {
                self.idle_due(device);
                self.wifi_due();
                self.search_look();
            }
            self.watch_reading(asleep);
            let busy = !asleep && self.with_screen(|s, _, _| s.busy());
            self.beat(busy);
            let event = if let Some(event) = deferred.take() {
                Some(event)
            } else if busy {
                match events.try_recv() {
                    Ok(event) => Some(event),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return Ok(Ended::Quit),
                }
            } else {
                let rest = (!asleep)
                    .then(|| self.with_screen(|s, _, _| s.resting()))
                    .flatten();
                self.rest = rest.map(|wait| self.rest.unwrap_or_else(|| Instant::now() + wait));
                if !asleep {
                    // After the screen is shown, so that it delays nothing.
                    // Not while charging, when it causes trouble: the timer
                    // is then reset only if it would end too soon.
                    if std::mem::take(&mut self.used)
                        && !device.charging()
                        && self.idle.touch_reset(Instant::now())
                    {
                        device.user_active();
                    }
                    // Not complete while something waits for the finger.
                    if self.rest.is_none() {
                        device.idle();
                    }
                    // Off the way to the first screen, and once KOReader's
                    // data has been taken over.
                    if self.loading.is_none() {
                        self.tidy_statistics();
                    }
                }
                let total = limits.total.saturating_sub(started.elapsed());
                let mut wait = if asleep {
                    total
                } else {
                    total.min(limits.idle.saturating_sub(touched.elapsed()))
                };
                if let Some(loading) = self.loading.as_ref().filter(|_| !asleep) {
                    wait = wait.min(loading.due.saturating_duration_since(Instant::now()));
                }
                if let Some(press) = self.press.as_ref().filter(|p| !p.held && !asleep) {
                    wait = wait.min(press.due.saturating_duration_since(Instant::now()));
                }
                for due in [again, banner].into_iter().flatten() {
                    wait = wait.min(due.saturating_duration_since(Instant::now()));
                }
                if let Some(due) = self.light.due {
                    wait = wait.min(due.saturating_duration_since(Instant::now()));
                }
                if let Some(due) = self.rest {
                    wait = wait.min(due.saturating_duration_since(Instant::now()));
                }
                if !asleep {
                    let after = self.shared.settings.sleep_after_minutes;
                    let due = [
                        self.idle.sleep_at(after),
                        self.idle.keep_at(after),
                        self.shared.wifi_off_at(self.minute),
                        self.search_due(),
                    ];
                    for due in due.into_iter().flatten() {
                        wait = wait.min(due.saturating_duration_since(Instant::now()));
                    }
                }
                match events.recv_timeout(wait) {
                    Ok(event) => Some(event),
                    Err(RecvTimeoutError::Timeout) => {
                        let due = |l: &Loading| Instant::now() >= l.due;
                        if !asleep && self.loading.as_ref().is_some_and(due) {
                            self.announce(device)?;
                        }
                        if self.rest.is_some_and(|due| Instant::now() >= due) {
                            self.rest = None;
                            self.fonts.start_screen();
                            let areas =
                                self.with_screen(|s, canvas, context| s.rested(canvas, context));
                            self.fonts.end_screen();
                            self.drawn(areas, Refresh::Partial);
                        }
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return Ok(Ended::Quit),
                }
            };
            let Some(event) = event else {
                // Nothing to answer: one more cover or page. What was drawn is
                // shown once all of it is there.
                self.fonts.start_screen();
                let (areas, done) = self.with_screen(|s, canvas, context| {
                    let areas = s.work(canvas, context);
                    (areas, s.ready() || !s.busy())
                });
                for area in areas {
                    self.dirty = Some(union(self.dirty, area));
                }
                if done && let Some(area) = self.dirty.take() {
                    self.show_part(device, area, Refresh::Partial)?;
                    self.stats.memory = memory();
                    self.log
                        .line(&format!("covers shown, {}", self.stats.memory));
                }
                continue;
            };
            self.beat(true);
            match event {
                Event::Quit => return Ok(Ended::Quit),
                Event::InputLost => return Ok(Ended::InputLost),
                Event::Listed => {
                    let listed = self.loading.as_ref().and_then(|l| l.take(Duration::ZERO));
                    if let Some(library) = listed {
                        if let Some(warning) = self.loading.as_ref().and_then(Loading::warning) {
                            self.start_with(Box::new(Busy {
                                message: warning.into(),
                                detail: String::new(),
                                close: true,
                            }));
                        }
                        self.library = library;
                        self.loading = None;
                        // Asleep, the screen is drawn on waking.
                        if !asleep {
                            self.first_screen(device, started, launch_ms)?;
                        }
                        self.ask_kindle();
                    }
                }
                Event::Sleep if !asleep => {
                    let began = Instant::now();
                    self.light_out(began);
                    self.log.line(&format!("sleep at {}", clock()));
                    asleep = true;
                    again = None;
                    banner = None;
                    slept = Some((self.wall)());
                    self.press = None;
                    self.pause_screen();
                    // Before the sleep picture, which may show the figures.
                    self.watch_reading(true);
                    if let Some(services) = self.shared.services.as_ref().filter(|_| self.timing) {
                        drop(reading_time::sleep(&services.statistics, now()));
                    }
                    self.close_unseen();
                    let system = device.system_sleeps();
                    let drawn = !system && self.above(crate::screens::sleep::picture);
                    if drawn {
                        device.set_night(self.shared.settings.night_mode);
                        device.set_faster(self.shared.settings.faster_refresh);
                        device.show(&self.canvas, Refresh::Full)?;
                        device.wait()?;
                    }
                    for layer in &mut self.stack {
                        layer.screen.release();
                    }
                    self.shared.release();
                    // With the app's own picture up, the touchscreen stays the
                    // app's: touches must not reach what is paused behind it.
                    if system {
                        device.grab(false)?;
                    }
                    device.sleeping(true);
                    let whose = if system { "the Kindle's" } else { "own" };
                    self.log.line(&format!(
                        "asleep after {} ms, {whose} screen",
                        began.elapsed().as_millis()
                    ));
                }
                Event::Wake if asleep => {
                    let began = Instant::now();
                    self.log.line(&format!("wake at {}", clock()));
                    asleep = false;
                    device.sleeping(false);
                    // Touches made on the sleep screen are not for the app.
                    let mut next = events.try_recv();
                    while matches!(next, Ok(Event::Touch(_))) {
                        next = events.try_recv();
                    }
                    match next {
                        // Asleep again before anything was drawn.
                        Ok(Event::Sleep) => {
                            self.light_out(began);
                            asleep = true;
                            device.sleeping(true);
                            continue;
                        }
                        Ok(Event::InputLost) => return Ok(Ended::InputLost),
                        // Its turn comes once the screen is back.
                        other => deferred = other.ok(),
                    }
                    device.grab(true)?;
                    touched = Instant::now();
                    self.idle.woke(touched);
                    // Travel, or the change of the clocks.
                    self.use_zone();
                    self.shared.search_anew();
                    self.read_link();
                    self.redraw(device, Refresh::Full)?;
                    // The page first, then the light.
                    self.light.due = Some(Instant::now() + self.minute / 100);
                    self.ask_kindle();
                    again = device.system_sleeps().then(|| Instant::now() + DRAWN_AGAIN);
                    // A clock set back meanwhile gives no time asleep, and
                    // no second look.
                    let asleep_for = slept
                        .take()
                        .and_then(|at| (self.wall)().duration_since(at).ok());
                    let hibernated = asleep_for.is_some_and(|time| time > HIBERNATED);
                    banner = (hibernated && !device.system_sleeps())
                        .then(|| Instant::now() + BANNER_GONE);
                    self.log.line(&format!(
                        "page back after {} ms",
                        began.elapsed().as_millis()
                    ));
                    for message in kept.drain(..) {
                        if self.message(&message, device)? {
                            return Ok(Ended::Exit);
                        }
                    }
                }
                // Woken before it slept at all.
                Event::Wake => {
                    self.light.back();
                    if std::mem::take(&mut self.closing) {
                        self.pop(device)?;
                    }
                }
                Event::Message(message) if asleep => kept.push(message),
                Event::Message(message) => {
                    if self.message(&message, device)? {
                        return Ok(Ended::Exit);
                    }
                    self.drop_queued_touches(events, &mut deferred);
                }
                // Nothing on screen yet to have touched.
                Event::Touch(_) if self.loading.as_ref().is_some_and(|l| !l.shown) => {}
                Event::Touch(gesture) if !asleep => {
                    touched = Instant::now();
                    self.idle.touched(touched);
                    self.used = true;
                    // Touched while waiting for sleep: lit again at once.
                    self.light.back();
                    self.closing = false;
                    if self.gesture(gesture, device)? {
                        return Ok(Ended::Exit);
                    }
                    if std::mem::take(&mut self.shared.sleep_asked) {
                        self.light_out(touched);
                        self.closing = true;
                        // Within some seconds it sleeps, or is taken not to.
                        self.light.due = Some(Instant::now() + self.minute / 12);
                    }
                    self.drop_queued_touches(events, &mut deferred);
                }
                _ => {}
            }
        }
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
