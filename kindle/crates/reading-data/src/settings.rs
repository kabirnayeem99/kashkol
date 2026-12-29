//! The app's own settings, in a text file of `key = value` lines.

use crate::error::{IoContext, Result};
use crate::safe::{self, Existing};
use crate::zone;
use std::fs;
use std::path::{Path, PathBuf};

pub const SETTINGS_VERSION: u32 = 1;
const MAX_BYTES: usize = 64 << 10;

trait Setting: Sized {
    fn parse(text: &str) -> Option<Self>;
    fn text(&self) -> String;
}

impl Setting for bool {
    fn parse(text: &str) -> Option<Self> {
        text.parse().ok()
    }
    fn text(&self) -> String {
        self.to_string()
    }
}

impl Setting for u32 {
    fn parse(text: &str) -> Option<Self> {
        text.parse().ok()
    }
    fn text(&self) -> String {
        self.to_string()
    }
}

impl Setting for i32 {
    fn parse(text: &str) -> Option<Self> {
        text.parse().ok()
    }
    fn text(&self) -> String {
        self.to_string()
    }
}

impl Setting for String {
    fn parse(text: &str) -> Option<Self> {
        Some(text.to_owned())
    }
    fn text(&self) -> String {
        self.replace(['\n', '\r', '\0'], " ").trim().to_owned()
    }
}

/// `name ;; name`
impl Setting for Vec<String> {
    fn parse(text: &str) -> Option<Self> {
        let names = text.split(";;").map(str::trim);
        Some(names.filter(|n| !n.is_empty()).map(str::to_owned).collect())
    }
    fn text(&self) -> String {
        let clean = |s: &String| s.text().replace(";;", ";");
        self.iter().map(clean).collect::<Vec<_>>().join(" ;; ")
    }
}

macro_rules! choice {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal),+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($variant),+ }

        impl Setting for $name {
            fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
            fn text(&self) -> String {
                match self { $(Self::$variant => $text),+ }.to_owned()
            }
        }
    };
}

choice!(FullRefresh { EveryPage = "page", Every12Pages = "12", ChapterOnly = "chapter" });
choice!(SleepScreen {
    Statistics = "statistics", Cover = "cover", Pictures = "pictures",
    CurrentPage = "page", Drawing = "drawing", Overlay = "overlay", Patterns = "patterns", Blank = "blank"
});
choice!(Margins { Narrow = "narrow", Normal = "normal", Wide = "wide" });
choice!(Spacing { Tight = "tight", Normal = "normal", Loose = "loose", VeryLoose = "very-loose" });
choice!(TextAlignment { Justified = "justified", Left = "left" });
choice!(HighlightStyle { Underline = "underscore", Lighten = "lighten", Strikeout = "strikeout", Invert = "invert" });
choice!(LibraryView { Grid = "grid", List = "list" });
choice!(LibrarySort { Recent = "recent", Title = "title", Author = "author", Added = "added" });
choice!(LibraryShow { All = "all", Unread = "unread", Reading = "reading", Finished = "read" });
/// Minutes or pages a day, until the reader chooses.
const GOAL_AT_FIRST: u32 = 20;
choice!(GoalKind { Off = "off", Minutes = "minutes", Pages = "pages" });
choice!(LibraryLanguage { All = "all", English = "en", Bangla = "bn", Urdu = "ur" });

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookSource {
    pub name: String,
    pub url: String,
}

/// `name | url ;; name | url`
impl Setting for Vec<BookSource> {
    fn parse(text: &str) -> Option<Self> {
        text.split(";;")
            .filter(|part| !part.trim().is_empty())
            .map(|part| {
                let (name, url) = part.split_once('|')?;
                Some(BookSource {
                    name: name.trim().to_owned(),
                    url: url.trim().to_owned(),
                })
            })
            .collect()
    }
    fn text(&self) -> String {
        let clean = |s: &String| s.text().replace('|', "/").replace(";;", ";");
        let parts: Vec<_> = self
            .iter()
            .map(|c| format!("{} | {}", clean(&c.name), clean(&c.url)))
            .collect();
        parts.join(" ;; ")
    }
}

macro_rules! settings {
    ($($(#[$doc:meta])* $field:ident: $type:ty = $key:literal, $default:expr;)+) => {
        #[derive(Debug, Clone, PartialEq)]
        pub struct AppSettings {
            $($(#[$doc])* pub $field: $type,)+
            /// Lines of keys this version does not know, kept as they are
            unknown: Vec<(String, String)>,
            version: u32,
        }

        impl Default for AppSettings {
            fn default() -> Self {
                Self {
                    $($field: $default,)+
                    unknown: Vec::new(),
                    version: SETTINGS_VERSION,
                }
            }
        }

        impl AppSettings {
            fn set(&mut self, key: &str, value: &str) {
                match key {
                    $($key => {
                        if let Some(value) = <$type as Setting>::parse(value) {
                            self.$field = value;
                        }
                    })+
                    _ => self.unknown.push((key.to_owned(), value.to_owned())),
                }
            }

            fn lines(&self) -> Vec<(&str, String)> {
                vec![$(($key, Setting::text(&self.$field)),)+]
            }
        }
    };
}

fn book_sources() -> Vec<BookSource> {
    [
        (
            "Project Gutenberg",
            "https://www.gutenberg.org/ebooks.opds/",
        ),
        ("Standard Ebooks", "https://standardebooks.org/feeds/opds"),
    ]
    .map(|(name, url)| BookSource {
        name: name.to_owned(),
        url: url.to_owned(),
    })
    .to_vec()
}

const DEFAULT_SSH_PORT: u32 = 2222;
/// A middling level of the Kindle's 0 to 24
const DEFAULT_LIGHT: u32 = 9;
const DEFAULT_FONT_SIZE: u32 = 28;
/// A font's own size, in percent
const OWN_SCALE: u32 = 100;
/// Nastaliq's letters are small for their size, so it starts a little larger
const URDU_SCALE: u32 = 110;
const DEFAULT_IDLE_MINUTES: u32 = 5;
/// The sleep screen shows the battery from this charge down, in percent
const DEFAULT_BATTERY_SHOWN_AT: u32 = 40;
const DEFAULT_SAVE_SECONDS: u32 = 30;

settings! {
    wifi_off_after_use: bool = "wifi.off_after_use", true;
    wifi_stop_searching: bool = "wifi.stop_searching", true;

    ssh_enabled: bool = "ssh.enabled", false;
    ssh_port: u32 = "ssh.port", DEFAULT_SSH_PORT;
    ssh_off_on_close: bool = "ssh.off_on_close", true;

    full_refresh: FullRefresh = "display.full_refresh", FullRefresh::Every12Pages;
    refresh_at_chapter: bool = "display.refresh_at_chapter", true;
    refresh_picture_pages: bool = "display.refresh_picture_pages", true;
    /// 0 to 24
    light: u32 = "display.light", DEFAULT_LIGHT;
    /// What the light goes back to when it is switched on: 1 to 24
    light_when_on: u32 = "display.light_when_on", DEFAULT_LIGHT;
    /// 0 to 24; only on a device with a warm light
    warmth: u32 = "display.warmth", 0;
    /// Quicker page turns that may leave faint marks
    faster_refresh: bool = "display.faster", false;
    night_mode: bool = "display.night_mode", false;

    english_font: String = "reading.en.font", "Literata".to_owned();
    english_size: u32 = "reading.en.size", DEFAULT_FONT_SIZE;
    english_scale: u32 = "reading.en.scale", OWN_SCALE;
    bangla_font: String = "reading.bn.font", "Literata".to_owned();
    bangla_size: u32 = "reading.bn.size", DEFAULT_FONT_SIZE;
    bangla_scale: u32 = "reading.bn.scale", OWN_SCALE;
    urdu_font: String = "reading.ur.font", "Mutala Nastaliq".to_owned();
    urdu_size: u32 = "reading.ur.size", DEFAULT_FONT_SIZE;
    urdu_scale: u32 = "reading.ur.scale", URDU_SCALE;
    /// The finer options of a language, as the Aa sheet keeps them; what is
    /// not named follows the settings above
    english_text: String = "reading.en.text", String::new();
    bangla_text: String = "reading.bn.text", String::new();
    urdu_text: String = "reading.ur.text", String::new();
    /// 1 to 5
    boldness: u32 = "reading.bold", 1;
    margins: Margins = "reading.margins", Margins::Normal;
    english_spacing: Spacing = "reading.en.spacing", Spacing::Normal;
    bangla_spacing: Spacing = "reading.bn.spacing", Spacing::Normal;
    urdu_spacing: Spacing = "reading.ur.spacing", Spacing::Normal;
    alignment: TextAlignment = "reading.alignment", TextAlignment::Justified;
    hyphenation: bool = "reading.hyphenation", true;
    /// Fonts that come inside a book. Some put Bangla vowel signs in the
    /// wrong place, so that this can be switched off, also for one book
    book_fonts: bool = "reading.book_fonts", true;
    ignore_publisher_style: bool = "reading.ignore_publisher_style", false;
    highlight_style: HighlightStyle = "reading.highlight_style", HighlightStyle::Underline;
    highlight_color: String = "reading.highlight_color", "gray".to_owned();
    /// The bar of choices comes when text was marked; without it the text is
    /// highlighted at once
    highlight_menu: bool = "reading.highlight_menu", true;
    show_close_button: bool = "reading.close_button", true;

    status_line: bool = "status.shown", true;
    status_clock: bool = "status.clock", true;
    status_read_percent: bool = "status.read_percent", true;
    status_chapter_left: bool = "status.chapter_left", true;
    status_book_left: bool = "status.book_left", true;
    status_progress_bar: bool = "status.progress_bar", true;
    status_low_battery: bool = "status.low_battery", true;

    /// Notes at the end of a chapter or the book count neither as read nor as
    /// left to read
    leave_out_notes: bool = "status.leave_out_notes", true;

    /// How much to read in a day
    goal: GoalKind = "goal.kind", GoalKind::Off;
    goal_minutes: u32 = "goal.minutes", GOAL_AT_FIRST;
    goal_pages: u32 = "goal.pages", GOAL_AT_FIRST;

    dictionary_english: bool = "dictionary.en", true;
    dictionary_urdu: bool = "dictionary.ur", true;
    dictionary_bangla: bool = "dictionary.bn", true;
    dictionary_base_forms: bool = "dictionary.base_forms", true;
    /// The dictionaries switched off, by name
    dictionaries_off: Vec<String> = "dictionary.off", Vec::new();
    /// Whether the dictionary card has a Wikipedia tab
    wikipedia: bool = "dictionary.wikipedia", true;

    /// The languages the keyboard's language key goes through
    keyboard_english: bool = "keyboard.en", true;
    keyboard_bangla: bool = "keyboard.bn", true;
    keyboard_urdu: bool = "keyboard.ur", true;

    tap_sides: bool = "gesture.tap_sides", true;
    /// Sideways swipes turn pages too
    swipe_pages: bool = "gesture.swipe_pages", false;
    swipe_top_panel: bool = "gesture.swipe_top_panel", true;
    tap_toolbar: bool = "gesture.tap_toolbar", true;
    tap_corner_close: bool = "gesture.tap_corner_close", true;
    tap_bottom_left_light: bool = "gesture.bottom_left_light", true;
    tap_bottom_right_contents: bool = "gesture.bottom_right_contents", true;
    swipe_left_edge_light: bool = "gesture.left_edge_light", true;
    two_fingers_status: bool = "gesture.two_fingers_status", true;
    slant_swipe_refresh: bool = "gesture.slant_refresh", true;

    sleep_screen: SleepScreen = "sleep.screen", SleepScreen::Statistics;
    /// Without a touch; 0 leaves it to the Kindle. Not under the name of the
    /// setting that did nothing, whose 10 is in the files written so far.
    sleep_after_minutes: u32 = "sleep.idle_minutes", DEFAULT_IDLE_MINUTES;
    /// 100 is always
    battery_shown_at: u32 = "sleep.battery_shown_at", DEFAULT_BATTERY_SHOWN_AT;
    low_battery_warning: bool = "sleep.warn_at_15", true;
    sleep_on_cover: bool = "sleep.on_cover", true;
    change_picture_each_time: bool = "sleep.change_picture", false;
    /// The picture's full path; a name alone is one in `kashkol/sleep`, if one is chosen
    sleep_picture: String = "sleep.picture", String::new();
    statistics_on_picture: bool = "sleep.statistics_on_picture", false;
    show_whole_picture: bool = "sleep.whole_picture", false;
    /// 1 to 4, or 0 for a different one each time
    sleep_pattern: u32 = "sleep.pattern", 0;
    /// Counts the sleeps, for a different pattern or picture each time
    sleep_turn: u32 = "sleep.turn", 0;

    set_clock_on_wifi: bool = "time.set_on_wifi", true;
    utc_offset_minutes: i32 = "time.utc_offset_minutes", zone::FALLBACK_MINUTES;
    /// The Kindle's own zone instead of the offset above
    time_automatic: bool = "time.automatic", true;
    /// Off: 2:05 PM. Until this name the setting was "time.24_hours", which
    /// every file has as true though no page let anyone choose it
    clock_24_hours: bool = "time.clock_24_hours", false;

    library_view: LibraryView = "library.view", LibraryView::Grid;
    /// The series number on a cover of the grid
    series_number: bool = "library.series_number", true;
    cover_shadow: bool = "library.shadow", true;
    list_description: bool = "library.list_description", true;
    library_sort: LibrarySort = "library.sort", LibrarySort::Recent;
    library_show: LibraryShow = "library.show", LibraryShow::All;
    library_language: LibraryLanguage = "library.language", LibraryLanguage::All;
    /// 0 until worked out from the screen
    grid_columns: u32 = "library.columns", 0;
    cover_width: u32 = "library.cover_width", 0;
    book_sources: Vec<BookSource> = "catalogues", book_sources();

    /// Seconds between saves of the place while pages are turned
    save_interval_seconds: u32 = "position.save_interval_seconds", DEFAULT_SAVE_SECONDS;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    Read,
    /// There was no file
    Defaults,
    /// The file could not be read, and is kept under this name
    Replaced(PathBuf),
}

impl AppSettings {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(bytes).ok()?;
        if bytes.len() > MAX_BYTES || text.contains('\0') || !text.ends_with('\n') {
            return None;
        }
        let mut settings = Self::default();
        let mut version = None;
        for line in text.trim_start_matches('\u{FEFF}').lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=')?;
            match (key.trim(), value.trim()) {
                ("version", value) => version = Some(value.parse::<u32>().ok()?),
                (key, value) => settings.set(key, value),
            }
        }
        // A file from before there was a choice: an offset chosen by hand
        // stays, the one nobody touched gives way to the Kindle's zone.
        let mut keys = text.lines().filter_map(|l| l.split_once('='));
        if !keys.any(|(key, _)| key.trim() == "time.automatic") {
            settings.time_automatic = settings.utc_offset_minutes == zone::FALLBACK_MINUTES;
        }
        // A newer version's number stays, so that it does not convert again
        settings.version = version?.max(SETTINGS_VERSION);
        Some(settings)
    }

    /// Minutes east of UTC at that moment.
    pub fn offset_minutes(&self, unix: i64) -> i32 {
        if self.time_automatic {
            zone::current().offset(unix) / crate::time::SECONDS_PER_MINUTE as i32
        } else {
            self.utc_offset_minutes
        }
    }

    /// Puts the chosen zone in use, reading the Kindle's anew. Says where it
    /// was found.
    pub fn use_zone(&self) -> &'static str {
        if !self.time_automatic {
            zone::set(zone::Zone::fixed(self.utc_offset_minutes));
            return "chosen by hand";
        }
        let found = zone::ZoneFiles::default().find();
        let (zone, place) = found.unwrap_or_else(|| {
            let fallback = zone::Zone::fixed(zone::FALLBACK_MINUTES);
            (fallback, "nothing found, the fallback")
        });
        zone::set(zone);
        place
    }

    fn text(&self) -> String {
        let mut out = format!("# Kashkol settings\nversion = {}\n", self.version);
        let unknown = self.unknown.iter().map(|(k, v)| (k.as_str(), v.clone()));
        for (key, value) in self.lines().into_iter().chain(unknown) {
            out.push_str(&format!("{key} = {value}\n"));
        }
        out
    }

    /// Never fails for a damaged file: that one is kept beside as `.damaged`
    pub fn load(path: &Path) -> Result<(Self, Loaded)> {
        let read = |path: &Path| match safe::read(path, MAX_BYTES) {
            Err(crate::Error::TooLarge(_)) => Ok(Some(Vec::new())),
            other => other,
        };
        let bytes = match read(path)? {
            Some(bytes) => Some(bytes),
            // Power went between the two renames of a save
            None => read(&safe::with_suffix(path, ".old"))?,
        };
        let Some(bytes) = bytes else {
            return Ok((Self::default(), Loaded::Defaults));
        };
        if let Some(settings) = Self::parse(&bytes) {
            return Ok((settings, Loaded::Read));
        }
        let kept = safe::with_suffix(path, ".damaged");
        if path.exists() {
            fs::rename(path, &kept).context("keep a copy of", path)?;
        }
        Ok((Self::default(), Loaded::Replaced(kept)))
    }

    /// Writes only if something differs
    pub fn save(&self, path: &Path) -> Result<()> {
        let text = self.text();
        let existing = match safe::read(path, MAX_BYTES) {
            Ok(Some(old)) if old == text.as_bytes() => return Ok(()),
            Ok(Some(old)) if Self::parse(&old).is_none() => Existing::SetAside,
            Err(crate::Error::TooLarge(_)) => Existing::SetAside,
            Ok(_) => Existing::Backup,
            Err(e) => return Err(e),
        };
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).context("create", folder)?;
        }
        safe::write(path, text.as_bytes(), existing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_unknown_keys_and_newer_versions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kashkol/settings.txt");
        assert_eq!(AppSettings::load(&path).unwrap().1, Loaded::Defaults);
        let mut s = AppSettings {
            urdu_font: "نستعلیق = x # y".to_owned(),
            sleep_screen: SleepScreen::Pictures,
            utc_offset_minutes: -210,
            ..AppSettings::default()
        };
        s.book_sources.push(BookSource {
            name: "বই".to_owned(),
            url: "http://host/opds?a=1".to_owned(),
        });
        s.save(&path).unwrap();
        assert_eq!(AppSettings::load(&path).unwrap(), (s.clone(), Loaded::Read));

        let newer = s.text().replace("version = 1", "version = 7") + "new.key = a = b\n";
        fs::write(&path, newer).unwrap();
        let (read, _) = AppSettings::load(&path).unwrap();
        read.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version = 7\n") && text.contains("new.key = a = b\n"));

        s.book_sources.clear();
        assert!(AppSettings::parse(s.text().as_bytes())
            .unwrap()
            .book_sources
            .is_empty());
    }

    #[test]
    fn a_bad_value_is_the_default_and_damage_is_kept() {
        let s = AppSettings::parse(b"version = 1\nssh.port = many\nlibrary.view = list\n").unwrap();
        assert_eq!((s.ssh_port, s.library_view), (2222, LibraryView::List));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.txt");
        let huge = b"a = b\n".repeat(20_000);
        for damaged in [
            &b""[..],
            b"\0\0\0",
            b"version = 1\nssh.po",
            b"ssh.port = 1\n",
            b"\xff\n",
            &huge,
        ] {
            fs::write(&path, damaged).unwrap();
            let (read, how) = AppSettings::load(&path).unwrap();
            assert_eq!(read, AppSettings::default());
            let Loaded::Replaced(kept) = how else {
                panic!("{how:?}");
            };
            assert_eq!(fs::read(kept).unwrap(), damaged);
        }
    }
}

#[cfg(test)]
mod zone_tests {
    use super::*;

    #[test]
    fn an_offset_chosen_by_hand_stays_and_the_untouched_one_is_automatic() {
        let read = |line: &str| {
            let text = format!("version = {SETTINGS_VERSION}\n{line}\n");
            AppSettings::parse(text.as_bytes()).unwrap()
        };
        assert!(AppSettings::default().time_automatic);
        assert!(read("").time_automatic);
        assert!(read("time.utc_offset_minutes = 360").time_automatic);
        let chosen = read("time.utc_offset_minutes = 330");
        assert!(!chosen.time_automatic);
        assert_eq!(chosen.offset_minutes(0), 330);
        // Once written, +6 by hand stays by hand.
        let by_hand = read("time.utc_offset_minutes = 360\ntime.automatic = false");
        assert!(!by_hand.time_automatic);
    }
}
