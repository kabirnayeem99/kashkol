//! The settings screens, driven by taps as the frame drives them.
//! `KASHKOL_SHOTS=DIR` keeps a picture of each.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::fonts_folder;
use kashkol::app::Event;
use kashkol::canvas::{Canvas, Rect};
use kashkol::layout::{Key, Layout};
use kashkol::library::Library;
use kashkol::reading_look::Language;
use kashkol::reading_time::{self, DATABASE, Details};
use kashkol::screens::registry::{self, Place};
use kashkol::screens::{Book, Context, Outcome, Post, Refresh, Screen, Shared, Sources, Stats};
use kashkol::screens::{appearance, sleep};
use kashkol::text::Fonts;
use kashkol_engine::{Document, Look};
use kashkol_services::stats::Settings;
use kashkol_services::{Config, Services};
use reading_data::{AppSettings, FullRefresh, Locations, SleepScreen};

struct Frame {
    fonts: Fonts,
    library: Library,
    stats: Stats,
    shared: Shared,
    canvas: Canvas,
    book: Option<Fake>,
}

/// A book that only counts how often it is laid out.
struct Fake {
    path: PathBuf,
    language: &'static str,
    sidecar: reading_data::Book,
    look: Look,
    laid_out: u32,
}

impl Book for Fake {
    fn path(&self) -> &Path {
        &self.path
    }
    fn language(&self) -> &str {
        self.language
    }
    fn page(&self) -> u32 {
        0
    }
    fn pages(&self) -> u32 {
        10
    }
    fn chapter_title(&self) -> &str {
        ""
    }
    fn page_area(&self) -> Rect {
        Rect::new(0, 0, 1072, 1400)
    }
    fn document(&self) -> Option<&Document> {
        None
    }
    fn sidecar(&mut self) -> Option<&mut reading_data::Book> {
        Some(&mut self.sidecar)
    }
    fn go_to(&mut self, _: u32) {}
    fn look(&self) -> &Look {
        &self.look
    }
    fn set_look(&mut self, look: Look) -> bool {
        self.look = look;
        self.laid_out += 1;
        true
    }
    fn take_changed(&mut self) -> bool {
        false
    }
}

impl Frame {
    fn new(root: &Path) -> Frame {
        Frame {
            fonts: Fonts::open(&fonts_folder()).unwrap(),
            library: Library::empty(),
            stats: Stats::default(),
            shared: Shared::new(Sources {
                fonts: fonts_folder(),
                settings: Some(root.join("settings.txt")),
                ..Sources::default()
            }),
            canvas: Canvas::new(1072, 1448),
            book: None,
        }
    }

    fn with<T>(&mut self, f: impl FnOnce(&mut Context, &mut Canvas) -> T) -> T {
        let book = self.book.as_mut().map(|b| b as &mut dyn Book);
        let mut context = Context {
            fonts: &mut self.fonts,
            library: &mut self.library,
            stats: &self.stats,
            layout: Layout::compute(Key::PW4),
            shared: &mut self.shared,
            book,
        };
        f(&mut context, &mut self.canvas)
    }

    fn draw(&mut self, screen: &mut dyn Screen, name: &str) {
        self.canvas = Canvas::new(1072, 1448);
        self.with(|context, canvas| screen.draw(canvas, context));
        assert!(
            self.canvas.pixels.iter().any(|&p| p < 128),
            "{name} is empty"
        );
        self.shot(name);
    }

    fn shot(&self, name: &str) {
        if let Some(folder) = std::env::var_os("KASHKOL_SHOTS") {
            let file = PathBuf::from(folder).join(format!("{name}.png"));
            kashkol::desktop::write_png(&file, &self.canvas).unwrap();
        }
    }

    fn tap(&mut self, screen: &mut dyn Screen, x: i32, y: i32) -> Outcome {
        self.with(|context, _| screen.tap(x, y, context))
    }
}

#[test]
fn settings_are_changed_by_taps_and_written() {
    let root = std::env::temp_dir().join(format!("kashkol-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let file = root.join("settings.txt");
    let mut frame = Frame::new(&root);
    let mut screen = frame
        .with(|context, _| registry::open(Place::Settings, context))
        .unwrap();
    frame.draw(screen.as_mut(), "settings");
    for (name, row, taps) in PAGES {
        let mut screen = frame
            .with(|context, _| registry::open(Place::Settings, context))
            .unwrap();
        frame.draw(screen.as_mut(), "settings");
        frame.tap(screen.as_mut(), 500, row);
        frame.draw(screen.as_mut(), name);
        for &(x, y) in taps {
            frame.tap(screen.as_mut(), x, y);
        }
        frame.draw(screen.as_mut(), &format!("{name}-after"));
    }
    // Waits for the writer.
    drop(frame);
    let kept = AppSettings::load(&file).unwrap().0;
    assert_eq!(kept.full_refresh, FullRefresh::EveryPage);
    assert!(kept.swipe_pages);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn several_quick_taps_on_the_aa_sheet_lay_the_book_out_once() {
    let root = std::env::temp_dir().join(format!("kashkol-aa-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("Walden.epub");
    std::fs::write(&path, vec![1u8; 5000]).unwrap();
    let mut frame = Frame::new(&root);
    let (sender, events) = mpsc::channel();
    frame.shared.post = Post::new(sender);
    frame.book = Some(Fake {
        sidecar: Locations::default().open(path.to_str().unwrap()).unwrap(),
        path,
        language: "en",
        look: Look::default(),
        laid_out: 0,
    });
    let mut sheet = frame
        .with(|context, _| registry::open(Place::Appearance, context))
        .unwrap();
    let top = 1448 - 817;
    frame.draw(sheet.as_mut(), "aa-font");
    // Three steps larger.
    for _ in 0..3 {
        frame.tap(sheet.as_mut(), 960, top + 495);
    }
    frame.draw(sheet.as_mut(), "aa-font-larger");
    let mut laid = 0;
    while let Ok(Event::Message(message)) = events.recv_timeout(Duration::from_secs(2)) {
        let outcome = frame.with(|context, _| sheet.event(&*message.0, context));
        laid += u32::from(outcome == Outcome::Redraw(Refresh::Page));
    }
    let book = frame.book.as_mut().unwrap();
    assert_eq!((laid, book.laid_out), (1, 1));
    assert_eq!(book.sidecar.look().font_size, Some(36.0));

    for (x, name) in [(161, "aa-themes"), (661, "aa-layout"), (911, "aa-more")] {
        frame.tap(sheet.as_mut(), x, top + 50);
        frame.draw(sheet.as_mut(), name);
    }
    // The book's fonts: on, and then as the settings say.
    frame.tap(sheet.as_mut(), 680, top + 490);
    let sidecar = &frame.book.as_mut().unwrap().sidecar;
    assert_eq!(sidecar.look().publisher_fonts, Some(true));
    frame.tap(sheet.as_mut(), 300, top + 490);
    let sidecar = &frame.book.as_mut().unwrap().sidecar;
    assert_eq!(sidecar.look().publisher_fonts, None);
    // Closing does not wait.
    let before = frame.book.as_ref().unwrap().laid_out;
    // Still on More: the publisher's style is left out.
    frame.tap(sheet.as_mut(), 900, top + 292);
    assert_eq!(frame.tap(sheet.as_mut(), 500, 100), Outcome::Back);
    assert_eq!(frame.book.as_ref().unwrap().laid_out, before + 1);

    let mut page = appearance::defaults(Language::Urdu);
    frame.draw(page.as_mut(), "defaults-urdu");
    frame.tap(page.as_mut(), 960, 480 + 65);
    drop(frame);
    let kept = AppSettings::load(&root.join("settings.txt")).unwrap().0;
    assert_eq!((kept.urdu_size, kept.english_size), (30, 28));
    let _ = std::fs::remove_dir_all(root);
}

/// Draws what was posted since, waiting for the first of it.
fn answered(frame: &mut Frame, screen: &mut dyn Screen, events: &mpsc::Receiver<Event>) {
    let Ok(Event::Message(message)) = events.recv_timeout(Duration::from_secs(5)) else {
        panic!("no answer");
    };
    let outcome = frame.with(|context, _| screen.event(&*message.0, context));
    assert_eq!(outcome, Outcome::Update(Refresh::Partial));
}

#[test]
fn the_statistics_show_what_was_read() {
    let root = std::env::temp_dir().join(format!("kashkol-stats-screens-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut frame = Frame::new(&root);
    let (sender, events) = mpsc::channel();
    frame.shared.post = Post::new(sender);
    let services = Services::new(Config {
        dictionaries: root.join("dictionaries"),
        statistics: root.join(DATABASE),
        statistics_settings: Settings::default(),
        data: root.clone(),
        app_version: "test".into(),
        category_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(|| {}),
    });
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let books = [
        ("Walden", "en", 1u8),
        ("নদীর ধারে", "bn", 2),
        ("دیوان", "ur", 3),
    ];
    for day in (0..40).rev() {
        let (title, language, n) = books[(day % 5).min(2) as usize];
        let path = root.join(format!("{n}.epub"));
        std::fs::write(&path, vec![n; 5000]).unwrap();
        let details = Details {
            title: Some(title.into()),
            language: Some(language.into()),
            ..Details::default()
        };
        // Earlier days, and today a little before now.
        let start = now - 86_400 * day - 4000;
        let from = 40 - day as u32;
        let lane = &services.statistics;
        reading_time::open(lane, path, details, 280, from * 3, start);
        for page in 1..=(3 + day % 4 * 12) as u32 {
            reading_time::turn(lane, from * 3 + page, start + i64::from(page) * 90);
        }
        reading_time::close(lane, start + 3900).wait();
    }
    frame.shared.services = Some(services);

    let mut screen = frame
        .with(|context, _| registry::open(Place::Statistics, context))
        .unwrap();
    frame.draw(screen.as_mut(), "stats-waiting");
    answered(&mut frame, screen.as_mut(), &events);
    frame.draw(screen.as_mut(), "stats-overview");
    for (x, name) in [
        (411, "stats-time"),
        (661, "stats-books"),
        (911, "stats-calendar"),
    ] {
        frame.tap(screen.as_mut(), x, 235);
        answered(&mut frame, screen.as_mut(), &events);
        frame.draw(screen.as_mut(), name);
    }
    // A day with reading on it, and then its first book.
    let mut day = None;
    for (x, y) in (0..42).map(|i| (116 + 139 * (i % 7), 520 + 124 * (i / 7))) {
        if let Outcome::Push(pushed) = frame.tap(screen.as_mut(), x, y) {
            day = Some(pushed);
            break;
        }
    }
    let mut day = day.expect("a day to open");
    answered(&mut frame, day.as_mut(), &events);
    frame.draw(day.as_mut(), "stats-day");
    let Outcome::Push(mut book) = frame.tap(day.as_mut(), 500, 475) else {
        panic!("no book to open");
    };
    answered(&mut frame, book.as_mut(), &events);
    frame.draw(book.as_mut(), "stats-book");
    assert_eq!(frame.tap(book.as_mut(), 60, 130), Outcome::Back);
    drop(frame);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn every_sleep_screen_draws_something_and_is_kept() {
    let root = std::env::temp_dir().join(format!("kashkol-sleep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("sleep")).unwrap();
    // A picture, and one that is damaged and passed over.
    let mut own = Canvas::new(300, 400);
    own.fill(Rect::new(50, 50, 200, 200), 0);
    kashkol::desktop::write_png(&root.join("sleep/b.png"), &own).unwrap();
    std::fs::write(root.join("sleep/a.jpg"), b"not a picture").unwrap();
    let mut frame = Frame::new(&root);
    frame.shared.sources.cache = Some(root.join("cache"));
    let (sender, _events) = mpsc::channel();
    frame.shared.post = Post::new(sender);
    let services = Services::new(Config {
        dictionaries: root.join("dictionaries"),
        statistics: root.join(DATABASE),
        statistics_settings: Settings::default(),
        data: root.clone(),
        app_version: "test".into(),
        category_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(|| {}),
    });
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let path = root.join("Walden - Henry David Thoreau.epub");
    std::fs::write(&path, vec![9u8; 5000]).unwrap();
    let lane = &services.statistics;
    reading_time::open(lane, path.clone(), Details::default(), 100, 0, now - 300);
    for page in 1..=4 {
        reading_time::turn(lane, page, now - 300 + i64::from(page) * 60);
    }
    reading_time::close(lane, now).wait();
    frame.shared.services = Some(services);
    frame.book = Some(Fake {
        sidecar: Locations::default().open(path.to_str().unwrap()).unwrap(),
        path,
        language: "en",
        look: Look::default(),
        laid_out: 0,
    });

    let screens = [
        (SleepScreen::Statistics, "sleep-statistics"),
        (SleepScreen::Cover, "sleep-cover"),
        (SleepScreen::Pictures, "sleep-picture"),
        (SleepScreen::Drawing, "sleep-drawing"),
        (SleepScreen::Patterns, "sleep-pattern"),
        (SleepScreen::Blank, "sleep-blank"),
    ];
    for (turn, (kind, name)) in screens.into_iter().enumerate() {
        frame.shared.settings.sleep_screen = kind;
        frame.shared.settings.statistics_on_picture = name == "sleep-picture";
        frame.canvas = Canvas::new(1072, 1448);
        frame.canvas.fill(Rect::new(0, 0, 10, 10), 77);
        assert!(frame.with(|context, canvas| sleep::picture(canvas, context)));
        assert_eq!(frame.shared.settings.sleep_turn, turn as u32 + 1);
        let ink = frame.canvas.pixels.iter().filter(|&&p| p < 128).count();
        assert_eq!(ink == 0, kind == SleepScreen::Blank, "{name}");
        assert!(frame.canvas.pixels[0] != 77, "{name} drew all");
        frame.shot(name);
    }
    let kept = std::fs::read_dir(root.join("cache")).unwrap().flatten();
    let patterns = kept.filter(|e| e.file_name().to_string_lossy().starts_with("sleep-pattern"));
    assert_eq!(patterns.count(), 1);
    drop(frame);
    let _ = std::fs::remove_dir_all(root);
}

/// A name, the row of the first page, and what is tapped on the page it opens.
type Page = (&'static str, i32, &'static [(i32, i32)]);
const PAGES: [Page; 3] = [
    ("display", 245, &[(171, 384)]),
    ("reading", 355, &[]),
    ("gestures", 465, &[(957, 369)]),
];
