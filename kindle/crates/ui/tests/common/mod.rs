//! Made-up data and helpers for the tests.

#![allow(dead_code)]

use std::collections::HashMap;
use std::path::Path;

use ui::canvas::Canvas;
use ui::data::{Data, Key, Language, Picture, Purpose, Value};
use ui::screens::Page;
use ui::text::Fonts;
use ui::ui::Ui;
use ui::widgets::Look;

#[derive(Clone)]
enum Owned {
    Bool(bool),
    Int(i64),
    Text(String),
}

/// Keeps whatever is set, and starts as the design's screens show things.
#[derive(Default, Clone)]
pub struct Sample(HashMap<Key, Owned>, Vec<u8>);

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
        s.int(Key::SshPort, 2222);
        s.int(Key::SshKeys, 1);
        s.yes(Key::SshStopOnExit);
        s.int(Key::RefreshEvery, 1);
        for key in [
            Key::RefreshAtChapter,
            Key::RefreshPictures,
            Key::EdgeSwipeLight,
            Key::OwnLook,
            Key::CloseButton,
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
        s.text(Key::EnglishLook, "Size 28 · 100%");
        s.text(Key::BengaliLook, "Size 28 · 100%");
        s.text(Key::UrduLook, "Size 30 · 140%");
        for (language, font) in [
            (Language::English, "Kashkol Serif"),
            (Language::Bengali, "Kashkol Serif"),
            (Language::Urdu, "Noto Nastaliq Urdu"),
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
        s.int(Key::SleepScreen, 2);
        s.int(Key::SleepAfter, 1);
        s.int(Key::BatteryShownBelow, 2);
        s.int(Key::PictureCount, 12);
        s.text(Key::TimeZone, "UTC +6");
        s.text(Key::ClockStyle, "24 hour");
        s.text(Key::Version, "0.1");
        s.text(Key::StartedWith, "Start Kashkol (no framework)");
        s.text(Key::Device, "Paperwhite 4");
        s.text(Key::Screen, "1072 × 1448, 300 ppi");
        s.text(Key::StorageFree, "5.2 GB");
        s.int(Key::Books, 91);

        s.int(Key::CatalogueCount, 3);
        for (i, (name, note)) in [
            ("My Calibre library", "On your own computer, over Wi-Fi"),
            ("Project Gutenberg", "Free public-domain books"),
            ("Standard Ebooks", "Carefully made public-domain books"),
        ]
        .into_iter()
        .enumerate()
        {
            s.text(Key::CatalogueName(i), name);
            s.text(Key::CatalogueNote(i), note);
        }
        s.text(Key::CatalogueTitle, "My Calibre library");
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
        // Stripes, as large as a thumbnail at 300 ppi.
        s.1 = (0..156 * 208)
            .map(|i| {
                if (i / 156 + i % 156) / 24 % 2 == 0 {
                    0x55
                } else {
                    0xee
                }
            })
            .collect();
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

    fn picture(&self, which: Picture, width: usize, height: usize) -> Option<&[u8]> {
        let wanted = matches!(which, Picture::Sleep(_)) && width * height == self.1.len();
        wanted.then_some(&self.1[..])
    }
}

pub fn fonts() -> Fonts {
    Fonts::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts")).expect("the fonts")
}

pub const PAGES: [(&str, Page); 31] = [
    ("settings", Page::Settings),
    ("wifi", Page::Wifi),
    ("ssh", Page::Ssh),
    ("catalogues", Page::Catalogues),
    ("catalogue", Page::Catalogue),
    ("display", Page::Display),
    ("reading-defaults", Page::ReadingDefaults),
    ("font-list", Page::FontList(Language::Bengali)),
    ("status-line", Page::StatusLine),
    ("dictionaries", Page::Dictionaries),
    ("gestures", Page::Gestures),
    ("sleep", Page::Sleep),
    ("sleep-picture", Page::SleepPicture),
    ("time-sync", Page::TimeSync),
    ("usb", Page::Usb),
    ("about", Page::About),
    ("search", Page::TextEntry(Purpose::Search)),
    ("password", Page::TextEntry(Purpose::Password)),
    (
        "catalogue-search",
        Page::TextEntry(Purpose::CatalogueSearch),
    ),
    ("panel", Page::Panel),
    ("exit", Page::Exit),
    ("menu", Page::Menu),
    ("library", Page::Library),
    ("folder-picker", Page::FolderPicker),
    ("unreadable", Page::Unreadable),
    ("keyboard-languages", Page::Keyboard),
    ("rebuild", Page::Rebuild),
    ("languages", Page::Languages),
    ("credits", Page::Credits),
    ("licences", Page::Licences),
    ("licence", Page::Licence(1)),
];

/// A new interface with `page` drawn on an empty canvas.
pub fn show(look: Look, page: Page, data: &dyn Data, fonts: &mut Fonts) -> (Ui, Canvas) {
    let mut ui = Ui::new(look);
    let mut canvas = Canvas::new(look.width as u32, look.height as u32);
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
