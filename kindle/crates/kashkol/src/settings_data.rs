//! The settings screens' side of `ui`: what each row shows and what a tap on it
//! changes. The frame keeps one [`SettingsData`] and asks it first; a key it
//! does not know (the clock, Wi-Fi and so on) is the frame's own.

use std::path::Path;

use kashkol_services::lookup::{Cancel, Choice, Language as Script, Listed, listed};
use kashkol_services::{Task, Workers};
use reading_data::zone;
use reading_data::{AppSettings, HighlightStyle, LibraryView, SleepScreen, TextAlignment};
use ui::data::{Action, Key, Shows, Value};
use ui::keyboard::KeyboardLanguage;
use ui::screens::{SLEEP_SCREENS, ScreenId};

use crate::clock::{change_zone, now};
use crate::device::identity::Identity;
use crate::device::light;
use crate::goal;
use crate::reader::appearance::{FONTS, Language, face, set_face};
use crate::sleep_pictures;

/// What does not work yet and so is not shown. A row appears when its line
/// here goes; a test then asks who reads its setting.
const NOT_YET: &[Shows] = &[
    // Pages whose work is not in the app.
    // The books folder is shown but not chosen, and unread books are not
    // listed yet.
    Shows::Action(Action::ChooseFolder),
    Shows::Group(ScreenId::Unreadable),
    // Never: the Kindle always sleeps with its cover and sets its own clock,
    // "Use fonts from books" does what "my look" did, and no page needs its
    // own rule for pictures.
    Shows::Setting(Key::SleepOnCover),
    Shows::Group(ScreenId::TimeSync),
    Shows::Setting(Key::OwnAppearance),
    Shows::Setting(Key::RefreshPictures),
    // The corner that closes the book.
    Shows::Gesture(GESTURE_CLOSE_CORNER),
];

/// Whether a part of the settings is to be seen.
pub fn shows(what: Shows) -> bool {
    !NOT_YET.contains(&what)
}

/// The languages the keyboard's language key goes through, by their number in
/// [`Key::KeyboardLanguageOn`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyboardLanguages([bool; KeyboardLanguage::ALL.len()]);

impl Default for KeyboardLanguages {
    fn default() -> Self {
        Self([true; KeyboardLanguage::ALL.len()])
    }
}

impl KeyboardLanguages {
    /// All of them, if a file written by hand leaves none.
    pub(crate) fn of(settings: &AppSettings) -> Self {
        let on = [
            settings.keyboard_english,
            settings.keyboard_bangla,
            settings.keyboard_urdu,
        ];
        if on.contains(&true) {
            Self(on)
        } else {
            Self::default()
        }
    }

    pub(crate) fn on(self, language: usize) -> Value<'static> {
        Value::Bool(self.0.get(language) != Some(&false))
    }

    /// The last one cannot be turned off.
    fn set(self, settings: &mut AppSettings, language: usize, on: bool) {
        let mut chosen = self.0;
        if let Some(one) = chosen.get_mut(language) {
            *one = on;
        }
        if chosen.contains(&true) {
            [
                settings.keyboard_english,
                settings.keyboard_bangla,
                settings.keyboard_urdu,
            ] = chosen;
        }
    }
}

/// Which dictionaries a lookup asks, as the settings have it.
pub(crate) fn dictionary_choice(settings: &AppSettings) -> Choice {
    Choice {
        english: settings.dictionary_english,
        urdu: settings.dictionary_urdu,
        bangla: settings.dictionary_bangla,
        off: settings.dictionaries_off.clone(),
        base_forms: settings.dictionary_base_forms,
    }
}

fn keep_choice(settings: &mut AppSettings, choice: Choice) {
    settings.dictionary_english = choice.english;
    settings.dictionary_urdu = choice.urdu;
    settings.dictionary_bangla = choice.bangla;
    settings.dictionaries_off = choice.off;
}

fn dictionary_note(language: Script) -> &'static str {
    match language {
        Script::English => "English words",
        Script::Urdu => "Urdu words",
        Script::Bangla => "Bengali words",
        Script::Other => "Other words",
    }
}

/// As the settings hold it.
pub const LIGHT_MAX: u32 = light::LIGHT_MAX as u32;
const SLEEP_AFTER: [u32; 4] = [5, 10, 15, 30];
const BATTERY_AT: [u32; 4] = [20, 30, 40, 100];
/// Shown where a saved value is none of the choices, or a row none of them.
const DEFAULT_SLEEP_AFTER: u32 = SLEEP_AFTER[0];
const DEFAULT_BATTERY_AT: u32 = BATTERY_AT[2];
/// The boldness settings, saved from 1; the page's steps count from 0.
const BOLDEST: u32 = 5;
/// The gesture switches, in the order of `ui::screens::GESTURES`.
const GESTURE_PAGES: usize = 1;
const GESTURE_PANEL: usize = 2;
const GESTURE_TOOLBAR: usize = 3;
const GESTURE_CLOSE_CORNER: usize = 4;
const GESTURE_LIGHT_CORNER: usize = 5;
const GESTURE_CONTENTS_CORNER: usize = 6;
const GESTURE_EDGE_LIGHT: usize = 7;
const GESTURE_TWO_FINGERS: usize = 8;
const GESTURE_SLANT: usize = 9;

/// The one model Kashkol was tried on, as the table of models names it, and
/// what About calls it.
const TRIED_MODEL: &str = "Paperwhite 4 (2018)";
const TRIED_KINDLE: &str = "Kindle PaperWhite 4";

/// What About calls this Kindle, and whether Kashkol was never tried on it.
pub(crate) fn kindle_words(model: Option<&str>) -> (String, bool) {
    match model {
        Some(name) if name != TRIED_MODEL => (format!("Kindle {name}"), true),
        _ => (TRIED_KINDLE.to_owned(), false),
    }
}

/// What About shows and the hardware has to say.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub started_with: String,
    pub device: String,
    /// Kashkol was never tried on this model.
    pub experimental: bool,
    pub identity: Identity,
    pub screen: String,
    /// Empty until known; see [`crate::device::hardware::storage_free`].
    pub storage_free: String,
    pub books: usize,
    /// A device with no front light has no rows about it.
    pub no_light: bool,
    /// Only a device with a warm light has one.
    pub warm_light: bool,
    /// See `Device::system_sleeps`.
    pub system_sleeps: bool,
}

fn highlight_name(style: HighlightStyle) -> &'static str {
    match style {
        HighlightStyle::Underline => "Underline",
        HighlightStyle::Lighten => "Grey",
        HighlightStyle::Strikeout => "Strike out",
        HighlightStyle::Invert => "Invert",
    }
}

fn next_highlight(style: HighlightStyle) -> HighlightStyle {
    match style {
        HighlightStyle::Underline => HighlightStyle::Lighten,
        HighlightStyle::Lighten => HighlightStyle::Strikeout,
        HighlightStyle::Strikeout => HighlightStyle::Invert,
        HighlightStyle::Invert => HighlightStyle::Underline,
    }
}

fn sleep_screen(name: &str) -> Option<SleepScreen> {
    Some(match name {
        "Reading statistics" => SleepScreen::Statistics,
        "Book cover" => SleepScreen::Cover,
        "My pictures" => SleepScreen::Pictures,
        "Current page" => SleepScreen::CurrentPage,
        "Kashkol drawing" => SleepScreen::Drawing,
        "Drawing over the page" => SleepScreen::Overlay,
        "Patterns" => SleepScreen::Patterns,
        "Blank" => SleepScreen::Blank,
        _ => return None,
    })
}

fn look_words(settings: &AppSettings, language: Language) -> String {
    let face = face(settings, language);
    format!("{} {} · {}%", face.font, face.size, face.scale)
}

/// The gesture's switch, in the order of `ui::screens::GESTURES`; the first
/// has none.
fn gesture(settings: &mut AppSettings, i: usize) -> Option<&mut bool> {
    Some(match i {
        GESTURE_PAGES => &mut settings.swipe_pages,
        GESTURE_PANEL => &mut settings.swipe_top_panel,
        GESTURE_TOOLBAR => &mut settings.tap_toolbar,
        GESTURE_CLOSE_CORNER => &mut settings.tap_corner_close,
        GESTURE_LIGHT_CORNER => &mut settings.tap_bottom_left_light,
        GESTURE_CONTENTS_CORNER => &mut settings.tap_bottom_right_contents,
        GESTURE_EDGE_LIGHT => &mut settings.swipe_left_edge_light,
        GESTURE_TWO_FINGERS => &mut settings.two_fingers_status,
        GESTURE_SLANT => &mut settings.slant_swipe_refresh,
        _ => return None,
    })
}

/// The settings a switch turns on and off.
fn switch(settings: &mut AppSettings, key: Key) -> Option<&mut bool> {
    Some(match key {
        Key::NightMode => &mut settings.night_mode,
        Key::RefreshAtChapter => &mut settings.refresh_at_chapter,
        Key::Clock24Hours => &mut settings.clock_24_hours,
        Key::RefreshPictures => &mut settings.refresh_picture_pages,
        Key::EdgeSwipeLight => &mut settings.swipe_left_edge_light,
        Key::OwnAppearance => &mut settings.ignore_publisher_style,
        Key::CloseButton => &mut settings.show_close_button,
        Key::HighlightMenu => &mut settings.highlight_menu,
        Key::Hyphenation => &mut settings.hyphenation,
        Key::ShowClock => &mut settings.status_clock,
        Key::ShowRead => &mut settings.status_read_percent,
        Key::ShowChapterLeft => &mut settings.status_chapter_left,
        Key::ShowBookLeft => &mut settings.status_book_left,
        Key::LeaveOutNotes => &mut settings.leave_out_notes,
        Key::ShowProgressBar => &mut settings.status_progress_bar,
        Key::ShowLowBattery => &mut settings.status_low_battery,
        Key::WarnAtLow => &mut settings.low_battery_warning,
        Key::BaseForm => &mut settings.dictionary_base_forms,
        Key::Wikipedia => &mut settings.wikipedia,
        Key::SshStopOnExit => &mut settings.ssh_off_on_close,
        Key::SyncClock => &mut settings.set_clock_on_wifi,
        Key::SleepOnCover => &mut settings.sleep_on_cover,
        Key::StatsOnPicture => &mut settings.statistics_on_picture,
        Key::WholePicture => &mut settings.show_whole_picture,
        Key::SeriesNumber => &mut settings.series_number,
        Key::CoverShadow => &mut settings.cover_shadow,
        Key::ListDescription => &mut settings.list_description,
        Key::Gesture(i) => return gesture(settings, i),
        _ => return None,
    })
}

pub struct SettingsData {
    /// A copy to read from; the screen writes it back after a change.
    pub settings: AppSettings,
    pub facts: Facts,
    /// The words of the three "books" rows, made when a look changes.
    looks: [String; LANGUAGE_COUNT],
    /// And of the three font rows.
    fonts: [String; LANGUAGE_COUNT],
    /// The names of the dictionaries found, once they are known, and the
    /// rows made of them.
    names: Option<Vec<String>>,
    dictionaries: Vec<Listed>,
}

/// One row of the settings for each.
const LANGUAGE_COUNT: usize = 3;
const LANGUAGES: [Language; LANGUAGE_COUNT] = [Language::English, Language::Bangla, Language::Urdu];

fn looks(settings: &AppSettings) -> [String; LANGUAGE_COUNT] {
    LANGUAGES.map(|l| look_words(settings, l))
}

fn font_words(settings: &AppSettings) -> [String; LANGUAGE_COUNT] {
    let usual = AppSettings::default();
    LANGUAGES.map(|l| {
        let font = face(settings, l).font;
        // The row's name already says Urdu, and there is little room.
        let name = font.as_str();
        if font == face(&usual, l).font {
            format!("Default · {name}")
        } else {
            name.to_owned()
        }
    })
}

const MINUTES_AN_HOUR: i32 = 60;
const SECONDS_A_MINUTE: i32 = 60;

/// What the rows call the chosen picture and its folder.
pub(crate) fn picture_words(setting: &str, own: Option<&Path>) -> (String, String) {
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

/// The time zone at `time`, as its row says it.
pub(crate) fn zone_words(settings: &AppSettings, time: i64) -> String {
    let zone = settings.offset_minutes(time);
    let sign = if zone < 0 { '-' } else { '+' };
    let auto = if settings.time_automatic {
        "Automatic, "
    } else {
        ""
    };
    let (hours, minutes) = (zone.abs() / MINUTES_AN_HOUR, zone.abs() % MINUTES_AN_HOUR);
    format!("{auto}UTC{sign}{hours}:{minutes:02}")
}

/// Goes on to the next time zone, after the one the e-reader's own files say.
pub(crate) fn next_zone(settings: &mut AppSettings) {
    let found = zone::ZoneFiles::default().find();
    let own = found.map_or(zone::FALLBACK_MINUTES, |(z, _)| {
        z.offset(now()) / SECONDS_A_MINUTE
    });
    change_zone(settings, own);
    settings.use_zone();
}

/// A light level as the slider sets it.
pub(crate) fn light_level(chosen: u32) -> u8 {
    chosen.min(LIGHT_MAX) as u8
}

/// The sliders start where the lights are, as last known.
pub(crate) fn follow_light(settings: &mut AppSettings, light: Option<u8>, warm: Option<u8>) {
    if let Some(level) = light {
        settings.light = level.into();
    }
    if let Some(level) = warm {
        settings.warmth = level.into();
    }
}

/// Looks for the dictionaries off the event loop.
pub(crate) fn look_for_dictionaries(
    workers: Option<&Workers>,
) -> Option<Task<Vec<String>, Cancel>> {
    workers.map(|workers| {
        workers.dictionary.run(|dictionaries, _| {
            let names = dictionaries.names();
            dictionaries.release();
            names
        })
    })
}

impl SettingsData {
    pub fn new(settings: AppSettings, facts: Facts) -> SettingsData {
        let looks = looks(&settings);
        let fonts = font_words(&settings);
        SettingsData {
            settings,
            facts,
            looks,
            fonts,
            names: None,
            dictionaries: Vec::new(),
        }
    }

    pub(crate) fn knows_dictionaries(&self) -> bool {
        self.names.is_some()
    }

    pub(crate) fn found_dictionaries(&mut self, names: Vec<String>) {
        self.names = Some(names);
        self.list_dictionaries();
    }

    fn list_dictionaries(&mut self) {
        if let Some(names) = &self.names {
            self.dictionaries = listed(names, &dictionary_choice(&self.settings));
        }
    }

    /// Takes over settings changed elsewhere, such as by the quick panel.
    pub fn load(&mut self, settings: &AppSettings) {
        self.settings.clone_from(settings);
        self.looks = looks(settings);
        self.fonts = font_words(settings);
        self.list_dictionaries();
    }

    /// What a row shows, if it is one of the settings' or About's.
    pub fn get(&self, key: Key) -> Option<Value<'_>> {
        let s = &self.settings;
        let choice = |i: Option<usize>| Value::Int(i.unwrap_or(0) as i64);
        let int = |n: u32| Value::Int(i64::from(n));
        if let Some(&mut on) = switch(&mut s.clone(), key) {
            return Some(Value::Bool(on));
        }
        Some(match key {
            // Ignoring the publisher's style leaves the book's fonts out too.
            Key::BookFonts => Value::Bool(s.book_fonts && !s.ignore_publisher_style),
            Key::Font(l) => Value::Text(&self.fonts[l as usize]),
            Key::FontCount(_) => Value::Int(FONTS.len() as i64),
            Key::FontName(_, i) => Value::Text(FONTS.get(i).copied().unwrap_or_default()),
            Key::FontChosen(l) => {
                let font = face(s, l).font;
                choice(FONTS.iter().position(|&name| name == font))
            }
            Key::KeyboardLanguageOn(i) => KeyboardLanguages::of(s).on(i),
            Key::DictionaryCount if self.names.is_none() => Value::None,
            Key::DictionaryCount => Value::Int(self.dictionaries.len() as i64),
            Key::DictionaryName(i) => Value::Text(self.dictionaries.get(i).map_or("", |l| &l.name)),
            Key::DictionaryNote(i) => Value::Text(
                self.dictionaries
                    .get(i)
                    .map_or("", |l| dictionary_note(l.language)),
            ),
            Key::DictionaryOn(i) => Value::Bool(self.dictionaries.get(i).is_some_and(|l| l.on)),
            Key::SshPort => int(s.ssh_port),
            Key::Boldness => int(s.boldness.clamp(1, BOLDEST) - 1),
            Key::LibraryView => int((s.library_view == LibraryView::List).into()),
            Key::Alignment => int((s.alignment == TextAlignment::Left).into()),
            Key::Light if self.facts.no_light => Value::None,
            Key::Light => int(s.light.min(LIGHT_MAX)),
            Key::LightMax => int(LIGHT_MAX),
            Key::Warmth if self.facts.warm_light => int(s.warmth.min(LIGHT_MAX)),
            Key::Warmth => Value::None,
            Key::WarmthMax => int(LIGHT_MAX),
            Key::ScreenRefresh => int(s.faster_refresh.into()),
            Key::RefreshEvery => int(match s.full_refresh {
                reading_data::FullRefresh::EveryPage => 0,
                reading_data::FullRefresh::Every12Pages => 1,
                reading_data::FullRefresh::ChapterOnly => 2,
            }),
            Key::EnglishAppearance => Value::Text(&self.looks[0]),
            Key::BanglaAppearance => Value::Text(&self.looks[1]),
            Key::UrduAppearance => Value::Text(&self.looks[2]),
            Key::HighlightStyle => Value::Text(highlight_name(s.highlight_style)),
            Key::SleepScreen => choice(
                SLEEP_SCREENS
                    .iter()
                    .position(|n| sleep_screen(n) == Some(s.sleep_screen)),
            ),
            Key::DailyGoal => choice(goal::kind(s)),
            Key::GoalChoices => {
                Value::Int(goal::choices(s).map_or(0, |(list, _)| list.len()) as i64)
            }
            Key::GoalChoice(i) => {
                let written = goal::choices(s).and_then(|(list, _)| list.get(i));
                Value::Text(written.map_or("", |c| c.1))
            }
            Key::GoalAmount => choice(goal::choices(s).and_then(|(_, chosen)| chosen)),
            Key::SleepAfter => choice(SLEEP_AFTER.iter().position(|&m| m == s.sleep_after_minutes)),
            Key::BatteryShownBelow => {
                choice(BATTERY_AT.iter().position(|&p| p >= s.battery_shown_at))
            }
            Key::PictureMode => Value::Bool(s.change_picture_each_time),
            Key::Version => Value::Text(env!("CARGO_PKG_VERSION")),
            Key::StartedWith => Value::Text(&self.facts.started_with),
            Key::HasTestPage => Value::Bool(true),
            Key::Device => Value::Text(&self.facts.device),
            Key::ModelNote if self.facts.experimental => Value::Text("Experimental"),
            Key::ModelNote => Value::Text(""),
            Key::Firmware => Value::Text(&self.facts.identity.firmware),
            Key::SerialNumber => Value::Text(&self.facts.identity.serial_number),
            Key::WifiAddress => Value::Text(&self.facts.identity.wifi_address),
            Key::Screen => Value::Text(&self.facts.screen),
            Key::StorageFree => Value::Text(&self.facts.storage_free),
            Key::Books => Value::Int(self.facts.books as i64),
            _ => return None,
        })
    }

    /// A switch of a list: a dictionary's or a keyboard language's.
    fn switch_listed(&mut self, key: Key, on: bool) {
        match key {
            Key::DictionaryOn(row) => {
                if let (Some(names), Some(row)) = (&self.names, self.dictionaries.get(row)) {
                    let mut choice = dictionary_choice(&self.settings);
                    choice.switch(names, &row.name, on);
                    keep_choice(&mut self.settings, choice);
                    self.list_dictionaries();
                }
            }
            Key::KeyboardLanguageOn(language) => {
                let languages = KeyboardLanguages::of(&self.settings);
                languages.set(&mut self.settings, language, on);
            }
            _ => {}
        }
    }

    /// Whether a part of the settings is to be seen on this device.
    pub fn shows(&self, what: Shows) -> bool {
        let of_the_light = matches!(
            what,
            Shows::Setting(Key::EdgeSwipeLight) | Shows::Gesture(GESTURE_EDGE_LIGHT)
        );
        shows(what) && !(of_the_light && self.facts.no_light)
    }

    /// Takes a change a screen made. False if the key is not a setting.
    pub fn set(&mut self, key: Key, value: Value<'_>) -> bool {
        let n = value.int().max(0) as usize;
        let level = (value.int().clamp(0, i64::from(LIGHT_MAX))) as u32;
        let known = switch(&mut self.settings.clone(), key).is_some()
            || matches!(
                key,
                Key::Light
                    | Key::Warmth
                    | Key::ScreenRefresh
                    | Key::RefreshEvery
                    | Key::SleepScreen
                    | Key::DailyGoal
                    | Key::GoalAmount
                    | Key::SleepAfter
                    | Key::BatteryShownBelow
                    | Key::PictureMode
            );
        match key {
            Key::DictionaryOn(_) | Key::KeyboardLanguageOn(_) => {
                self.switch_listed(key, value.on());
                return true;
            }
            Key::Boldness => {
                self.settings.boldness = (n.min(BOLDEST as usize - 1) + 1) as u32;
                return true;
            }
            Key::LibraryView => {
                self.settings.library_view = if n == 1 {
                    LibraryView::List
                } else {
                    LibraryView::Grid
                };
                return true;
            }
            Key::Alignment => {
                self.settings.alignment = if n == 1 {
                    TextAlignment::Left
                } else {
                    TextAlignment::Justified
                };
                return true;
            }
            Key::BookFonts => {
                self.settings.book_fonts = value.on();
                if value.on() {
                    self.settings.ignore_publisher_style = false;
                }
                return true;
            }
            Key::FontChosen(l) => {
                self.choose_font(l, n);
                return true;
            }
            _ => {}
        }
        if !known {
            return false;
        }
        {
            let s = &mut self.settings;
            if let Some(on) = switch(s, key) {
                *on = value.on();
                return true;
            }
            match key {
                Key::Light => s.light = level,
                Key::Warmth => s.warmth = level,
                Key::ScreenRefresh => s.faster_refresh = n == 1,
                Key::RefreshEvery => {
                    s.full_refresh = match n {
                        0 => reading_data::FullRefresh::EveryPage,
                        2 => reading_data::FullRefresh::ChapterOnly,
                        _ => reading_data::FullRefresh::Every12Pages,
                    }
                }
                Key::SleepScreen => {
                    if let Some(screen) = SLEEP_SCREENS.get(n).and_then(|name| sleep_screen(name)) {
                        s.sleep_screen = screen;
                    }
                }
                Key::DailyGoal => goal::choose_kind(s, n),
                Key::GoalAmount => goal::choose(s, n),
                Key::SleepAfter => {
                    s.sleep_after_minutes =
                        SLEEP_AFTER.get(n).copied().unwrap_or(DEFAULT_SLEEP_AFTER);
                }
                Key::BatteryShownBelow => {
                    s.battery_shown_at = BATTERY_AT.get(n).copied().unwrap_or(DEFAULT_BATTERY_AT);
                }
                Key::PictureMode => s.change_picture_each_time = value.on(),
                _ => {}
            }
        }
        true
    }

    fn choose_font(&mut self, language: Language, at: usize) {
        if let Some(&font) = FONTS.get(at) {
            let font = font.to_owned();
            let face = face(&self.settings, language);
            set_face(
                &mut self.settings,
                language,
                crate::reader::appearance::Face { font, ..face },
            );
            self.fonts = font_words(&self.settings);
            self.looks = looks(&self.settings);
        }
    }

    /// The "Highlight style" row goes round the styles.
    pub fn next_highlight_style(&mut self) {
        self.settings.highlight_style = next_highlight(self.settings.highlight_style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> SettingsData {
        SettingsData::new(AppSettings::default(), Facts::default())
    }

    #[test]
    fn every_switch_and_choice_reads_back_what_was_set() {
        let mut data = data();
        let switches = [
            Key::NightMode,
            Key::RefreshAtChapter,
            Key::Clock24Hours,
            Key::RefreshPictures,
            Key::EdgeSwipeLight,
            Key::OwnAppearance,
            Key::CloseButton,
            Key::HighlightMenu,
            Key::Hyphenation,
            Key::ShowClock,
            Key::ShowRead,
            Key::ShowChapterLeft,
            Key::ShowBookLeft,
            Key::LeaveOutNotes,
            Key::ShowProgressBar,
            Key::ShowLowBattery,
            Key::WarnAtLow,
            Key::SyncClock,
            Key::SleepOnCover,
            Key::PictureMode,
            Key::StatsOnPicture,
            Key::WholePicture,
        ];
        for key in switches.into_iter().chain((1..10).map(Key::Gesture)) {
            let before = data.get(key).unwrap().on();
            assert!(data.set(key, Value::Bool(!before)), "{key:?}");
            assert_eq!(data.get(key), Some(Value::Bool(!before)), "{key:?}");
        }
        for (key, count) in [
            (Key::ScreenRefresh, 2),
            (Key::RefreshEvery, 3),
            (Key::SleepScreen, SLEEP_SCREENS.len() as i64),
            (Key::DailyGoal, 3),
            (Key::GoalAmount, 6),
            (Key::SleepAfter, 4),
            (Key::BatteryShownBelow, 4),
            (Key::Light, 25),
        ] {
            for i in 0..count {
                assert!(data.set(key, Value::Int(i)));
                assert_eq!(data.get(key), Some(Value::Int(i)), "{key:?}");
            }
        }
    }

    #[test]
    fn swipe_is_off_at_first_and_warm_light_only_where_there_is_one() {
        let mut data = data();
        assert_eq!(data.get(Key::Gesture(1)), Some(Value::Bool(false)));
        assert_eq!(data.get(Key::Warmth), Some(Value::None));
        data.facts.warm_light = true;
        assert!(data.set(Key::Warmth, Value::Int(99)));
        assert_eq!(data.get(Key::Warmth), Some(Value::Int(24)));
        assert_eq!(data.get(Key::WifiOn), None);
        assert!(!data.set(Key::WifiOn, Value::Bool(true)));
        assert_eq!(
            data.get(Key::EnglishAppearance),
            Some(Value::Text("Mutala 28 · 100%"))
        );
        assert_eq!(
            data.get(Key::UrduAppearance),
            Some(Value::Text("Mutala Nastaliq 28 · 110%"))
        );
    }

    #[test]
    fn there_is_no_light_row_without_a_light() {
        let mut data = data();
        let rows = [
            Shows::Setting(Key::EdgeSwipeLight),
            Shows::Gesture(GESTURE_EDGE_LIGHT),
        ];
        assert!(rows.iter().all(|&row| data.shows(row)));
        data.facts.no_light = true;
        assert!(!rows.iter().any(|&row| data.shows(row)));
        assert_eq!(data.get(Key::Light), Some(Value::None));
        assert!(data.shows(Shows::Gesture(GESTURE_PAGES)));
    }

    #[test]
    fn only_the_tried_model_is_not_experimental() {
        let tried = crate::device::model::of(0x2F7).expect("the Paperwhite 4");
        assert_eq!(tried.name, TRIED_MODEL);
        for name in [None, Some(TRIED_MODEL)] {
            assert_eq!(kindle_words(name), (TRIED_KINDLE.to_owned(), false));
        }
        let other = kindle_words(Some("Oasis 3 (2019)"));
        assert_eq!(other, ("Kindle Oasis 3 (2019)".to_owned(), true));
    }

    #[test]
    fn fonts_of_books_and_of_each_language() {
        use ui::data::Language::{Bangla, Urdu};
        let mut data = data();
        assert_eq!(data.get(Key::BookFonts), Some(Value::Bool(true)));
        assert!(data.set(Key::BookFonts, Value::Bool(false)));
        assert!(!data.settings.book_fonts);
        assert_eq!(
            data.get(Key::Font(Urdu)),
            Some(Value::Text("Default · Mutala Nastaliq"))
        );
        assert!(data.set(Key::FontChosen(Bangla), Value::Int(1)));
        assert_eq!(data.get(Key::FontChosen(Bangla)), Some(Value::Int(1)));
        assert_eq!(
            data.get(Key::Font(Bangla)),
            Some(Value::Text("Mutala Nastaliq"))
        );
        for (key, steps) in [(Key::Boldness, 5), (Key::Alignment, 2)] {
            for i in 0..steps {
                assert!(data.set(key, Value::Int(i)));
                assert_eq!(data.get(key), Some(Value::Int(i)), "{key:?}");
            }
        }
        assert_eq!(data.settings.boldness, 5);
        data.settings.ignore_publisher_style = true;
        data.settings.book_fonts = true;
        assert_eq!(data.get(Key::BookFonts), Some(Value::Bool(false)));
    }

    #[test]
    fn a_keyboard_language_is_turned_off_but_never_the_last() {
        let mut data = data();
        for language in 0..3 {
            assert!(data.set(Key::KeyboardLanguageOn(language), Value::Bool(false)));
        }
        let left: Vec<bool> = (0..3)
            .map(|i| data.get(Key::KeyboardLanguageOn(i)).unwrap().on())
            .collect();
        assert_eq!(left, [false, false, true]);
        assert!(!data.settings.keyboard_english && data.settings.keyboard_urdu);
        data.settings.keyboard_urdu = false;
        // Written by hand: none left means all.
        assert_eq!(
            data.get(Key::KeyboardLanguageOn(0)),
            Some(Value::Bool(true))
        );
    }
}
