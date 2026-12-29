//! The settings: the `ui` crate's pages over [`SettingsData`], with the clock,
//! the battery and the light of the device.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kashkol_services::Task;
use kashkol_services::lookup::Cancel;
use reading_data::AppSettings;
use ui::data::{Action, Data, Key, Picture, Shows, Value};
use ui::screens::ScreenId;
use ui::ui::{Reply, Ui};
use ui::widgets::{Act, ScreenSize};

use crate::canvas::{Canvas, Rect};
use crate::clock::{clock_and_date, now};
use crate::device::hardware::{self, Report};
use crate::device::hardware::{StorageFree, battery};
use crate::device::identity::Identity;
use crate::device::idle;
use crate::device::model::Lights;
use crate::device::refresh::Refresh;
use crate::font_samples;
use crate::layout::ScreenMetrics;
use crate::library::LibraryScanned;
use crate::screens::library_update::{LibraryUpdate, Tick};
use crate::screens::settings_data::{
    Facts, SettingsData, follow_light, kindle_words, light_level, look_for_dictionaries, next_zone,
    picture_words, zone_words,
};
use crate::screens::ssh::SshShown;
use crate::screens::test_page::TestPage;
use crate::screens::{
    Context, Fixed, Screen, ScreenName, ScreenRequest, Shared, WorkerAnswered, appearance, chooser,
    draw_with_ui,
};
use crate::sleep_pictures;
use crate::text::Fonts;

/// The room beside a font's sample line, on both sides and for its row's
/// switch, and the line's height, as the font list lays them out.
const SAMPLE_MARGIN: i32 = 50;
const SAMPLE_BESIDE: i32 = 100;
const SAMPLE_HIGH: i32 = 76;
/// An example in the preview of the line under the page.
const EXAMPLE_PERCENT: i64 = 50;
/// The Wi-Fi's bars before it has been asked.
const USUAL_BARS: u8 = 3;

struct Shown {
    settings: SettingsData,
    clock: String,
    date: String,
    zone: String,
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
        self.zone = zone_words(shared, time);
        let battery = self.fixed.map_or_else(battery, |fixed| fixed.battery);
        self.battery = battery.map(|b| b.0);
        self.charging = battery.is_some_and(|b| b.1);
    }
}

impl Data for Shown {
    fn shows(&self, what: Shows) -> bool {
        self.settings.shows(what)
    }

    fn get(&self, key: Key) -> Value<'_> {
        if let Some(value) = self.ssh.get(key) {
            return value;
        }
        match key {
            Key::Clock => Value::Text(&self.clock),
            Key::ReadPercent => Value::Int(EXAMPLE_PERCENT),
            Key::ChapterLeft => Value::Text("6m"),
            Key::BookLeft => Value::Text("2h 30m"),
            Key::Date => Value::Text(&self.date),
            Key::TimeZone => Value::Text(&self.zone),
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
                folder,
                update: LibraryUpdate::default(),
                picture: Default::default(),
                own: None,
                samples: None,
                battery: None,
                charging: false,
                wifi: false,
                bars: USUAL_BARS,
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
        let screen = self.ui.screen_size();
        let margins = screen.s(SAMPLE_MARGIN) * 2 + screen.s(SAMPLE_BESIDE);
        let (width, height) = (screen.width - margins, screen.s(SAMPLE_HIGH));
        let made = font_samples::lines(fonts, language, width as usize, height as usize);
        self.shown.samples = Some((language, made));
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
        self.looking = look_for_dictionaries(shared.workers.as_ref());
    }

    /// Its row and page show what is known of the server.
    fn show_ssh(&mut self, shared: &Shared) {
        let on_page = self.ui.page() == Some(ScreenId::Ssh);
        shared.ssh_ask_once(&mut self.asked_ssh, on_page);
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
                match key {
                    Key::Light => {
                        let level = light_level(context.shared.settings.light);
                        context.shared.light_set(level);
                    }
                    Key::Warmth => {
                        let level = light_level(context.shared.settings.warmth);
                        context.shared.warm_set(level);
                    }
                    _ => {}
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
                        let post = &context.shared.post;
                        self.shown.update.start(rebuild, context.covers, post);
                        return ScreenRequest::Update(Refresh::Partial);
                    }
                    Action::CancelScan => {
                        self.shown.update.cancel(context.covers);
                        return ScreenRequest::Update(Refresh::Partial);
                    }
                    Action::ChangeHighlightStyle => self.shown.settings.next_highlight_style(),
                    Action::ChangeTimeZone => next_zone(settings),
                    Action::ReadingFont(language) => {
                        return ScreenRequest::Push(appearance::defaults(language));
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
            self.shown.update.cancel(context.covers);
        }
        self.reply(reply, context)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        let reply = self.ui.swipe(context.metrics.screen.height / 2, dy);
        self.reply(reply, context)
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        if event.is::<Tick>() || event.is::<LibraryScanned>() {
            let ended = self.shown.update.ended(context.covers);
            return if ended || self.shown.update.running() {
                ScreenRequest::Update(Refresh::Partial)
            } else {
                ScreenRequest::Nothing
            };
        }
        if event.is::<Report>() {
            // For the slider and the status line; the Kindle is left alone.
            let shared = &mut context.shared;
            follow_light(&mut shared.settings, shared.light, shared.warm);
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
    let (device, experimental) = kindle_words(context.shared.model_name);
    let facts = Facts {
        started_with: context.facts.mode.clone(),
        device,
        experimental,
        identity: Identity::read(Path::new("/")),
        screen: format!("{} × {}, {} ppi", shape.width, shape.height, shape.dpi),
        storage_free: context.shared.storage_free.clone().unwrap_or_default(),
        books,
        no_light: context.shared.lights == Lights::None,
        warm_light: context.shared.lights == Lights::Warm,
        system_sleeps: context.shared.system_sleeps,
    };
    let post = context.shared.post.clone();
    let data = context.shared.sources.data.clone();
    context.shared.ask_light();
    hardware::ask_space(data, post);
    let shared = &mut context.shared;
    follow_light(&mut shared.settings, shared.light, shared.warm);
    let settings = &context.shared.settings;
    let mut screen = Settings::new(context.metrics, page, facts, folder, settings);
    screen.shown.own = sleep_pictures::own_folder(context.shared.sources.settings.as_deref());
    Box::new(screen)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    const APP: &str = include_str!("../app.rs");
    const STATISTICS: &str = include_str!("statistics.rs");
    const READER: &str = concat!(
        include_str!("reading.rs"),
        include_str!("../reader/reading_page.rs")
    );
    const BOOK_PAGE: &str = include_str!("reading/screen.rs");
    const SLEEP: &str = include_str!("sleep.rs");
    const SLEEP_PLAN: &str = include_str!("../sleep_plan.rs");
    const PICTURES: &str = include_str!("../sleep_pictures.rs");
    const APPEARANCE: &str = include_str!("../reader/appearance.rs");
    const WORDS: &str = include_str!("words.rs");
    const LIBRARY: &str = include_str!("library.rs");
    const ROWS: &str = include_str!("rows.rs");
    const CARD: &str = include_str!("words/card.rs");
    const SETTINGS: &str = include_str!("settings.rs");
    const SSH: &str = include_str!("../ssh_switch.rs");
    const SEARCH: &str = include_str!("search.rs");
    const GESTURES: &str = include_str!("../gesture_actions.rs");

    /// Who makes a setting do something: its name in the settings file and the
    /// source that reads it. A new row needs a line here.
    fn served(key: Key) -> Option<(&'static str, &'static str)> {
        Some(match key {
            Key::NightMode => ("night_mode", APP),
            Key::DictionaryOn(_) | Key::BaseForm => ("dictionary_choice", CARD),
            Key::Wikipedia => ("without_wikipedia", CARD),
            Key::Ssh => ("ssh_switch", SETTINGS),
            Key::SshStopOnExit => ("ssh_off_on_close", SSH),
            Key::KeyboardLanguageOn(_) => ("KeyboardLanguages::of", SEARCH),
            Key::CloseButton => ("show_close_button", BOOK_PAGE),
            Key::HighlightMenu => ("highlight_menu", WORDS),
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
            Key::Clock24Hours => ("clock_24_hours", SETTINGS),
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
            Key::StatsOnPicture => ("statistics_on_picture", SLEEP_PLAN),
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
                crate::device::desktop::write_png(&file, &canvas).unwrap();
            }
        }
    }
}
