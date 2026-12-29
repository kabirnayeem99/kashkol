//! What every screen can reach besides its own state: settings, workers, the
//! `ui` crate's fonts, the book being read and a way to post results from
//! another thread.

use crate::screens::wifi::Seen;
use crate::text::Fonts;
use crate::wifi::Radio;
use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use kashkol_engine::{Chapter, Document, PageStyle};
use kashkol_services::Workers;
use reading_data::{AppSettings, Loaded, SleepScreen};
use ui::quick::Wifi;

use crate::ahead::LayoutAhead;
use crate::app::Event;
use crate::canvas::{Canvas, Rect};
use crate::light_line::LightLine;
use crate::screens::hardware::{Report, Tools};
use crate::screens::pages::BookPageFit;
use crate::screens::settings_data::LIGHT_MAX;
use crate::settings::Writer;
use crate::sleep_pictures::{PreparedSleepPicture, SleepPictureRequest};

/// How long a search may hold its first picture back: as long as a short one
/// takes.
const SEARCH_WAIT: Duration = Duration::from_millis(250);
/// The bars of the Wi-Fi sign at full.
const ALL_BARS: u8 = 3;
/// Minutes without use of the network after which Wi-Fi is switched off.
const WIFI_UNUSED: u32 = 10;

/// Where things are on this device.
#[derive(Clone, Debug, Default)]
pub struct Sources {
    pub fonts: PathBuf,
    /// For laid out books.
    pub cache: Option<PathBuf>,
    /// Kashkol's data folder, for places and highlights. Nothing is kept until
    /// KOReader's data has been taken over into it.
    pub data: Option<PathBuf>,
    /// The app's own settings file.
    pub settings: Option<PathBuf>,
    /// The program that lays a book out in a second process. Without it books
    /// are only opened whole.
    pub preparer: Option<PathBuf>,
    /// The place to show the next book at instead of where it was left, as
    /// for a highlight. That alone is no progress: the saved place stays
    /// until a page is turned.
    pub at: Option<String>,
}

/// A result from another thread, given to [`crate::screens::Screen::event`].
pub struct Message(pub Box<dyn Any + Send>);

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Message")
    }
}

/// No two messages are the same.
impl PartialEq for Message {
    fn eq(&self, _: &Message) -> bool {
        false
    }
}

impl Eq for Message {}

/// The message sent when one of [`Workers`] has an answer to take.
pub struct WorkerAnswered;

/// Sends results from any thread to the screens.
#[derive(Clone, Default)]
pub struct Post(Option<Sender<Event>>);

impl Post {
    pub fn new(events: Sender<Event>) -> Post {
        Post(Some(events))
    }

    /// Whether there is anyone to send to.
    pub fn is_set(&self) -> bool {
        self.0.is_some()
    }

    pub fn send<T: Any + Send>(&self, result: T) {
        if let Some(events) = &self.0 {
            // Nobody is left to tell once the app has ended.
            let _ = events.send(Event::Message(Message(Box::new(result))));
        }
    }
}

/// The app's pixels while the `ui` crate has them. They come back also when
/// drawing panics.
struct Lent<'a> {
    theirs: ui::canvas::Canvas,
    ours: &'a mut Canvas,
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        self.ours.pixels = std::mem::take(&mut self.theirs.pixels);
        // Never short of the screen, whatever was done with them.
        let size = self.ours.width as usize * self.ours.height as usize;
        self.ours.pixels.resize(size, crate::canvas::WHITE);
    }
}

/// Draws with the `ui` crate onto the app's canvas.
pub fn draw_with_ui<T>(
    canvas: &mut Canvas,
    fonts: &mut Fonts,
    draw: impl FnOnce(&mut ui::canvas::Canvas, &mut Fonts) -> T,
) -> T {
    let mut lent = Lent {
        theirs: ui::canvas::Canvas::over(
            std::mem::take(&mut canvas.pixels),
            canvas.width as u32,
            canvas.height as u32,
        ),
        ours: canvas,
    };
    draw(&mut lent.theirs, fonts)
}

/// A time and a charge to show instead of the Kindle's, for pictures.
#[derive(Clone, Copy, Debug)]
pub struct Fixed {
    pub time: i64,
    pub battery: Option<(u32, bool)>,
}

#[derive(Default)]
pub struct Shared {
    /// The next books, laid out before they are opened.
    pub ahead: LayoutAhead,
    pub fixed: Option<Fixed>,
    pub sources: Sources,
    pub settings: AppSettings,
    pub workers: Option<Workers>,
    /// The SSH server; none where it cannot be run.
    pub ssh: Option<kashkol_services::Ssh>,
    /// Whether Wi-Fi is on. Nothing uses the network while it is not.
    pub wifi: bool,
    /// The programs that ask the Kindle; none where there is no Kindle.
    pub tools: Option<Tools>,
    /// KOReader's folder, whose pictures can be slept on. The storage that
    /// can be looked through is the folder it lies in.
    pub koreader: Option<PathBuf>,
    /// The sleep picture made ready.
    pub next_sleep: PreparedSleepPicture,
    /// The light, the Wi-Fi and the free space as last known.
    pub light: Option<u8>,
    light_line: Option<LightLine>,
    pub wifi_state: Option<Wifi>,
    pub storage_free: Option<String>,
    /// How often the light or the Wi-Fi was chosen here: an answer to a
    /// question asked before that is out of date.
    pub changes: u32,
    /// Set when Wi-Fi was switched on from Kashkol: when the network was last
    /// used since. Only then is it switched off again.
    wifi_ours: Option<Instant>,
    /// Since when Wi-Fi has been on without a network; none while connected.
    pub searching_since: Option<Instant>,
    /// Whether Wi-Fi was on when Kashkol started, once the Kindle has said.
    wifi_at_start: Option<bool>,
    /// Switched off here as no known network was near.
    pub wifi_paused: bool,
    /// The panel's sleep button was tapped.
    pub sleep_asked: bool,
    /// The Kindle shows its own sleep screen, so the app's is never seen.
    pub system_sleeps: bool,
    pub post: Post,
    writer: Writer,
    /// How long a search in a book may hold its first picture back.
    pub search_wait: Duration,
    /// The programs the Wi-Fi page asks, what it saw last and the bars of the
    /// network in use, 0 while not known.
    pub radio: Radio,
    pub wifi_seen: Option<Seen>,
    pub wifi_bars: u8,
}

impl Shared {
    pub fn new(sources: Sources) -> Shared {
        Shared {
            settings: load_settings(&sources),
            sources,
            search_wait: SEARCH_WAIT,
            ..Shared::default()
        }
    }

    /// The signal to draw, of 3; all of them while it is not known.
    pub fn bars(&self) -> u8 {
        match self.wifi_bars {
            0 => ALL_BARS,
            bars => bars.min(ALL_BARS),
        }
    }

    /// Whether what the Kindle said still holds.
    pub fn accepts(&self, report: &Report) -> bool {
        report.asked.is_none_or(|asked| asked == self.changes)
    }

    /// Wi-Fi was switched on or off here; `was` is how it stood before. One
    /// that was on already stays the Kindle's.
    pub fn wifi_chosen(&mut self, on: bool, was: Wifi) {
        self.first_seen(was);
        // Back on after it was stopped here: the Kindle's own again.
        let restoring = self.wifi_paused && self.wifi_at_start == Some(true);
        match (on, was) {
            (true, _) if restoring => self.wifi_ours = None,
            (true, Wifi::Off) => self.wifi_ours = Some(Instant::now()),
            (true, _) => self.network_in_use(),
            (false, _) => self.wifi_ours = None,
        }
        if !on {
            self.ssh_stop();
        }
        // Chosen by hand: nothing is left to put right.
        self.wifi_paused = false;
        if let Some(note) = self.wifi_note() {
            let _ = std::fs::remove_file(note);
        }
        if on {
            self.search_anew();
        }
    }

    fn first_seen(&mut self, wifi: Wifi) {
        if self.wifi_at_start.is_none() && wifi != Wifi::Unknown {
            self.wifi_at_start = Some(wifi != Wifi::Off);
        }
    }

    /// The count towards stopping the search for a network starts again.
    pub fn search_anew(&mut self) {
        self.searching_since = Some(Instant::now());
    }

    /// Whether Wi-Fi is on, as far as is known, so that it may be searching.
    pub fn wifi_may_search(&self) -> bool {
        let state = self.wifi_state;
        self.wifi || state.is_some_and(|s| !matches!(s, Wifi::Off | Wifi::TurningOff))
    }

    /// Where it is noted that Wi-Fi is to be on again after Kashkol: the
    /// launcher does that, also after a crash.
    fn wifi_note(&self) -> Option<PathBuf> {
        Some(self.sources.data.as_ref()?.join("wifi-off"))
    }

    /// Switches off Wi-Fi that finds no network, also one that was on before.
    pub fn stop_searching(&mut self) {
        if self.wifi_at_start == Some(true)
            && let Some(note) = self.wifi_note()
        {
            // Without the note it is not switched off: it could not be put back.
            let _ = note.parent().map(std::fs::create_dir_all);
            if std::fs::write(note, "").is_err() {
                return;
            }
        }
        self.wifi_paused = true;
        self.searching_since = None;
        self.wifi = false;
        self.switch_wifi_off();
        self.wifi_state = Some(Wifi::Off);
    }

    /// The network is being used: Wi-Fi is not switched off for a while.
    pub fn network_in_use(&mut self) {
        if let Some(at) = &mut self.wifi_ours {
            *at = Instant::now();
        }
    }

    /// When Wi-Fi is to be switched off as unused, with minutes this long.
    pub fn wifi_off_at(&self, minute: Duration) -> Option<Instant> {
        let ours = self
            .wifi_ours
            .filter(|_| self.settings.wifi_off_after_use)?;
        // A server that is on is a use of the network.
        if self.ssh_may_run() {
            return None;
        }
        Some(ours + minute * WIFI_UNUSED)
    }

    /// Switches the unused Wi-Fi off, off the event loop; the report that
    /// follows has the icons drawn again.
    pub fn switch_wifi_off(&mut self) {
        self.wifi_ours = None;
        self.ssh_stop();
        let Some(tools) = self.tools.clone() else {
            return;
        };
        self.changes += 1;
        let post = self.post.clone();
        // Without a thread it stays on.
        let _ = thread::Builder::new()
            .name("wifi".into())
            .spawn(move || tools.wifi_off(&post));
    }

    /// Remembers what the Kindle said.
    pub fn note(&mut self, report: &Report) {
        if !self.accepts(report) {
            return;
        }
        if let Some(light) = report.light {
            let light = light.min(LIGHT_MAX as u8);
            self.light = Some(light);
            self.remember_light(light);
        }
        if let Some(Wifi::Connected { bars, .. }) = report.wifi {
            self.wifi_bars = bars;
        }
        if let Some(wifi) = report.wifi {
            if wifi == Wifi::Off {
                self.ssh_stop();
            }
            self.first_seen(wifi);
            self.wifi_state = Some(wifi);
            self.wifi = matches!(wifi, Wifi::Connected { .. });
        }
    }

    pub fn light_set(&mut self, level: u8) {
        self.light_line().set(level);
        let was_on = self.light != Some(0);
        self.light = Some(level);
        self.changes += 1;
        self.remember_light(level);
        if level == 0 && was_on {
            self.save_settings();
        }
    }

    /// Asks the Kindle how bright the light is; a [`Report`] says it.
    pub(crate) fn ask_light(&mut self) {
        let changes = self.changes;
        self.light_line().ask(changes);
    }

    fn light_line(&mut self) -> &LightLine {
        let (tools, post) = (&self.tools, &self.post);
        self.light_line
            .get_or_insert_with(|| LightLine::open(tools.clone().unwrap_or_default(), post.clone()))
    }

    /// How bright the light was last, for switching it on again. It is written
    /// to disk only when the light goes off.
    fn remember_light(&mut self, level: u8) {
        if level > 0 {
            self.settings.light_when_on = level.into();
        }
    }

    /// The level after a tap on the light's switch, if the present one is known.
    pub(crate) fn light_switched(&self) -> Option<u8> {
        Some(match self.light? {
            0 => self.settings.light_when_on.clamp(1, LIGHT_MAX) as u8,
            _ => 0,
        })
    }

    /// Call after changing `settings`. They are written off the event loop;
    /// [`Shared::release`] and dropping wait for it.
    /// What the next sleep picture is made after, on a screen of this size.
    pub fn sleep_request(&self, width: i32, height: i32) -> SleepPictureRequest {
        SleepPictureRequest::new(
            &self.settings,
            self.sources.settings.as_deref(),
            self.sources.cache.clone(),
            (width.max(1) as usize, height.max(1) as usize),
            self.next_sleep.clone(),
        )
    }

    /// Makes the next sleep's picture now, so that going to sleep need not.
    pub fn prepare_sleep(&self, width: i32, height: i32) {
        if self.settings.sleep_screen != SleepScreen::Pictures {
            return;
        }
        let request = self.sleep_request(width, height);
        // Without a thread it is made on going to sleep.
        let _ = thread::Builder::new().spawn(move || request.prepare());
    }

    pub fn save_settings(&self) {
        if let Some(file) = &self.sources.settings {
            self.writer.save(file, &self.settings);
        }
    }

    /// Frees what can be had again: before sleep and when memory is low.
    pub fn release(&mut self) {
        // What cannot be written now is tried again at the next change.
        self.writer.flush(Duration::from_secs(2));
        if let Some(workers) = &self.workers {
            let _ = workers.release();
        }
    }
}

/// The app's settings; a new file is written the first time.
fn load_settings(sources: &Sources) -> AppSettings {
    let Some(file) = &sources.settings else {
        return AppSettings::default();
    };
    let Ok((settings, loaded)) = AppSettings::load(file) else {
        return AppSettings::default();
    };
    if matches!(loaded, Loaded::Defaults) {
        // A file that cannot be written only means trying again.
        let _ = settings.save(file);
    }
    settings
}

/// The open book, for screens shown over its pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutState {
    Running,
    /// The second process could not lay the book out.
    Failed,
}

pub trait ShownBook {
    fn path(&self) -> &Path;
    fn language(&self) -> &str;
    /// The page shown, from 0.
    fn page(&self) -> u32;
    fn pages(&self) -> u32;
    fn chapter_title(&self) -> &str;
    /// The part of the screen the page fills.
    fn page_area(&self) -> Rect;
    /// The laid out text; `None` for a book of fixed pages.
    fn document(&self) -> Option<&Document>;
    /// The contents, of either kind of book.
    fn contents(&self) -> Vec<Chapter> {
        self.document()
            .and_then(|d| d.contents().ok())
            .unwrap_or_default()
    }
    /// The page a bookmark's place is on.
    fn page_of_place(&self, place: &str) -> Option<u32> {
        self.document()?.page_of_place(place)
    }
    /// How fixed pages are shown; `None` for a laid out book.
    fn page_fit(&self) -> Option<BookPageFit> {
        None
    }
    fn set_page_fit(&mut self, _view: BookPageFit) {}
    /// Takes in what was drawn of fixed pages. True if the page wanted is
    /// there to be shown.
    fn page_ready(&mut self) -> bool {
        false
    }
    /// The book's place and highlights. Use this one
    /// object, so that saves do not undo each other.
    fn record(&mut self) -> Option<&mut reading_data::ReadingRecord>;
    /// Turns to a page, which is drawn when the screens above are closed.
    fn go_to(&mut self, page: u32);
    /// Marks a search's results on the pages, with a bar to step through them.
    fn show_found(&mut self, _found: crate::screens::book_search::Found) {}
    fn style(&self) -> &PageStyle;
    /// Lays the book out again, keeping the place. False if it could not.
    fn set_style(&mut self, style: PageStyle) -> bool;
    /// The book's own fonts are used whatever was chosen, as its text cannot
    /// be read without them.
    fn fonts_forced(&self) -> bool {
        false
    }
    /// Set while only a chapter is laid out: there is then no list of
    /// chapters, no search and no page numbers.
    fn preparing(&self) -> Option<LayoutState> {
        None
    }
    /// Whether the page changed since this was last asked.
    fn take_changed(&mut self) -> bool;
}
