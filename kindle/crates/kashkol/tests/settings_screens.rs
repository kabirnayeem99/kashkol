//! The settings screens, driven by taps as the frame drives them.
//! `KASHKOL_SHOTS=DIR` keeps a picture of each.

mod common;

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{fonts_folder, golden};
use kashkol::canvas::{Canvas, Rect};
use kashkol::cover_cache::CoverCache;
use kashkol::device::events::Event;
use kashkol::device::events::Post;
use kashkol::device::refresh::Refresh;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::reader::appearance::Language;
use kashkol::reader::reading_time::{self, BookDetails, DATABASE};
use kashkol::screens::registry::{self, ScreenName};
use kashkol::screens::{Context, Screen, ScreenRequest, Shared, ShownBook, Sources, TestPageFacts};
use kashkol::screens::{WorkerAnswered, appearance, calibre, sleep};
use kashkol::text::Fonts;
use kashkol_engine::{Document, PageStyle};
use kashkol_services::calibre::Server;
use kashkol_services::stats::Settings;
use kashkol_services::{Config, Workers};
use reading_data::{
    Annotation, AppSettings, FullRefresh, NewHighlight, RecordFolders, SleepScreen,
};

struct Frame {
    fonts: Fonts,
    covers: CoverCache,
    facts: TestPageFacts,
    shared: Shared,
    canvas: Canvas,
    book: Option<Fake>,
}

/// A book that only counts how often it is laid out.
struct Fake {
    path: PathBuf,
    language: &'static str,
    record: reading_data::ReadingRecord,
    style: PageStyle,
    laid_out: u32,
}

impl ShownBook for Fake {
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
    fn record(&mut self) -> Option<&mut reading_data::ReadingRecord> {
        Some(&mut self.record)
    }
    fn go_to(&mut self, _: u32) {}
    fn style(&self) -> &PageStyle {
        &self.style
    }
    fn set_style(&mut self, style: PageStyle) -> bool {
        self.style = style;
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
            covers: CoverCache::empty(),
            facts: TestPageFacts::default(),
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
        let book = self.book.as_mut().map(|b| b as &mut dyn ShownBook);
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: ScreenMetrics::compute(ScreenShape::PW4),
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
            kashkol::device::desktop::write_png(&file, &self.canvas).unwrap();
        }
    }

    fn tap(&mut self, screen: &mut dyn Screen, x: i32, y: i32) -> ScreenRequest {
        self.with(|context, _| screen.tap(x, y, context))
    }
}

#[test]
fn the_highlights_of_a_book() {
    let root = std::env::temp_dir().join(format!("kashkol-highlights-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("book.epub");
    std::fs::write(&path, vec![1u8; 5000]).unwrap();
    let mut record = RecordFolders::default()
        .open(path.to_str().unwrap())
        .unwrap();
    for (n, text) in ["A made-up line about the sea.", "Another, further on."]
        .into_iter()
        .enumerate()
    {
        let start = format!("/body/p[{n}]/text().0");
        record.put_annotation(Annotation::highlight(&NewHighlight {
            start: &start,
            end: &start,
            text,
            chapter: Some("The Harbour"),
            page_number: Some(1),
            drawer: "lighten",
            color: "gray",
            datetime: "2026-01-01 10:00:00",
        }));
    }
    let mut frame = Frame::new(&root);
    frame.book = Some(Fake {
        record,
        path,
        language: "en",
        style: PageStyle::default(),
        laid_out: 0,
    });
    let mut screen = frame
        .with(|context, _| registry::open(ScreenName::Highlights, context))
        .unwrap();
    frame.draw(screen.as_mut(), "highlights");
    golden("highlights", &frame.canvas);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn settings_are_changed_by_taps_and_written() {
    let root = std::env::temp_dir().join(format!("kashkol-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let file = root.join("settings.txt");
    let mut frame = Frame::new(&root);
    let mut screen = frame
        .with(|context, _| registry::open(ScreenName::Settings, context))
        .unwrap();
    frame.draw(screen.as_mut(), "settings");
    for (name, row, taps) in PAGES {
        let mut screen = frame
            .with(|context, _| registry::open(ScreenName::Settings, context))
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
    assert!(kept.faster_refresh);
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
        record: RecordFolders::default()
            .open(path.to_str().unwrap())
            .unwrap(),
        path,
        language: "en",
        style: PageStyle::default(),
        laid_out: 0,
    });
    let mut sheet = frame
        .with(|context, _| registry::open(ScreenName::Appearance, context))
        .unwrap();
    let top = 1448 - 930;
    frame.draw(sheet.as_mut(), "aa-font");
    // Three steps larger.
    for _ in 0..3 {
        frame.tap(sheet.as_mut(), 960, top + 294);
    }
    frame.draw(sheet.as_mut(), "aa-font-larger");
    let mut laid = 0;
    while let Ok(Event::Message(message)) = events.recv_timeout(Duration::from_secs(2)) {
        let request = frame.with(|context, _| sheet.event(&*message.0, context));
        laid += u32::from(request == ScreenRequest::Redraw(Refresh::Page));
    }
    let book = frame.book.as_mut().unwrap();
    assert_eq!((laid, book.laid_out), (1, 1));
    assert_eq!(book.record.appearance().font_size, Some(36.0));

    for (x, name) in [
        (136, "aa-themes"),
        (536, "aa-layout"),
        (736, "aa-text"),
        (936, "aa-more"),
    ] {
        frame.tap(sheet.as_mut(), x, top + 50);
        frame.draw(sheet.as_mut(), name);
    }
    // The book's fonts: on, and then as the settings say.
    frame.tap(sheet.as_mut(), 680, top + 490);
    let record = &frame.book.as_mut().unwrap().record;
    assert_eq!(record.appearance().publisher_fonts, Some(true));
    frame.tap(sheet.as_mut(), 300, top + 490);
    let record = &frame.book.as_mut().unwrap().record;
    assert_eq!(record.appearance().publisher_fonts, None);
    // Closing does not wait.
    let before = frame.book.as_ref().unwrap().laid_out;
    // Still on More: the publisher's style is left out.
    frame.tap(sheet.as_mut(), 900, top + 292);
    assert_eq!(frame.tap(sheet.as_mut(), 500, 100), ScreenRequest::Back);
    assert_eq!(frame.book.as_ref().unwrap().laid_out, before + 1);

    let mut page = appearance::defaults(Language::Urdu);
    frame.draw(page.as_mut(), "defaults-urdu");
    frame.tap(page.as_mut(), 960, 444);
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
    let request = frame.with(|context, _| screen.event(&*message.0, context));
    assert_eq!(request, ScreenRequest::Update(Refresh::Partial));
}

#[test]
fn the_statistics_show_what_was_read() {
    let root = std::env::temp_dir().join(format!("kashkol-stats-screens-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut frame = Frame::new(&root);
    let (sender, events) = mpsc::channel();
    frame.shared.post = Post::new(sender);
    let workers = Workers::new(Config {
        dictionaries: root.join("dictionaries"),
        statistics: root.join(DATABASE),
        statistics_settings: Settings::default(),
        data: root.clone(),
        app_version: "test".into(),
        subject_overrides: Vec::new(),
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
        let details = BookDetails {
            title: Some(title.into()),
            language: Some(language.into()),
            ..BookDetails::default()
        };
        // Earlier days, and today a little before now.
        let start = now - 86_400 * day - 4000;
        let from = 40 - day as u32;
        let lane = &workers.statistics;
        reading_time::open(lane, path, details, 280, from * 3, start);
        for page in 1..=(3 + day % 4 * 12) as u32 {
            reading_time::turn(lane, from * 3 + page, start + i64::from(page) * 90);
        }
        reading_time::close(lane, start + 3900).wait();
    }
    frame.shared.workers = Some(workers);
    frame.shared.settings.goal = reading_data::GoalKind::Minutes;

    let mut screen = frame
        .with(|context, _| registry::open(ScreenName::Statistics, context))
        .unwrap();
    frame.draw(screen.as_mut(), "stats-waiting");
    answered(&mut frame, screen.as_mut(), &events);
    frame.draw(screen.as_mut(), "stats-overview");
    for (x, name) in [
        (411, "stats-time"),
        (661, "stats-books"),
        (911, "stats-calendar"),
    ] {
        frame.tap(screen.as_mut(), x, 165);
        answered(&mut frame, screen.as_mut(), &events);
        frame.draw(screen.as_mut(), name);
    }
    // A tab reached from another looks as one drawn afresh, and all that
    // differs from what was there is told.
    for x in [411, 911, 661, 161, 911, 411] {
        let shown = frame.canvas.pixels.clone();
        frame.tap(screen.as_mut(), x, 165);
        let mut told = frame.with(|context, canvas| screen.update(canvas, context));
        // A tab seen before is complete at once, and its figures, worked out
        // anew, change nothing.
        answered(&mut frame, screen.as_mut(), &events);
        let again = frame.with(|context, canvas| screen.update(canvas, context));
        assert!(again.is_empty(), "drawn twice at {x}");
        told.extend(again);
        for (at, (was, is)) in shown.iter().zip(&frame.canvas.pixels).enumerate() {
            let (column, row) = ((at % 1072) as i32, (at / 1072) as i32);
            assert!(was == is || told.iter().any(|a| a.contains(column, row)));
        }
        let switched = frame.canvas.pixels.clone();
        frame.draw(screen.as_mut(), "stats-again");
        assert!(switched == frame.canvas.pixels, "left over at {x}");
    }
    frame.tap(screen.as_mut(), 911, 165);
    answered(&mut frame, screen.as_mut(), &events);
    frame.draw(screen.as_mut(), "stats-calendar");
    // A day with reading on it, and then its first book.
    let mut day = None;
    for (x, y) in (0..42).map(|i| (116 + 139 * (i % 7), 450 + 124 * (i / 7))) {
        if let ScreenRequest::Push(pushed) = frame.tap(screen.as_mut(), x, y) {
            day = Some(pushed);
            break;
        }
    }
    let mut day = day.expect("a day to open");
    answered(&mut frame, day.as_mut(), &events);
    frame.draw(day.as_mut(), "stats-day");
    let ScreenRequest::Push(mut book) = frame.tap(day.as_mut(), 500, 405) else {
        panic!("no book to open");
    };
    answered(&mut frame, book.as_mut(), &events);
    frame.draw(book.as_mut(), "stats-book");
    assert_eq!(frame.tap(book.as_mut(), 60, 60), ScreenRequest::Back);
    drop(frame);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_status_line_of_the_settings_shows_the_wifi() {
    let root = std::env::temp_dir().join(format!("kashkol-status-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut frame = Frame::new(&root);
    let [off, on] = [false, true].map(|wifi| {
        frame.shared.wifi = wifi;
        let mut screen = frame
            .with(|context, _| registry::open(ScreenName::Settings, context))
            .unwrap();
        frame.draw(screen.as_mut(), "settings-wifi");
        frame.canvas.pixels[..80 * 1072].to_vec()
    });
    assert!(off != on);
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
    kashkol::device::desktop::write_png(&root.join("sleep/b.png"), &own).unwrap();
    std::fs::write(root.join("sleep/a.jpg"), b"not a picture").unwrap();
    let mut frame = Frame::new(&root);
    frame.shared.sources.cache = Some(root.join("cache"));
    let (sender, _events) = mpsc::channel();
    frame.shared.post = Post::new(sender);
    let workers = Workers::new(Config {
        dictionaries: root.join("dictionaries"),
        statistics: root.join(DATABASE),
        statistics_settings: Settings::default(),
        data: root.clone(),
        app_version: "test".into(),
        subject_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(|| {}),
    });
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let path = root.join("Walden - Henry David Thoreau.epub");
    std::fs::write(&path, vec![9u8; 5000]).unwrap();
    let lane = &workers.statistics;
    reading_time::open(
        lane,
        path.clone(),
        BookDetails::default(),
        100,
        0,
        now - 300,
    );
    for page in 1..=4 {
        reading_time::turn(lane, page, now - 300 + i64::from(page) * 60);
    }
    reading_time::close(lane, now).wait();
    frame.shared.workers = Some(workers);
    frame.book = Some(Fake {
        record: RecordFolders::default()
            .open(path.to_str().unwrap())
            .unwrap(),
        path,
        language: "en",
        style: PageStyle::default(),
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
    ("display", 575, &[(281, 404), (171, 684)]),
    ("reading", 685, &[]),
    ("gestures", 905, &[(957, 369)]),
];

#[test]
fn calibre_is_connected_only_by_a_tap_and_its_ending_is_said() {
    let root = std::env::temp_dir().join(format!("kashkol-calibre-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    // A calibre that hangs up at once.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let accepted = Arc::new(AtomicBool::new(false));
    let seen = accepted.clone();
    std::thread::spawn(move || {
        if listener.accept().is_ok() {
            seen.store(true, Ordering::SeqCst);
        }
    });

    let mut frame = Frame::new(&root);
    let (sender, events) = mpsc::channel();
    frame.shared.post = Post::new(sender.clone());
    let post = Post::new(sender);
    frame.shared.workers = Some(Workers::new(Config {
        dictionaries: root.join("dictionaries"),
        statistics: root.join(DATABASE),
        statistics_settings: Settings::default(),
        data: root.clone(),
        app_version: "test".into(),
        subject_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(move || post.send(WorkerAnswered)),
    }));
    let mut screen = calibre::screen(Server::At {
        host: "127.0.0.1".into(),
        port,
    });
    // With Wi-Fi off the button leads to the quick panel.
    frame.draw(screen.as_mut(), "calibre-offline");
    assert_eq!(
        frame.tap(screen.as_mut(), 536, 1170),
        ScreenRequest::Open(ScreenName::QuickPanel)
    );
    frame.shared.wifi = true;
    frame.draw(screen.as_mut(), "calibre-idle");
    assert!(!accepted.load(Ordering::SeqCst));
    frame.tap(screen.as_mut(), 536, 1170);
    // Until the end is told, which changes the screen.
    answered(&mut frame, screen.as_mut(), &events);
    assert!(accepted.load(Ordering::SeqCst));
    frame.draw(screen.as_mut(), "calibre-ended");
    assert_eq!(frame.tap(screen.as_mut(), 60, 80), ScreenRequest::Back);
    drop(frame);
    let _ = std::fs::remove_dir_all(root);
}

/// A small calibre: the messages of its wireless device protocol, as
/// `[opcode, argument]` with their length before them.
mod calibre_like {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    pub const DEVICE: u64 = 3;
    pub const BOOK: u64 = 8;
    pub const INIT: u64 = 9;
    pub const NOOP: u64 = 12;
    pub const DELETE: u64 = 13;

    pub struct Calibre(pub TcpStream);

    impl Calibre {
        pub fn send(&mut self, op: u64, argument: &str) {
            let message = format!("[{op},{argument}]");
            write!(self.0, "{}{message}", message.len()).unwrap();
        }

        pub fn receive(&mut self) -> String {
            let mut digits = String::new();
            let mut byte = [0];
            loop {
                self.0.read_exact(&mut byte).unwrap();
                if byte[0] == b'[' {
                    break;
                }
                digits.push(byte[0] as char);
            }
            let mut rest = vec![0; digits.parse::<usize>().unwrap() - 1];
            self.0.read_exact(&mut rest).unwrap();
            format!("[{}", String::from_utf8(rest).unwrap())
        }

        pub fn call(&mut self, op: u64, argument: &str) -> String {
            self.send(op, argument);
            let answer = self.receive();
            assert!(answer.starts_with("[0,"), "{answer}");
            answer
        }

        pub fn greet(&mut self) {
            self.call(INIT, r#"{"calibre_version":[9,0,0]}"#);
            self.call(DEVICE, "{}");
        }

        /// Offers a book and sends the first `sent` bytes of it.
        pub fn book(&mut self, name: &str, content: &[u8], sent: usize) {
            let argument = format!(
                r#"{{"lpath":"{name}.txt","length":{},"wantsSendOkToSendbook":true,"thisBook":0,"totalBooks":2,"metadata":{{"uuid":"{name}","title":"{name}"}}}}"#,
                content.len()
            );
            self.call(BOOK, &argument);
            self.0.write_all(&content[..sent]).unwrap();
        }
    }
}

/// A Calibre screen connected to `script` over this machine, and what it
/// needs to answer.
fn calibre_session(
    root: &Path,
    script: impl FnOnce(calibre_like::Calibre) + Send + 'static,
) -> (
    Frame,
    Box<dyn Screen>,
    mpsc::Receiver<Event>,
    std::thread::JoinHandle<()>,
) {
    std::fs::create_dir_all(root.join("books")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let calibre = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        script(calibre_like::Calibre(stream));
    });
    let mut frame = Frame::new(root);
    frame.covers = CoverCache::open(&root.join("books"), None);
    let (sender, events) = mpsc::channel();
    frame.shared.post = Post::new(sender.clone());
    frame.shared.wifi = true;
    let post = Post::new(sender);
    frame.shared.workers = Some(Workers::new(Config {
        dictionaries: root.join("dictionaries"),
        statistics: root.join(DATABASE),
        statistics_settings: Settings::default(),
        data: root.to_owned(),
        app_version: "test".into(),
        subject_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(move || post.send(WorkerAnswered)),
    }));
    let mut screen = calibre::screen(Server::At {
        host: "127.0.0.1".into(),
        port,
    });
    frame.draw(screen.as_mut(), "calibre-idle");
    frame.tap(screen.as_mut(), 536, 1170);
    (frame, screen, events, calibre)
}

/// Passes the screen what arrives until `done`.
fn until(
    frame: &mut Frame,
    screen: &mut dyn Screen,
    events: &mpsc::Receiver<Event>,
    mut done: impl FnMut() -> bool,
) {
    let start = std::time::Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "stuck");
        if let Ok(Event::Message(message)) = events.recv_timeout(Duration::from_millis(100)) {
            frame.with(|context, _| screen.event(&*message.0, context));
        }
    }
    while let Ok(Event::Message(message)) = events.recv_timeout(Duration::from_millis(300)) {
        frame.with(|context, _| screen.event(&*message.0, context));
    }
}

/// How many books the library has once it has looked again.
fn shelved(frame: &mut Frame) -> usize {
    assert!(frame.covers.library.wants_check());
    let (sender, answer) = mpsc::channel();
    frame.covers.library.start(move || sender.send(()).unwrap());
    answer.recv_timeout(Duration::from_secs(20)).unwrap();
    frame.covers.take_check();
    frame.covers.library.catalogue.books.len()
}

fn files_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| !n.ends_with(".calibre"))
        .collect();
    names.sort();
    names
}

#[test]
fn calibre_sends_two_books_and_removes_only_after_a_yes() {
    let root = std::env::temp_dir().join(format!("kashkol-calibre-books-{}", std::process::id()));
    let (step, at) = mpsc::channel();
    let (mut frame, mut screen, events, calibre) = calibre_session(&root, move |mut calibre| {
        calibre.greet();
        for name in ["one", "two"] {
            calibre.book(name, b"some words", 10);
            calibre.call(calibre_like::NOOP, "{}");
        }
        step.send("sent").unwrap();
        // Refused, then accepted.
        for _ in 0..2 {
            calibre.send(calibre_like::DELETE, r#"{"lpaths":["one.txt"]}"#);
            step.send("asked").unwrap();
            calibre.receive();
            calibre.receive();
            step.send("answered").unwrap();
        }
        calibre.call(calibre_like::NOOP, r#"{"ejecting":true}"#);
    });
    let books = root.join("books");
    let wait = |frame: &mut Frame, screen: &mut dyn Screen, word: &str| {
        let mut seen = false;
        until(frame, screen, &events, || {
            seen = seen || at.try_recv() == Ok(word);
            seen
        });
    };
    wait(&mut frame, screen.as_mut(), "sent");
    assert_eq!(files_in(&books), ["one.txt", "two.txt"]);
    assert_eq!(shelved(&mut frame), 2);
    for keep in [true, false] {
        wait(&mut frame, screen.as_mut(), "asked");
        frame.draw(screen.as_mut(), "calibre-ask");
        frame.tap(screen.as_mut(), if keep { 200 } else { 800 }, 1170);
        wait(&mut frame, screen.as_mut(), "answered");
        assert_eq!(files_in(&books).len(), if keep { 2 } else { 1 });
    }
    calibre.join().unwrap();
    until(&mut frame, screen.as_mut(), &events, || true);
    frame.draw(screen.as_mut(), "calibre-ejected");
    assert_eq!(shelved(&mut frame), 1);
    drop(screen);
    drop(frame);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_cut_connection_and_leaving_leave_no_half_book() {
    for leave in [false, true] {
        let root = std::env::temp_dir().join(format!(
            "kashkol-calibre-cut-{leave}-{}",
            std::process::id()
        ));
        let (step, at) = mpsc::channel();
        let (cut, when) = mpsc::channel::<()>();
        let (mut frame, mut screen, events, calibre) =
            calibre_session(&root, move |mut calibre| {
                calibre.greet();
                calibre.book("half", &[b'x'; 100_000], 40_000);
                step.send(()).unwrap();
                // The cable is pulled, or the reader leaves.
                let _ = when.recv_timeout(Duration::from_secs(20));
            });
        let books = root.join("books");
        until(&mut frame, screen.as_mut(), &events, || {
            at.try_recv().is_ok()
        });
        if leave {
            // What Exit and Back do to the screen.
            screen.save_now();
        } else {
            drop(cut.clone());
            cut.send(()).unwrap();
            calibre.join().unwrap();
            until(&mut frame, screen.as_mut(), &events, || true);
            frame.draw(screen.as_mut(), "calibre-cut");
        }
        // Closing the workers waits for the connection to be gone.
        drop(screen);
        frame.shared.workers.take().unwrap().close();
        assert_eq!(files_in(&books), [""; 0], "leave: {leave}");
        let _ = std::fs::remove_dir_all(root);
    }
}
