//! Made-up data and helpers for the tests.

#![allow(dead_code)]

use std::collections::HashMap;
use std::path::Path;

use ui::canvas::Canvas;
use ui::data::{Data, Key, Language, Purpose, Value};
use ui::screens::ScreenId;
use ui::text::Fonts;
use ui::ui::Ui;
use ui::widgets::ScreenSize;

#[derive(Clone)]
enum Owned {
    Bool(bool),
    Int(i64),
    Text(String),
}

/// Keeps whatever is set, and starts as the design's screens show things.
#[derive(Default, Clone)]
pub struct Sample(HashMap<Key, Owned>);

impl Sample {
    pub fn put(&mut self, key: Key, value: Value) {
        self.set(key, value);
    }

    fn text(&mut self, key: Key, value: &str) {
        self.set(key, Value::Text(value));
    }

    fn int(&mut self, key: Key, value: i64) {
        self.set(key, Value::Int(value));
    }

    fn yes(&mut self, key: Key) {
        self.set(key, Value::Bool(true));
    }

    fn sleep(&mut self) {
        self.int(Key::SleepScreen, 2);
        self.int(Key::SleepAfter, 1);
        self.int(Key::BatteryShownBelow, 2);
    }

    /// Made up: no real Kindle has this serial number or address.
    fn about(&mut self) {
        self.text(Key::Version, "0.1");
        self.text(Key::StartedWith, "Start Kashkol (no framework)");
        self.text(Key::Device, "Paperwhite 4");
        self.text(Key::Firmware, "5.18.1 (made up)");
        self.text(Key::SerialNumber, "G000 AB12 CD34 EF56");
        self.text(Key::WifiAddress, "02:00:5E:10:00:0A");
        self.text(Key::Screen, "1072 × 1448, 300 ppi");
        self.text(Key::StorageFree, "5.2 GB");
        self.int(Key::Books, 91);
    }

    /// Twenty minutes a day, with the notes at the end left out.
    fn daily_goal(&mut self) {
        let minutes = ["10", "20", "30", "45", "60", "90"];
        self.int(Key::DailyGoal, 1);
        self.int(Key::GoalChoices, minutes.len() as i64);
        for (i, minutes) in minutes.into_iter().enumerate() {
            self.text(Key::GoalChoice(i), minutes);
        }
        self.int(Key::GoalAmount, 1);
        self.yes(Key::LeaveOutNotes);
    }

    pub fn new() -> Self {
        let mut s = Sample::default();
        s.text(Key::Clock, "10:42");
        s.text(Key::Date, "Friday, 25 June");
        s.int(Key::Battery, 76);
        s.yes(Key::WifiOn);
        s.int(Key::WifiBars, 3);
        s.int(Key::Light, 9);
        s.int(Key::LightMax, 24);
        s.int(Key::NoticeCount, 2);
        s.text(Key::NoticeText(0), "Battery low: 15%");
        s.int(Key::NoticeKind(0), 1);
        s.text(Key::NoticeText(1), "2 books added");
        s.int(Key::NoticeKind(1), 2);

        s.int(Key::NetworkCount, 3);
        for (i, (name, state, bars)) in [
            ("Home network", "Connected", 3),
            ("Library room", "Saved", 2),
            ("Cafe guest", "Locked", 1),
        ]
        .into_iter()
        .enumerate()
        {
            s.text(Key::NetworkName(i), name);
            s.text(Key::NetworkState(i), state);
            s.int(Key::NetworkBars(i), bars);
        }
        s.yes(Key::NetworkConnected(0));
        s.yes(Key::WifiOffAfterUse);
        s.yes(Key::WifiStopSearching);
        s.int(Key::SshPort, 2222);
        s.int(Key::SshKeys, 1);
        s.yes(Key::SshStopOnExit);
        s.int(Key::RefreshEvery, 1);
        for key in [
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
            Key::ShowProgressBar,
            Key::ShowLowBattery,
            Key::BaseForm,
            Key::WarnAtLow,
            Key::SleepOnCover,
            Key::SyncClock,
        ] {
            s.yes(key);
        }
        s.int(Key::Boldness, 0);
        s.int(Key::Alignment, 0);
        s.text(Key::EnglishAppearance, "Size 28 · 100%");
        s.text(Key::BanglaAppearance, "Size 28 · 100%");
        s.text(Key::UrduAppearance, "Size 30 · 110%");
        for (language, font) in [
            (Language::English, "Mutala"),
            (Language::Bangla, "Mutala"),
            (Language::Urdu, "Mutala Nastaliq"),
        ] {
            s.put(Key::BookFonts, Value::Bool(true));
            s.text(Key::Font(language), &format!("Default · {font}"));
            s.int(Key::FontCount(language), 2);
            s.text(Key::FontName(language, 0), &format!("Default · {font}"));
            s.text(Key::FontName(language, 1), font);
        }
        s.text(Key::HighlightStyle, "Underline");
        s.int(Key::ReadPercent, 1);
        s.text(Key::ChapterLeft, "6m");
        s.text(Key::BookLeft, "5h");
        s.int(Key::DictionaryCount, 3);
        for (i, (name, note)) in [
            ("English", "English meanings"),
            ("Urdu–English", "Wiktionary and Platts together"),
            ("Bengali–English", "Wiktionary"),
        ]
        .into_iter()
        .enumerate()
        {
            s.text(Key::DictionaryName(i), name);
            s.text(Key::DictionaryNote(i), note);
            s.yes(Key::DictionaryOn(i));
        }
        // Swiping to turn pages is off until asked for.
        for i in 2..10 {
            s.yes(Key::Gesture(i));
        }
        s.daily_goal();
        s.sleep();
        s.text(Key::PictureName, "heron.png");
        s.text(Key::PictureFolder, "Kashkol's pictures");
        s.text(Key::TimeZone, "UTC +6");
        s.about();

        s.int(Key::BookSourceCount, 3);
        for (i, (name, note)) in [
            ("My Calibre library", "On your own computer, over Wi-Fi"),
            ("Project Gutenberg", "Free public-domain books"),
            ("Standard Ebooks", "Carefully made public-domain books"),
        ]
        .into_iter()
        .enumerate()
        {
            s.text(Key::BookSourceName(i), name);
            s.text(Key::BookSourceNote(i), note);
        }
        s.text(Key::BookSourceTitle, "My Calibre library");
        s.int(Key::ResultCount, 6);
        for (i, (title, state)) in [
            ("The Lantern on the Hill", 1),
            ("A Year of Small Rivers", 2),
            ("নদীর ধারের পুরোনো বাড়ি", 3),
            ("دریا کنارے کا گھر", 4),
            (
                "The Very Long and Wandering Account of a Clockmaker Who Went to Sea",
                0,
            ),
            ("Salt Road", 0),
        ]
        .into_iter()
        .enumerate()
        {
            s.text(Key::ResultTitle(i), title);
            s.text(Key::ResultNote(i), "A. N. Author · EPUB");
            s.int(Key::ResultState(i), state);
        }
        s.int(Key::ResultProgress(1), 40);
        s.int(Key::FoundCount, 3);
        for (i, title) in [
            "The Lantern on the Hill",
            "Lanterns",
            "A Lantern-Maker's Year",
        ]
        .into_iter()
        .enumerate()
        {
            s.text(Key::FoundTitle(i), title);
            s.text(Key::FoundNote(i), "A. N. Author · English");
        }
        s.text(Key::Entry, "lantern");
        s.text(Key::PasswordFor, "Cafe guest");
        s.text(Key::BooksFolder, "documents");
        s.text(Key::LibraryNote, "216 books · updated today");
        s.int(Key::FailedCount, 2);
        s.text(Key::FailedName(0), "A scanned pamphlet.pdf");
        s.text(Key::FailedName(1), "notes-from-a-long-walk-final-copy.epub");
        s.text(Key::FolderPath, "documents");
        s.yes(Key::FolderHasParent);
        s.int(Key::SubfolderCount, 4);
        for (i, (name, books)) in [
            ("Novels", 120),
            ("বাংলা বই", 64),
            ("اردو کتابیں", 31),
            (
                "A folder with a very long name that someone typed in full one evening",
                1,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            s.text(Key::SubfolderName(i), name);
            s.int(Key::SubfolderBooks(i), books);
        }
        s
    }

    /// The same with long texts in all three scripts wherever there is text.
    pub fn long() -> Self {
        let texts = [
            "An extraordinarily long name that goes on and on well past the edge of any screen there is, and then some more words after that",
            "নদীর ওপারের পুরোনো বাড়িটির হারিয়ে যাওয়া দিনগুলোর দীর্ঘ গল্প যা কখনো শেষ হয় না এবং আরও অনেক কথা",
            "دریا کنارے کے پرانے گھر میں گزرے ہوئے دنوں کی بہت لمبی کہانی جو کبھی ختم نہیں ہوتی اور بہت سی باتیں",
            "Supercalifragilisticexpialidocioussupercalifragilisticexpialidocioussupercalifragilistic",
        ];
        let mut s = Sample::new();
        let mut keys: Vec<Key> =
            s.0.iter()
                .filter(|(_, v)| matches!(v, Owned::Text(_)))
                .map(|(k, _)| *k)
                .filter(|k| !matches!(k, Key::Clock | Key::ChapterLeft | Key::BookLeft))
                .collect();
        keys.sort_by_key(|k| format!("{k:?}"));
        for (i, key) in keys.into_iter().enumerate() {
            s.text(key, texts[i % texts.len()]);
        }
        s.text(Key::SshAddress, texts[3]);
        s.int(Key::NoticeCount, 40);
        for i in 0..40 {
            s.text(Key::NoticeText(i), texts[i % texts.len()]);
        }
        s.int(Key::SubfolderCount, 30);
        for i in 0..30 {
            s.text(Key::SubfolderName(i), texts[i % texts.len()]);
        }
        s.int(Key::FailedCount, 30);
        for i in 0..30 {
            s.text(Key::FailedName(i), texts[i % texts.len()]);
        }
        for i in 0..6 {
            s.text(Key::ResultTitle(i), texts[i % texts.len()]);
        }
        s.int(Key::FoundCount, 30);
        for i in 0..30 {
            s.text(Key::FoundTitle(i), texts[i % texts.len()]);
            s.text(Key::FoundNote(i), texts[(i + 1) % texts.len()]);
        }
        s
    }
}

impl Data for Sample {
    fn get(&self, key: Key) -> Value<'_> {
        match self.0.get(&key) {
            None => Value::None,
            Some(Owned::Bool(b)) => Value::Bool(*b),
            Some(Owned::Int(n)) => Value::Int(*n),
            Some(Owned::Text(t)) => Value::Text(t),
        }
    }

    fn set(&mut self, key: Key, value: Value<'_>) {
        let owned = match value {
            Value::None => {
                self.0.remove(&key);
                return;
            }
            Value::Bool(b) => Owned::Bool(b),
            Value::Int(n) => Owned::Int(n),
            Value::Text(t) => Owned::Text(t.to_owned()),
        };
        self.0.insert(key, owned);
    }
}

pub fn fonts() -> Fonts {
    Fonts::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts")).expect("the fonts")
}

pub const PAGES: [(&str, ScreenId); 32] = [
    ("settings", ScreenId::Settings),
    ("wifi", ScreenId::Wifi),
    ("ssh", ScreenId::Ssh),
    ("book-sources", ScreenId::BookSources),
    ("book-source", ScreenId::BookSource),
    ("display", ScreenId::Display),
    ("reading-defaults", ScreenId::ReadingDefaults),
    ("font-list", ScreenId::FontList(Language::Bangla)),
    ("status-line", ScreenId::StatusLine),
    ("dictionaries", ScreenId::Dictionaries),
    ("gestures", ScreenId::Gestures),
    ("daily-goal", ScreenId::DailyGoal),
    ("sleep", ScreenId::Sleep),
    ("sleep-picture", ScreenId::SleepPicture),
    ("time-sync", ScreenId::TimeSync),
    ("usb", ScreenId::Usb),
    ("about", ScreenId::About),
    ("search", ScreenId::TextEntry(Purpose::Search)),
    ("password", ScreenId::TextEntry(Purpose::Password)),
    (
        "book-source-search",
        ScreenId::TextEntry(Purpose::BookSourceSearch),
    ),
    ("panel", ScreenId::Panel),
    ("exit", ScreenId::Exit),
    ("menu", ScreenId::Menu),
    ("library", ScreenId::Library),
    ("folder-picker", ScreenId::FolderPicker),
    ("unreadable", ScreenId::Unreadable),
    ("keyboard-languages", ScreenId::Keyboard),
    ("rebuild", ScreenId::Rebuild),
    ("languages", ScreenId::Languages),
    ("credits", ScreenId::Credits),
    ("licences", ScreenId::Licences),
    ("licence", ScreenId::Licence(1)),
];

/// A new interface with `page` drawn on an empty canvas.
pub fn show(
    screen_size: ScreenSize,
    page: ScreenId,
    data: &dyn Data,
    fonts: &mut Fonts,
) -> (Ui, Canvas) {
    let mut ui = Ui::new(screen_size);
    let mut canvas = Canvas::new(screen_size.width as u32, screen_size.height as u32);
    ui.open(page);
    ui.render(&mut canvas, fonts, data);
    (ui, canvas)
}

/// Saves a picture in the panel's 16 greys.
pub fn save(path: &Path, canvas: &Canvas) {
    let file = std::fs::File::create(path).expect("a picture file");
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        canvas.width() as u32,
        canvas.height() as u32,
    );
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Four);
    encoder.set_compression(png::Compression::High);
    let packed: Vec<u8> = canvas
        .pixels
        .chunks_exact(canvas.width() as usize)
        .flat_map(|row| {
            row.chunks(2).map(|two| {
                let high = sixteen(two[0]);
                let low = two.get(1).map_or(0, |&p| sixteen(p));
                high << 4 | low
            })
        })
        .collect();
    let mut writer = encoder.write_header().expect("a header");
    writer.write_image_data(&packed).expect("the pixels");
}

pub fn sixteen(grey: u8) -> u8 {
    ((u16::from(grey) + 8) / 17) as u8
}

/// The sixteen-grey values of a saved picture.
pub fn load(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    reader.next_frame(&mut pixels).ok()?;
    Some(pixels.into_iter().map(sixteen).collect())
}

/// The middle of the control that does `act`.
pub fn centre(ui: &Ui, act: ui::widgets::Act) -> (i32, i32) {
    // The smallest: a dialog's backdrop does "back" too.
    let area = ui
        .nodes()
        .iter()
        .filter(|n| n.act == Some(act))
        .map(|n| n.area)
        .min_by_key(|a| a.w * a.h)
        .unwrap_or_else(|| panic!("nothing does {act:?}"));
    (area.x + area.w / 2, area.y + area.h / 2)
}
