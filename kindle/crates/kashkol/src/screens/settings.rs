//! The settings: the `ui` crate's pages over [`SettingsData`], with the clock,
//! the battery and the light of the device.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kashkol_services::Task;
use kashkol_services::lookup::Cancel;
use kashkol_services::stats::Date;
use reading_data::AppSettings;
use reading_data::zone;
use ui::data::{Action, Data, Key, Picture, Shows, Value};
use ui::screens::ScreenId;
use ui::ui::{Reply, Ui};
use ui::widgets::{Act, ScreenSize};

use crate::canvas::{Canvas, Rect};
use crate::idle;
use crate::layout::ScreenMetrics;
use crate::library::LibraryScanned;
use crate::screens::hardware::{POWERD, Report};
use crate::screens::library_update::{LibraryUpdate, Tick};
use crate::screens::settings_data::language_of;
use crate::screens::settings_data::{Facts, LIGHT_MAX, SettingsData, shows, storage_free};
use crate::screens::ssh::SshShown;
use crate::screens::test_page::TestPage;
use crate::screens::{
    Context, Fixed, Refresh, Screen, ScreenName, ScreenRequest, Shared, WorkerAnswered, appearance,
    chooser, draw_with_ui,
};
use crate::sleep_pictures;
use crate::statistics::after;
use crate::text::Fonts;

/// The free space, found off the event loop.
pub(crate) struct StorageFree(pub String);

/// The time of day and the date as the status bar shows them, in the zone of
/// the settings. A clock that was never set shows neither.
pub(crate) fn clock_and_date(now: i64, settings: &AppSettings) -> (String, String) {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    if now < 1_700_000_000 {
        return ("--:--".into(), String::new());
    }
    let local = now + i64::from(settings.offset_minutes(now)) * 60;
    let (day, seconds) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    let (hour, minute) = (seconds / 3600, seconds / 60 % 60);
    let time = if settings.clock_24_hours {
        format!("{hour:02}:{minute:02}")
    } else {
        let half = if hour < 12 { "AM" } else { "PM" };
        format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1)
    };
    let epoch = Date {
        year: 1970,
        month: 1,
        day: 1,
    };
    let date = after(epoch, day);
    let weekday = DAYS[(day + 4).rem_euclid(7) as usize];
    let month = MONTHS[usize::from(date.month.clamp(1, 12)) - 1];
    (time, format!("{weekday} {} {month}", date.day))
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// The charge in percent, and whether it is charging.
pub(crate) fn battery() -> Option<(u32, bool)> {
    let supplies = std::fs::read_dir("/sys/class/power_supply").ok()?;
    supplies.flatten().find_map(|supply| {
        let read = |name| std::fs::read_to_string(supply.path().join(name)).ok();
        let percent = read("capacity")?.trim().parse().ok()?;
        let charging = read("status").is_some_and(|s| s.trim() == "Charging");
        Some((percent, charging))
    })
}

/// Sets the front light, without waiting for the answer.
fn set_light(shared: &mut Shared, level: u32) {
    let level = level.min(LIGHT_MAX) as u8;
    shared.light_set(level);
    if let Some(tools) = shared.tools.clone() {
        // Without a thread the light stays as it is.
        let _ = thread::Builder::new().spawn(move || tools.set(POWERD, "flIntensity", level));
    }
}

/// What a tap on the time zone leads to: from "Automatic" through the half
/// hours, starting beside the Kindle's own offset, and back to it when they
/// have come round to that.
fn change_zone(settings: &mut AppSettings, own: i32) {
    let own = own - own.rem_euclid(30);
    let from = if settings.time_automatic {
        own
    } else {
        settings.utc_offset_minutes
    };
    let next = next_zone(from);
    settings.time_automatic = !settings.time_automatic && next == own;
    // The untouched offset stands for automatic in an old file.
    if !settings.time_automatic {
        settings.utc_offset_minutes = next;
    }
}

/// The next time zone in half hours, from 12 hours behind to 14 ahead.
fn next_zone(minutes: i32) -> i32 {
    if minutes >= 14 * 60 {
        -12 * 60
    } else {
        minutes + 30
    }
}

/// The regular file of each of [`crate::appearance::FONTS`], in its order.
const FONT_FILES: [&str; 2] = ["Mutala-Regular.ttf", "MutalaNastaliq-Regular.ttf"];

/// What the rows call the chosen picture and its folder.
fn picture_words(setting: &str, own: Option<&Path>) -> (String, String) {
    let (picture, folder) = sleep_pictures::chosen(setting, own);
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let picture = picture.as_deref().map(sleep_pictures::shown_name);
    let folder = match folder {
        Some(folder) if Some(folder.as_path()) != own => name(&folder),
        _ => None,
    };
    (
        picture.unwrap_or_default(),
        folder.unwrap_or_else(|| "Kashkol's pictures".to_owned()),
    )
}

struct Shown {
    settings: SettingsData,
    clock: String,
    date: String,
    zone: String,
    style: &'static str,
    folder: String,
    update: LibraryUpdate,
    /// The sleep picture's name and its folder's, as rows say them.
    picture: (String, String),
    /// Kashkol's own folder of them.
    own: Option<PathBuf>,
    /// The sample lines of the font list that is open.
    samples: Option<(ui::data::Language, Vec<Option<Vec<u8>>>)>,
    /// None where it cannot be read.
    battery: Option<u32>,
    charging: bool,
    wifi: bool,
    bars: u8,
    /// A clock and battery that stand, for pictures that are compared.
    fixed: Option<Fixed>,
    /// How the SSH server stands.
    ssh: SshShown,
}

impl Shown {
    fn load(&mut self, shared: &AppSettings) {
        self.settings.load(shared);
        self.picture = picture_words(&shared.sleep_picture, self.own.as_deref());
        let time = self.fixed.map_or_else(now, |fixed| fixed.time);
        (self.clock, self.date) = clock_and_date(time, shared);
        let zone = shared.offset_minutes(time);
        let sign = if zone < 0 { '-' } else { '+' };
        let auto = if shared.time_automatic {
            "Automatic, "
        } else {
            ""
        };
        self.zone = format!("{auto}UTC{sign}{}:{:02}", zone.abs() / 60, zone.abs() % 60);
        self.style = if shared.clock_24_hours {
            "24 hours"
        } else {
            "12 hours"
        };
        let battery = self.fixed.map_or_else(battery, |fixed| fixed.battery);
        self.battery = battery.map(|b| b.0);
        self.charging = battery.is_some_and(|b| b.1);
    }
}

impl Data for Shown {
    fn shows(&self, what: Shows) -> bool {
        shows(what)
    }

    fn get(&self, key: Key) -> Value<'_> {
        if let Some(value) = self.ssh.get(key) {
            return value;
        }
        match key {
            Key::Clock => Value::Text(&self.clock),
            // An example, in the preview of the line under the page.
            Key::ReadPercent => Value::Int(50),
            Key::ChapterLeft => Value::Text("6m"),
            Key::BookLeft => Value::Text("2h 30m"),
            Key::Date => Value::Text(&self.date),
            Key::TimeZone => Value::Text(&self.zone),
            Key::ClockStyle => Value::Text(self.style),
            Key::Battery => self.battery.map_or(Value::None, |p| Value::Int(p.into())),
            Key::Charging => Value::Bool(self.charging),
            Key::WifiOn => Value::Bool(self.wifi),
            Key::WifiBars => Value::Int(self.bars.into()),
            Key::SystemSleepScreen => Value::Bool(self.settings.facts.system_sleeps),
            Key::BooksFolder => Value::Text(&self.folder),
            Key::Scanning | Key::ScanDone | Key::ScanTotal | Key::LibraryNote => {
                self.update.get(key)
            }
            Key::PictureName => Value::Text(&self.picture.0),
            Key::PictureFolder => Value::Text(&self.picture.1),
            key => self.settings.get(key).unwrap_or_default(),
        }
    }

    fn picture(&self, which: Picture, width: usize, height: usize) -> Option<&[u8]> {
        let length = width * height;
        match which {
            Picture::FontSample(language, index) => {
                let (of, made) = self.samples.as_ref()?;
                let pixels = made.get(index).filter(|_| *of == language)?.as_deref()?;
                (pixels.len() == length).then_some(pixels)
            }
            Picture::Cover(_) => None,
        }
    }

    fn set(&mut self, key: Key, value: Value<'_>) {
        // What is not a setting belongs to a row that is not there yet.
        let _ = self.settings.set(key, value);
    }
}

struct Settings {
    ui: Ui,
    shown: Shown,
    /// Whether the SSH server was asked how it stands.
    asked_ssh: bool,
    /// The dictionaries being looked for, for their page.
    looking: Option<Task<Vec<String>, Cancel>>,
}

fn area(rect: ui::canvas::Rect) -> Rect {
    Rect::new(rect.x, rect.y, rect.w, rect.h)
}

impl Settings {
    fn new(
        metrics: ScreenMetrics,
        page: ScreenId,
        facts: Facts,
        folder: String,
        settings: &AppSettings,
    ) -> Settings {
        let shape = metrics.screen;
        let mut ui = Ui::new(ScreenSize::new(shape.width, shape.height, shape.dpi));
        ui.open(page);
        Settings {
            ui,
            looking: None,
            asked_ssh: false,
            shown: Shown {
                settings: SettingsData::new(settings.clone(), facts),
                clock: String::new(),
                date: String::new(),
                zone: String::new(),
                style: "",
                folder,
                update: LibraryUpdate::default(),
                picture: Default::default(),
                own: None,
                samples: None,
                battery: None,
                charging: false,
                wifi: false,
                bars: 3,
                fixed: None,
                ssh: SshShown::default(),
            },
        }
    }

    /// Makes the open font list's sample lines, one font at a time, and gives
    /// them back with the list closed.
    fn make_samples(&mut self, fonts: &Path) {
        let Some(ScreenId::FontList(language)) = self.ui.page() else {
            self.shown.samples = None;
            return;
        };
        if (self.shown.samples.as_ref()).is_some_and(|(of, _)| *of == language) {
            return;
        }
        let (width, height) = {
            let screen = self.ui.screen_size();
            let margins = screen.s(50) * 2 + screen.s(100);
            (screen.width - margins, screen.s(76))
        };
        let text = match language {
            ui::data::Language::English => "A quiet evening by the river",
            ui::data::Language::Bangla => "নদীর ধারে বিকেল নামে",
            ui::data::Language::Urdu => "دریا کے کنارے شام ہوئی",
        };
        // A font without the sample's letters leaves them to the other one, as
        // the book's pages do.
        let line =
            |file: &str| ui::text::sample(&fonts.join(file), text, width as usize, height as usize);
        let made =
            FONT_FILES.map(|file| line(file).or_else(|| FONT_FILES.into_iter().find_map(line)));
        self.shown.samples = Some((language, made.into()));
    }

    /// Looks for the dictionaries, off the event loop, the first time their
    /// page is to be seen.
    fn find_dictionaries(&mut self, shared: &Shared) {
        if self.ui.page() != Some(ScreenId::Dictionaries)
            || self.looking.is_some()
            || self.shown.settings.knows_dictionaries()
        {
            return;
        }
        self.looking = shared.workers.as_ref().map(|workers| {
            workers.dictionary.run(|dictionaries, _| {
                let names = dictionaries.names();
                dictionaries.release();
                names
            })
        });
    }

    /// Its row and page show what is known; the server is asked when the
    /// page is opened, or where one may be running.
    fn show_ssh(&mut self, shared: &Shared) {
        let page = self.ui.page() == Some(ScreenId::Ssh);
        if !self.asked_ssh && (page || shared.ssh_may_run()) {
            self.asked_ssh = true;
            shared.ssh_refresh();
        }
        self.shown.ssh = shared.ssh_shown();
    }

    fn render(&mut self, canvas: &mut Canvas, shared: &mut Shared, fonts: &mut Fonts) -> Vec<Rect> {
        self.make_samples(&shared.sources.fonts);
        self.find_dictionaries(shared);
        self.show_ssh(shared);
        let (ui, shown) = (&mut self.ui, &self.shown);
        draw_with_ui(canvas, fonts, |c, fonts| {
            ui.render(c, fonts, shown)
                .iter()
                .map(|d| area(d.area))
                .collect()
        })
    }

    /// Keeps what a tap changed.
    fn keep(&mut self, context: &mut Context) {
        context
            .shared
            .settings
            .clone_from(&self.shown.settings.settings);
        context.shared.save_settings();
        let shape = context.metrics.screen;
        context.shared.prepare_sleep(shape.width, shape.height);
        self.shown.load(&context.shared.settings);
    }

    fn reply(&mut self, reply: Reply, context: &mut Context) -> ScreenRequest {
        match reply {
            Reply::Nothing => ScreenRequest::Nothing,
            Reply::Redraw | Reply::Replaced(_) => ScreenRequest::Update(Refresh::Partial),
            Reply::Changed(Key::Ssh) => {
                context.shared.ssh_switch();
                ScreenRequest::Update(Refresh::Partial)
            }
            Reply::Changed(key) => {
                self.keep(context);
                if key == Key::Light {
                    let level = context.shared.settings.light;
                    set_light(context.shared, level);
                }
                ScreenRequest::Update(Refresh::Partial)
            }
            Reply::Closed(_) => ScreenRequest::Back,
            Reply::Do(action) => {
                let settings = &mut self.shown.settings.settings;
                match action {
                    Action::Exit => return ScreenRequest::Exit,
                    // The launcher gives the Kindle its interface back, and
                    // with it USB; leaving saves the place first.
                    Action::AllowUsb => {
                        context.shared.ssh_stop_now();
                        return ScreenRequest::Exit;
                    }
                    Action::TestPage => return ScreenRequest::Push(Box::new(TestPage)),
                    Action::ChoosePicture => return ScreenRequest::Push(chooser::open(context)),
                    Action::UpdateLibrary | Action::RebuildLibrary => {
                        let rebuild = action == Action::RebuildLibrary;
                        self.shown.update.start(rebuild, context);
                        return ScreenRequest::Update(Refresh::Partial);
                    }
                    Action::CancelScan => {
                        self.shown.update.cancel(context);
                        return ScreenRequest::Update(Refresh::Partial);
                    }
                    Action::ChangeHighlightStyle => self.shown.settings.next_highlight_style(),
                    Action::ChangeClockStyle => settings.clock_24_hours ^= true,
                    Action::ChangeTimeZone => {
                        let found = zone::ZoneFiles::default().find();
                        let own =
                            found.map_or(zone::FALLBACK_MINUTES, |(z, _)| z.offset(now()) / 60);
                        change_zone(settings, own);
                        settings.use_zone();
                    }
                    Action::ReadingFont(language) => {
                        return ScreenRequest::Push(appearance::defaults(language_of(language)));
                    }
                    _ => return ScreenRequest::Update(Refresh::Partial),
                }
                self.keep(context);
                ScreenRequest::Update(Refresh::Partial)
            }
        }
    }
}

impl Screen for Settings {
    fn stays_awake(&self, touched: Instant, minute: Duration) -> Option<Instant> {
        (self.shown.update.running()).then(|| touched + minute * idle::LIMIT)
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        (self.shown.wifi, self.shown.bars) = (context.shared.wifi, context.shared.bars());
        self.shown.fixed = context.shared.fixed;
        self.shown.load(&context.shared.settings);
        self.ui.forget();
        self.render(canvas, context.shared, context.fonts);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context.shared, context.fonts)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        // The quick panel may have changed something since the last drawing.
        self.shown.load(&context.shared.settings);
        // The status bar's handle leads to the app's own quick panel.
        let panel = Some(Act::Open(ScreenId::Panel));
        if (self.ui.nodes().iter()).any(|n| n.act == panel && n.area.contains(x, y)) {
            return ScreenRequest::Open(ScreenName::QuickPanel);
        }
        // The Wi-Fi page is a screen of its own.
        let wifi = Some(Act::Open(ScreenId::Wifi));
        if (self.ui.nodes().iter()).any(|n| n.act == wifi && n.area.contains(x, y)) {
            return ScreenRequest::Open(ScreenName::Wifi);
        }
        let reply = self.ui.tap(x, y, &mut self.shown);
        // Leaving the page stops the check it started.
        if self.ui.page() != Some(ScreenId::Library) {
            self.shown.update.cancel(context);
        }
        self.reply(reply, context)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        let reply = self.ui.swipe(context.metrics.screen.height / 2, dy);
        self.reply(reply, context)
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        if event.is::<Tick>() || event.is::<LibraryScanned>() {
            let ended = self.shown.update.ended(context);
            return if ended || self.shown.update.running() {
                ScreenRequest::Update(Refresh::Partial)
            } else {
                ScreenRequest::Nothing
            };
        }
        if event.is::<Report>() {
            // For the slider and the status line; the Kindle is left alone.
            if let Some(level) = context.shared.light {
                context.shared.settings.light = level.into();
            }
            (self.shown.wifi, self.shown.bars) = (context.shared.wifi, context.shared.bars());
            self.shown.load(&context.shared.settings);
            return ScreenRequest::Update(Refresh::Partial);
        }
        if event.is::<WorkerAnswered>()
            && let Some(names) = self.looking.as_ref().and_then(Task::try_take)
        {
            self.looking = None;
            self.shown.settings.found_dictionaries(names);
            return ScreenRequest::Update(Refresh::Partial);
        }
        let ssh_page = matches!(self.ui.page(), Some(ScreenId::Ssh | ScreenId::Settings));
        if event.is::<WorkerAnswered>() && ssh_page && context.shared.ssh.is_some() {
            return ScreenRequest::Update(Refresh::Partial);
        }
        let Some(free) = event.downcast_ref::<StorageFree>() else {
            return ScreenRequest::Nothing;
        };
        self.shown.settings.facts.storage_free.clone_from(&free.0);
        if self.ui.page() == Some(ScreenId::About) {
            ScreenRequest::Update(Refresh::Partial)
        } else {
            ScreenRequest::Nothing
        }
    }
}

pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    Some(open_at(context, ScreenId::Settings))
}

/// The settings, from one of their pages.
pub(crate) fn open_at(context: &mut Context, page: ScreenId) -> Box<dyn Screen> {
    let shape = context.metrics.screen;
    let books = context.covers.books.len();
    let folder = context.covers.library.folder().display().to_string();
    let facts = Facts {
        started_with: context.facts.mode.clone(),
        device: "Kindle PaperWhite 4".into(),
        screen: format!("{} × {}, {} ppi", shape.width, shape.height, shape.dpi),
        storage_free: context.shared.storage_free.clone().unwrap_or_default(),
        books,
        warm_light: false,
        system_sleeps: context.shared.system_sleeps,
    };
    let post = context.shared.post.clone();
    let data = context.shared.sources.data.clone();
    let (tools, changes) = (context.shared.tools.clone(), context.shared.changes);
    thread::spawn(move || {
        if let Some(tools) = tools {
            tools.report_light(&post, changes);
        }
        let place = data.as_deref().unwrap_or(Path::new("."));
        if let Some(free) = storage_free(place) {
            post.send(StorageFree(free));
        }
    });
    // The slider starts where the light is, as last known.
    if let Some(level) = context.shared.light {
        context.shared.settings.light = level.into();
    }
    let settings = &context.shared.settings;
    let mut screen = Settings::new(context.metrics, page, facts, folder, settings);
    screen.shown.own = sleep_pictures::own_folder(context.shared.sources.settings.as_deref());
    Box::new(screen)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const APP: &str = include_str!("../app.rs");
    const STATISTICS: &str = include_str!("statistics.rs");
    const READER: &str = include_str!("reading.rs");
    const SLEEP: &str = include_str!("sleep.rs");
    const PICTURES: &str = include_str!("../sleep_pictures.rs");
    const APPEARANCE: &str = include_str!("../appearance.rs");
    const WORDS: &str = include_str!("words.rs");
    const LIBRARY: &str = include_str!("library.rs");
    const ROWS: &str = include_str!("rows.rs");
    const CARD: &str = include_str!("words/card.rs");
    const PAGE: &str = include_str!("settings.rs");
    const SSH: &str = include_str!("ssh.rs");
    const SEARCH: &str = include_str!("search.rs");
    const GESTURES: &str = include_str!("../gesture_actions.rs");

    /// Who makes a setting do something: its name in the settings file and the
    /// source that reads it. A new row needs a line here.
    fn served(key: Key) -> Option<(&'static str, &'static str)> {
        Some(match key {
            Key::NightMode => ("night_mode", APP),
            Key::DictionaryOn(_) | Key::BaseForm => ("dictionary_choice", CARD),
            Key::Wikipedia => ("without_wikipedia", CARD),
            Key::Ssh => ("ssh_switch", PAGE),
            Key::SshStopOnExit => ("ssh_off_on_close", SSH),
            Key::KeyboardLanguageOn(_) => ("KeyboardLanguages::of", SEARCH),
            Key::SleepAfter => ("sleep_after_minutes", APP),
            Key::ShowClock => ("status_clock", READER),
            Key::ShowRead => ("status_read_percent", READER),
            Key::ShowChapterLeft => ("status_chapter_left", READER),
            Key::ShowBookLeft => ("status_book_left", READER),
            Key::LeaveOutNotes => ("leave_out_notes", READER),
            Key::ShowProgressBar => ("status_progress_bar", READER),
            Key::DailyGoal | Key::GoalAmount => ("goal::progress(&self.settings", STATISTICS),
            Key::ShowLowBattery => ("status_low_battery", READER),
            Key::RefreshEvery => ("full_refresh", READER),
            Key::RefreshAtChapter => ("refresh_at_chapter", READER),
            Key::Gesture(1) => ("swipe_pages", READER),
            Key::Gesture(2) => ("swipe_top_panel", GESTURES),
            Key::Gesture(3) => ("tap_toolbar", GESTURES),
            Key::Gesture(5) => ("tap_bottom_left_light", GESTURES),
            Key::Gesture(6) => ("tap_bottom_right_contents", GESTURES),
            Key::EdgeSwipeLight | Key::Gesture(7) => ("swipe_left_edge_light", GESTURES),
            Key::Gesture(8) => ("two_fingers_status", GESTURES),
            Key::Gesture(9) => ("slant_swipe_refresh", GESTURES),
            Key::SleepScreen => ("sleep_screen", SLEEP),
            Key::BookFonts => ("book_fonts", APPEARANCE),
            Key::FontChosen(_) => ("set_face", APPEARANCE),
            Key::Hyphenation => ("hyphenation", APPEARANCE),
            Key::ScreenRefresh => ("faster_refresh", APP),
            Key::Boldness => ("boldness", APPEARANCE),
            Key::LibraryView => ("library_view", LIBRARY),
            Key::SeriesNumber => ("series_number", ROWS),
            Key::CoverShadow => ("cover_shadow", ROWS),
            Key::ListDescription => ("list_description", ROWS),
            Key::BatteryShownBelow => ("battery_shown_at", READER),
            Key::WarnAtLow => ("low_battery_warning", READER),
            Key::Alignment => ("alignment", APPEARANCE),
            Key::PictureMode => ("change_picture_each_time", PICTURES),
            Key::StatsOnPicture => ("statistics_on_picture", SLEEP),
            Key::WholePicture => ("show_whole_picture", PICTURES),
            _ => return None,
        })
    }

    #[test]
    fn every_row_that_is_shown_does_something() {
        let metrics = ScreenMetrics::compute(crate::layout::ScreenShape::PW4);
        let settings = AppSettings::default();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let mut fonts = Fonts::open(&folder).expect("the fonts");
        let mut shared = Shared::new(crate::screens::Sources {
            fonts: folder,
            ..Default::default()
        });
        let mut pages = vec![ScreenId::Settings];
        let mut seen = BTreeSet::new();
        let mut checked = 0;
        while let Some(page) = pages.pop() {
            if !seen.insert(format!("{page:?}")) {
                continue;
            }
            let mut screen =
                Settings::new(metrics, page, Facts::default(), String::new(), &settings);
            screen.shown.load(&settings);
            let mut canvas = Canvas::new(metrics.screen.width, metrics.screen.height);
            screen.render(&mut canvas, &mut shared, &mut fonts);
            assert!(!screen.ui.nodes().is_empty(), "{page:?} was not drawn");
            for act in screen.ui.nodes().iter().filter_map(|n| n.act) {
                match act {
                    // The app's own screen, not one of these.
                    // And the Wi-Fi page is one of its own.
                    Act::Open(ScreenId::Panel | ScreenId::Wifi) => {}
                    Act::Open(next) => pages.push(next),
                    Act::Toggle(key) | Act::Set(key, _) | Act::Choose(key, _) => {
                        let (name, source) = served(key).unwrap_or_else(|| {
                            panic!("{page:?} shows {key:?}, which nothing reads")
                        });
                        assert!(source.contains(name), "nothing reads {name}");
                        checked += 1;
                    }
                    Act::Do(action) => assert!(
                        matches!(
                            action,
                            Action::ReadingFont(_)
                                | Action::Exit
                                | Action::TestPage
                                // Ends the app: see tests/settings_pages.rs.
                                | Action::AllowUsb
                                | Action::UpdateLibrary
                                // Opens the chooser: see tests/sleep_pictures.rs.
                                | Action::ChoosePicture
                                // Kept in `highlight_style`: see `served`.
                                | Action::ChangeHighlightStyle
                        ),
                        "{page:?} asks for {action:?}, which nothing does"
                    ),
                    Act::Finish(Action::RebuildLibrary) => {}
                    Act::Back | Act::Scroll { .. } => {}
                    other => panic!("{page:?} has {other:?}"),
                }
            }
        }
        assert!(checked >= 6);
        assert!(WORDS.contains("style: settings.highlight_style"));
        for page in [
            "Library",
            "Display",
            "ReadingDefaults",
            "Gestures",
            "SleepPicture",
            "About",
        ] {
            assert!(seen.contains(page), "{page} cannot be reached");
        }
    }

    #[test]
    fn the_font_list_has_a_line_in_each_font() {
        let metrics = ScreenMetrics::compute(crate::layout::ScreenShape::PW4);
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let mut fonts = Fonts::open(&folder).expect("the fonts");
        let mut shared = Shared::new(crate::screens::Sources {
            fonts: folder,
            ..Default::default()
        });
        let settings = AppSettings::default();
        for language in [
            ui::data::Language::English,
            ui::data::Language::Bangla,
            ui::data::Language::Urdu,
        ] {
            let page = ScreenId::FontList(language);
            let mut screen =
                Settings::new(metrics, page, Facts::default(), String::new(), &settings);
            screen.shown.load(&settings);
            let mut canvas = Canvas::new(metrics.screen.width, metrics.screen.height);
            screen.render(&mut canvas, &mut shared, &mut fonts);
            let (_, made) = screen.shown.samples.as_ref().unwrap();
            for line in made {
                let pixels = line.as_ref().expect("a sample");
                assert!(pixels.iter().any(|&v| v < 128), "{language:?}");
            }
            if let Some(folder) = std::env::var_os("KASHKOL_SHOTS") {
                let file = PathBuf::from(folder).join(format!("fonts-{language:?}.png"));
                crate::desktop::write_png(&file, &canvas).unwrap();
            }
        }
    }

    #[test]
    fn the_clock_is_shown_in_the_zone_of_the_settings() {
        let mut settings = AppSettings::default();
        // 2027-01-01 20:05 UTC is Saturday 02:05 six hours east.
        let now = 1_798_833_900;
        assert_eq!(
            clock_and_date(now, &settings),
            ("02:05".into(), "Sat 2 Jan".into())
        );
        settings.clock_24_hours = false;
        settings.time_automatic = false;
        settings.utc_offset_minutes = 0;
        assert_eq!(
            clock_and_date(now, &settings),
            ("8:05 PM".into(), "Fri 1 Jan".into())
        );
        assert_eq!(clock_and_date(100, &settings).0, "--:--");
        assert_eq!(next_zone(14 * 60), -12 * 60);
        // From "Automatic" all the way round and back.
        let mut settings = AppSettings::default();
        change_zone(&mut settings, 345);
        assert_eq!(
            (settings.time_automatic, settings.utc_offset_minutes),
            (false, 360)
        );
        let taps = (1..100)
            .find(|_| {
                change_zone(&mut settings, 345);
                settings.time_automatic
            })
            .unwrap();
        assert_eq!(taps, 52);
    }
}
