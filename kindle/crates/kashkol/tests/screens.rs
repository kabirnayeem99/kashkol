//! Whole screens with made-up books: golden pictures at the Paperwhite 4's size,
//! the other screen sizes, KOReader's custom details and a thousand books.
//!
//! Needs the fonts, with `NotoNastaliqUrdu-Regular.ttf` among them:
//! `KASHKOL_FONTS`, else `kindle/fonts`. `KASHKOL_BLESS=1` rewrites the goldens.

use std::fs::{self, File, FileTimes};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kashkol::app::{App, Device, Ended, Event, Limits};
use kashkol::canvas::{Canvas, Rect};
use kashkol::desktop::write_png;
use kashkol::layout::{Key, Layout};
use kashkol::library::Library;
use kashkol::loading::Loading;
use kashkol::log::Log;
use kashkol::screens::library::{cover_area, test_area};
use kashkol::screens::untested::continue_area;
use kashkol::screens::{Refresh, Stats, back_area, exit_area};
use kashkol::text::Fonts;
use kashkol::touch::Gesture;

fn fonts_folder() -> PathBuf {
    std::env::var_os("KASHKOL_FONTS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts"),
        PathBuf::from,
    )
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |c, _| {
            (c >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(c & 1))
        })
    })
}

/// A ZIP of stored entries.
fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, data) in entries {
        let offset = out.len() as u32;
        // Sizes and checksum, shared by both headers.
        // Version, flags, method, time and date.
        let mut common = vec![0; 10];
        common[..2].copy_from_slice(&20u16.to_le_bytes());
        common.extend(crc32(data).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(*data);
        directory.extend(b"PK\x01\x02");
        directory.extend(20u16.to_le_bytes());
        directory.extend(&common);
        directory.extend([0; 10]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let (at, length) = (out.len() as u32, directory.len() as u32);
    out.extend(directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend(length.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// A wide striped picture, so that cropping shows.
fn picture(seed: u32) -> Vec<u8> {
    let (width, height) = (300u32, 320u32);
    let pixels: Vec<u8> = (0..width * height)
        .map(|i| {
            let (x, y) = (i % width, i / width);
            (((x / (12 + seed * 7)) + (y / 40)) % 2 * 150 + y / 4) as u8
        })
        .collect();
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
    data
}

fn epub(title: &str, author: &str, description: &str, cover: Option<u32>) -> Vec<u8> {
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let item = if cover.is_some() {
        r#"<item id="c" href="cover.png" media-type="image/png" properties="cover-image"/>"#
    } else {
        ""
    };
    let opf = format!(
        r#"<?xml version="1.0"?><package version="3.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:description>{description}</dc:description></metadata><manifest>{item}</manifest><spine/></package>"#
    );
    let image = cover.map(picture).unwrap_or_default();
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("content.opf", opf.as_bytes()),
    ];
    if cover.is_some() {
        entries.push(("cover.png", &image));
    }
    zip(&entries)
}

struct Shelf(PathBuf);

impl Shelf {
    fn new(name: &str) -> Shelf {
        let path =
            std::env::temp_dir().join(format!("kashkol-shelf-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("books")).unwrap();
        Shelf(path)
    }

    /// `age` sets the last-read order: the smallest is shown first.
    fn add(&self, name: &str, data: &[u8], age: u64) {
        let path = self.0.join("books").join(name);
        fs::write(&path, data).unwrap();
        let time: SystemTime = UNIX_EPOCH + Duration::from_secs(1_700_000_000 - age);
        let file = File::options().write(true).open(path).unwrap();
        file.set_times(FileTimes::new().set_accessed(time).set_modified(time))
            .unwrap();
    }

    fn made_up(&self) {
        let english = "<p>A made-up story about a lighthouse &amp; its keeper, who counts ships \
            that never arrive.</p><p>Second paragraph.</p>";
        let bangla = "নদীর ধারে ছোট্ট একটি গ্রামের গল্প, যেখানে প্রতি সন্ধ্যায় বৃষ্টি নামে আর \
            মানুষেরা পুরোনো দিনের কথা বলে।";
        let urdu =
            "پرانے شہر کی گلیوں میں ایک لڑکا اپنی گم شدہ کتاب ڈھونڈتا ہے۔ یہ ایک فرضی کہانی ہے۔";
        let books = [
            ("The Lighthouse Ledger", "Ada Nobody", english, Some(1)),
            ("নদীর ওপারে", "কল্পিত লেখক", bangla, Some(2)),
            ("پرانے شہر کی کہانی", "فرضی مصنف", urdu, None),
            (
                "চাঁদের পাহাড়ে ক্ষুদ্র কর্ণফুলী শ্রাবণের বৃষ্টিতে ভেজা এক দীর্ঘ গল্প",
                "লেখক",
                bangla,
                None,
            ),
            (
                "An Extraordinarily Long Title About Nothing In Particular That Goes On And On",
                "A. Writer With A Very Long Name Indeed",
                english,
                Some(3),
            ),
            ("کتابوں کی دنیا", "مصنف", urdu, Some(4)),
        ];
        for (age, (title, author, description, cover)) in books.into_iter().enumerate() {
            let description = description
                .replace('<', "&lt;")
                .replace("&amp;", "&amp;amp;");
            self.add(
                &format!("{age}.epub"),
                &epub(title, author, &description, cover),
                age as u64,
            );
        }
    }

    fn app(&self, key: Key) -> App {
        let fonts = Fonts::open(&fonts_folder()).expect("set KASHKOL_FONTS to the font folder");
        let library = Library::open(&self.0.join("books"), Some(self.0.join("cache")));
        let stats = Stats {
            mode: "normal".into(),
            screen: "made up".into(),
            ..Stats::default()
        };
        App::new(
            fonts,
            library,
            stats,
            Log::new(self.0.join("log")),
            Layout::compute(key),
        )
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Last {
    picture: Vec<u8>,
    size: (i32, i32),
    idle: Option<mpsc::Sender<()>>,
}

impl Device for Last {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> io::Result<()> {
        self.picture.clone_from(&canvas.pixels);
        self.size = (canvas.width, canvas.height);
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn idle(&mut self) {
        if let Some(idle) = &self.idle {
            let _ = idle.send(());
        }
    }
}

/// Runs the events, waiting for each screen to finish, and returns the last one.
fn drive(app: &mut App, taps: &[(i32, i32)]) -> (Ended, Last) {
    let (sender, receiver) = mpsc::channel();
    let (idle, screen_done) = mpsc::channel();
    let taps = taps.to_vec();
    let player = std::thread::spawn(move || {
        for (x, y) in taps {
            if screen_done.recv().is_err() {
                return;
            }
            let _ = sender.send(Event::Touch(Gesture::Tap { x, y }));
        }
        let _ = screen_done.recv();
        let _ = sender.send(Event::Quit);
    });
    let mut device = Last {
        idle: Some(idle),
        ..Last::default()
    };
    let ended = app
        .run(
            &mut device,
            &receiver,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
    // The player waits for a screen that will not come after an exit.
    device.idle = None;
    player.join().unwrap();
    (ended, device)
}

fn centre(r: kashkol::canvas::Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

fn urdu_font() -> bool {
    let there = fonts_folder().join("NotoNastaliqUrdu-Regular.ttf").exists();
    if !there {
        eprintln!("SKIPPED: no NotoNastaliqUrdu-Regular.ttf in the font folder");
    }
    there
}

fn golden(name: &str, canvas: &Canvas) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("KASHKOL_BLESS").is_some() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_png(&path, canvas).unwrap();
        return;
    }
    let mut reader = png::Decoder::new(BufReader::new(File::open(&path).expect("no golden")))
        .read_info()
        .unwrap();
    let mut wanted = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut wanted).unwrap();
    let different = wanted
        .iter()
        .zip(&canvas.pixels)
        .filter(|(a, b)| a != b)
        .count();
    if wanted != canvas.pixels {
        let actual = std::env::temp_dir().join(format!("kashkol-{name}-actual.png"));
        write_png(&actual, canvas).unwrap();
        panic!(
            "{name}: {different} pixels differ, see {}",
            actual.display()
        );
    }
}

#[test]
fn golden_pictures() {
    if !urdu_font() {
        return;
    }
    let shelf = Shelf::new("golden");
    shelf.made_up();
    let layout = Layout::compute(Key::PW4);
    let shot = |name: &str, taps: &[(i32, i32)]| {
        let mut app = shelf.app(Key::PW4);
        let (_, last) = drive(&mut app, taps);
        let mut canvas = Canvas::new(last.size.0, last.size.1);
        canvas.pixels = last.picture;
        golden(name, &canvas);
    };
    shot("library", &[]);
    shot("details-english", &[centre(cover_area(&layout, 0))]);
    shot("details-urdu", &[centre(cover_area(&layout, 2))]);

    // The test page shows measured times, so it is drawn with fixed ones.
    let mut app = shelf.app(Key::PW4);
    app.stats.memory = "made up".into();
    app.stats.touch = Some((500, 1200));
    let mut context = kashkol::screens::Context {
        fonts: &mut app.fonts,
        library: &mut app.library,
        stats: &app.stats,
        layout,
    };
    use kashkol::screens::Screen;
    kashkol::screens::test_page::TestPage.draw(&mut app.canvas, &mut context);
    golden("test-page", &app.canvas);

    let mut context = kashkol::screens::Context {
        fonts: &mut app.fonts,
        library: &mut app.library,
        stats: &app.stats,
        layout,
    };
    let mut busy = kashkol::screens::busy::Busy {
        message: "Reading your books".into(),
        detail: "216 books found".into(),
    };
    app.canvas.clear();
    busy.draw(&mut app.canvas, &mut context);
    golden("reading", &app.canvas);
}

#[test]
fn every_screen_size_can_be_used() {
    let shelf = Shelf::new("sizes");
    shelf.made_up();
    for (width, height, dpi) in [
        (1072, 1448, 300),
        (1236, 1648, 300),
        (1264, 1680, 300),
        (600, 800, 167),
    ] {
        let key = Key {
            width,
            height,
            dpi,
            rotation: 0,
        };
        let layout = Layout::compute(key);
        let mut app = shelf.app(key);
        app.warn_untested();
        let taps = [
            // Anywhere else does nothing.
            (5, height / 2),
            centre(continue_area(&layout)),
            centre(cover_area(&layout, 1)),
            centre(back_area(&layout)),
            centre(test_area(&layout)),
            (width - 2, height - 2),
            centre(back_area(&layout)),
            centre(exit_area(&layout)),
        ];
        let (ended, last) = drive(&mut app, &taps);
        assert_eq!(ended, Ended::Exit, "{width}x{height}");
        assert_eq!(last.size, (width, height));
        assert_eq!(last.picture.len(), (width * height) as usize);
        assert_eq!(app.stats.touch, Some(centre(exit_area(&layout))));
    }
}

#[test]
fn koreaders_custom_cover_and_details_come_first() {
    let shelf = Shelf::new("custom");
    shelf.add(
        "Book.epub",
        &epub("Own Title", "Own Author", "Own words.", Some(1)),
        0,
    );
    let sdr = shelf.0.join("books/Book.sdr");
    fs::create_dir(&sdr).unwrap();
    fs::write(sdr.join("cover.png"), picture(9)).unwrap();
    let metadata = "return {\n    [\"custom_props\"] = {\n        [\"title\"] = \"Changed Title\",\n        [\"description\"] = \"<p>Changed words.</p>\",\n    },\n}\n";
    fs::write(sdr.join("custom_metadata.lua"), metadata).unwrap();
    let before: Vec<_> = fs::read_dir(&sdr)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();

    let mut app = shelf.app(Key::PW4);
    let card = app.library.card(0, (20, 30)).unwrap();
    assert_eq!(card.info.title, "Changed Title");
    assert_eq!(card.info.authors, "Own Author");
    assert_eq!(
        app.library.description(0).as_deref(),
        Some("Changed words.")
    );
    let custom = card.cover.unwrap();
    fs::remove_file(sdr.join("cover.png")).unwrap();
    let own = app.library.card(0, (20, 30)).unwrap().cover.unwrap();
    assert_ne!(custom, own, "the kept cover must follow the custom one");
    assert_eq!(before.len(), 2);
}

#[test]
fn a_thousand_books() {
    let shelf = Shelf::new("thousand");
    let data = epub("A Title", "An Author", "Words.", Some(1));
    for i in 0..1000 {
        shelf.add(&format!("{i:04}.epub"), &data, i);
    }
    let started = Instant::now();
    let mut app = shelf.app(Key::PW4);
    let layout = Layout::compute(Key::PW4);
    let listing = started.elapsed();
    assert_eq!(app.library.books.len(), 1000);
    let (sender, receiver) = mpsc::channel();
    for _ in 0..100 {
        sender
            .send(Event::Touch(Gesture::Swipe { dy: -1400 }))
            .unwrap();
    }
    let (x, y) = centre(exit_area(&layout));
    sender.send(Event::Touch(Gesture::Tap { x, y })).unwrap();
    let mut device = Last::default();
    let ended = app
        .run(
            &mut device,
            &receiver,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
    assert_eq!(ended, Ended::Exit);
    // 250 rows of four, three on screen.
    assert_eq!(app.top_row(), 247);
    eprintln!(
        "1000 books: listed in {listing:?}, 100 scrolls in {:?}, {}",
        started.elapsed() - listing,
        kashkol::app::memory()
    );
}

/// What was put on the screen: whole screens, or a part.
#[derive(Default)]
struct Shown(Vec<&'static str>);

impl Device for Shown {
    fn show(&mut self, _: &Canvas, refresh: Refresh) -> io::Result<()> {
        self.0.push(match refresh {
            Refresh::Partial => "partial",
            Refresh::Full => "full",
        });
        Ok(())
    }

    fn show_area(&mut self, _: &Canvas, area: Rect) -> io::Result<()> {
        assert!(area.h < 200, "only the count's line is refreshed");
        self.0.push("line");
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

/// An app still waiting for its list, and what delivers it.
fn waiting(shelf: &Shelf) -> (App, mpsc::Sender<Library>, Arc<AtomicUsize>) {
    let mut app = shelf.app(Key::PW4);
    app.library = Library::empty();
    let (deliver, done) = mpsc::channel();
    let found = Arc::new(AtomicUsize::new(0));
    app.wait_for_books(Loading::new(done, found.clone()));
    (app, deliver, found)
}

fn pause(milliseconds: u64) {
    std::thread::sleep(Duration::from_millis(milliseconds));
}

#[test]
fn a_slow_list_is_announced_and_counted() {
    let shelf = Shelf::new("slow");
    shelf.made_up();
    let (mut app, deliver, found) = waiting(&shelf);
    let (sender, receiver) = mpsc::channel();
    let library = Library::open(&shelf.0.join("books"), None);
    let player = std::thread::spawn(move || {
        pause(800);
        found.store(3, Ordering::Relaxed);
        // Two counts within a second of the last change: one update.
        pause(400);
        found.store(4, Ordering::Relaxed);
        pause(1500);
        // Nothing new: nothing is refreshed.
        pause(1200);
        deliver.send(library).unwrap();
        sender.send(Event::Listed).unwrap();
        pause(500);
        sender.send(Event::Quit).unwrap();
    });
    let mut device = Shown::default();
    let ended = app
        .run(
            &mut device,
            &receiver,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
    player.join().unwrap();
    assert_eq!(ended, Ended::Quit);
    assert_eq!(app.library.books.len(), 6);
    // The words, the count once, the books, their covers.
    assert_eq!(device.0, ["partial", "line", "full", "partial"]);
}

#[test]
fn exit_and_sleep_work_while_the_list_is_read() {
    let shelf = Shelf::new("leave");
    let (mut app, _deliver, _) = waiting(&shelf);
    let (sender, receiver) = mpsc::channel();
    let (x, y) = centre(exit_area(&Layout::compute(Key::PW4)));
    let player = std::thread::spawn(move || {
        // Before anything is shown, a touch is nobody's.
        sender.send(Event::Touch(Gesture::Tap { x, y })).unwrap();
        pause(800);
        sender.send(Event::Sleep).unwrap();
        pause(1300);
        sender.send(Event::Wake).unwrap();
        pause(300);
        sender.send(Event::Touch(Gesture::Tap { x, y })).unwrap();
        pause(2000);
    });
    let mut device = Shown::default();
    let ended = app
        .run(
            &mut device,
            &receiver,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
    player.join().unwrap();
    assert_eq!(ended, Ended::Exit);
    // Shown, nothing while asleep, shown again on waking.
    assert_eq!(device.0, ["partial", "full"]);
}
