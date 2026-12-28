//! The settings screens' side of `ui`: what each row shows and what a tap on it
//! changes. The frame keeps one [`SettingsData`] and asks it first; a key it
//! does not know (the clock, Wi-Fi and so on) is the frame's own.

use std::path::Path;
use std::process::Command;

use reading_data::{AppSettings, HighlightStyle, LibraryView, SleepScreen, TextAlignment};
use ui::data::{Action, Key, Shows, Value};
use ui::screens::{SLEEP_SCREENS, ScreenId};

use crate::appearance::{FONTS, Language, face, set_face};

/// What does not work yet and so is not shown. A row appears when its line
/// here goes; a test then asks who reads its setting.
const NOT_YET: &[Shows] = &[
    // Pages whose work is not in the app.
    Shows::Group(ScreenId::Ssh),
    Shows::Group(ScreenId::Usb),
    // The books folder is shown but not chosen, and unread books are not
    // listed yet.
    Shows::Action(Action::ChooseFolder),
    Shows::Group(ScreenId::Unreadable),
    Shows::Group(ScreenId::Dictionaries),
    Shows::Group(ScreenId::Keyboard),
    Shows::Setting(Key::EdgeSwipeLight),
    Shows::Setting(Key::CloseButton),
    // Never: the Kindle always sleeps with its cover and sets its own clock,
    // "Use fonts from books" does what "my look" did, and no page needs its
    // own rule for pictures.
    Shows::Setting(Key::SleepOnCover),
    Shows::Group(ScreenId::TimeSync),
    Shows::Setting(Key::OwnAppearance),
    Shows::Setting(Key::RefreshPictures),
    // Gestures; the first has no switch and 1, swiping, works.
    Shows::Gesture(2),
    Shows::Gesture(3),
    Shows::Gesture(4),
    Shows::Gesture(5),
    Shows::Gesture(6),
    Shows::Gesture(7),
    Shows::Gesture(8),
    Shows::Gesture(9),
];

/// Whether a part of the settings is to be seen.
pub fn shows(what: Shows) -> bool {
    !NOT_YET.contains(&what)
}

/// The most either light can be set to.
pub const LIGHT_MAX: u32 = 24;
const SLEEP_AFTER: [u32; 4] = [5, 10, 15, 30];
const BATTERY_AT: [u32; 4] = [20, 30, 40, 100];

/// What About shows and the hardware has to say.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub started_with: String,
    pub device: String,
    pub screen: String,
    /// Empty until known; see [`storage_free`].
    pub storage_free: String,
    pub books: usize,
    /// Only a device with a warm light has one.
    pub warm_light: bool,
    /// See `Device::system_sleeps`.
    pub system_sleeps: bool,
}

/// Free space where `folder` is, as "5.2 GB". It runs `df`, so call it off the
/// event loop.
pub fn storage_free(folder: &Path) -> Option<String> {
    let out = Command::new("df").arg("-Pk").arg(folder).output().ok()?;
    free_of(std::str::from_utf8(&out.stdout).ok()?)
}

/// The "Available" column of `df -Pk`.
fn free_of(df: &str) -> Option<String> {
    let line = df.lines().nth(1)?;
    // The first column may hold spaces, the numbers do not.
    let fields: Vec<&str> = line.split_whitespace().collect();
    let percent = fields.iter().position(|f| f.ends_with('%'))?;
    let kib: u64 = fields.get(percent.checked_sub(1)?)?.parse().ok()?;
    Some(if kib >= 1 << 20 {
        format!("{:.1} GB", kib as f64 / f64::from(1 << 20))
    } else {
        format!("{} MB", kib >> 10)
    })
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
    let font = face.font.trim_end_matches(" Urdu");
    format!("{font} {} · {}%", face.size, face.scale)
}

/// The gesture's switch, in the order of `ui::screens::GESTURES`; the first
/// has none.
fn gesture(settings: &mut AppSettings, i: usize) -> Option<&mut bool> {
    Some(match i {
        1 => &mut settings.swipe_pages,
        2 => &mut settings.swipe_top_panel,
        3 => &mut settings.tap_toolbar,
        4 => &mut settings.tap_corner_close,
        5 => &mut settings.tap_bottom_left_light,
        6 => &mut settings.tap_bottom_right_contents,
        7 => &mut settings.swipe_left_edge_light,
        8 => &mut settings.two_fingers_status,
        9 => &mut settings.slant_swipe_refresh,
        _ => return None,
    })
}

/// The settings a switch turns on and off.
fn switch(settings: &mut AppSettings, key: Key) -> Option<&mut bool> {
    Some(match key {
        Key::NightMode => &mut settings.night_mode,
        Key::RefreshAtChapter => &mut settings.refresh_at_chapter,
        Key::RefreshPictures => &mut settings.refresh_picture_pages,
        Key::EdgeSwipeLight => &mut settings.swipe_left_edge_light,
        Key::OwnAppearance => &mut settings.ignore_publisher_style,
        Key::CloseButton => &mut settings.show_close_button,
        Key::Hyphenation => &mut settings.hyphenation,
        Key::ShowClock => &mut settings.status_clock,
        Key::ShowRead => &mut settings.status_read_percent,
        Key::ShowChapterLeft => &mut settings.status_chapter_left,
        Key::ShowBookLeft => &mut settings.status_book_left,
        Key::ShowProgressBar => &mut settings.status_progress_bar,
        Key::ShowLowBattery => &mut settings.status_low_battery,
        Key::WarnAtLow => &mut settings.low_battery_warning,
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
    looks: [String; 3],
    /// And of the three font rows.
    fonts: [String; 3],
}

const LANGUAGES: [Language; 3] = [Language::English, Language::Bangla, Language::Urdu];

fn looks(settings: &AppSettings) -> [String; 3] {
    LANGUAGES.map(|l| look_words(settings, l))
}

fn font_words(settings: &AppSettings) -> [String; 3] {
    let usual = AppSettings::default();
    LANGUAGES.map(|l| {
        let font = face(settings, l).font;
        // The row's name already says Urdu, and there is little room.
        let name = font.trim_end_matches(" Urdu");
        if font == face(&usual, l).font {
            format!("Default · {name}")
        } else {
            name.to_owned()
        }
    })
}

/// The interface's name for a language, in the app's.
pub(crate) fn language_of(language: ui::data::Language) -> Language {
    match language {
        ui::data::Language::English => Language::English,
        ui::data::Language::Bangla => Language::Bangla,
        ui::data::Language::Urdu => Language::Urdu,
    }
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
        }
    }

    /// Takes over settings changed elsewhere, such as by the quick panel.
    pub fn load(&mut self, settings: &AppSettings) {
        self.settings.clone_from(settings);
        self.looks = looks(settings);
        self.fonts = font_words(settings);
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
            // Ignoring the publisher's style, as KOReader may have been told
            // to, leaves the book's fonts out too.
            Key::BookFonts => Value::Bool(s.book_fonts && !s.ignore_publisher_style),
            Key::Font(l) => Value::Text(&self.fonts[language_of(l) as usize]),
            Key::FontCount(_) => Value::Int(FONTS.len() as i64),
            Key::FontName(_, i) => Value::Text(FONTS.get(i).copied().unwrap_or_default()),
            Key::FontChosen(l) => {
                let font = face(s, language_of(l)).font;
                choice(FONTS.iter().position(|&name| name == font))
            }
            Key::Boldness => int(s.boldness.clamp(1, 5) - 1),
            Key::LibraryView => int((s.library_view == LibraryView::List).into()),
            Key::Alignment => int((s.alignment == TextAlignment::Left).into()),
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
            Key::SleepAfter => choice(SLEEP_AFTER.iter().position(|&m| m == s.sleep_after_minutes)),
            Key::BatteryShownBelow => {
                choice(BATTERY_AT.iter().position(|&p| p >= s.battery_shown_at))
            }
            Key::PictureMode => Value::Bool(s.change_picture_each_time),
            Key::Version => Value::Text(env!("CARGO_PKG_VERSION")),
            Key::StartedWith => Value::Text(&self.facts.started_with),
            Key::HasTestPage => Value::Bool(true),
            Key::Device => Value::Text(&self.facts.device),
            Key::Screen => Value::Text(&self.facts.screen),
            Key::StorageFree => Value::Text(&self.facts.storage_free),
            Key::Books => Value::Int(self.facts.books as i64),
            _ => return None,
        })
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
                    | Key::SleepAfter
                    | Key::BatteryShownBelow
                    | Key::PictureMode
            );
        match key {
            Key::Boldness => {
                self.settings.boldness = (n.min(4) + 1) as u32;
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
                let language = language_of(l);
                if let Some(&font) = FONTS.get(n) {
                    let font = font.to_owned();
                    let face = face(&self.settings, language);
                    set_face(
                        &mut self.settings,
                        language,
                        crate::appearance::Face { font, ..face },
                    );
                    self.fonts = font_words(&self.settings);
                    self.looks = looks(&self.settings);
                }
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
                Key::SleepAfter => {
                    s.sleep_after_minutes = SLEEP_AFTER.get(n).copied().unwrap_or(5);
                }
                Key::BatteryShownBelow => {
                    s.battery_shown_at = BATTERY_AT.get(n).copied().unwrap_or(40);
                }
                Key::PictureMode => s.change_picture_each_time = value.on(),
                _ => {}
            }
        }
        true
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
            Key::RefreshPictures,
            Key::EdgeSwipeLight,
            Key::OwnAppearance,
            Key::CloseButton,
            Key::Hyphenation,
            Key::ShowClock,
            Key::ShowRead,
            Key::ShowChapterLeft,
            Key::ShowBookLeft,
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
            Some(Value::Text("Noto Nastaliq 28 · 140%"))
        );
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
            Some(Value::Text("Default · Noto Nastaliq"))
        );
        assert!(data.set(Key::FontChosen(Bangla), Value::Int(1)));
        assert_eq!(data.get(Key::FontChosen(Bangla)), Some(Value::Int(1)));
        assert_eq!(
            data.get(Key::Font(Bangla)),
            Some(Value::Text("Noto Nastaliq"))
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
    fn free_space_is_read_from_df() {
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                  /dev/loop0 3000000 100 5452595 3% /mnt/us\n";
        assert_eq!(free_of(df).as_deref(), Some("5.2 GB"));
        assert_eq!(free_of("nonsense"), None);
        assert!(storage_free(&std::env::temp_dir()).is_some());
    }
}
