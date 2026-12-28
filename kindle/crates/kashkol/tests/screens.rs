//! Whole screens with made-up books: golden pictures at the Paperwhite 4's size,
//! the other screen sizes, KOReader's custom details and a thousand books.
//!
//! Needs the fonts, with `NotoNastaliqUrdu-Regular.ttf` among them:
//! `KASHKOL_FONTS`, else `kindle/fonts`. `KASHKOL_BLESS=1` rewrites the goldens.

mod common;

use common::{fonts_folder, golden, zip};
use std::fs::{self, File, FileTimes};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{io, path::PathBuf};

use kashkol::app::{App, Device, Ended, Event, Limits};
use kashkol::canvas::{Canvas, Rect};
use kashkol::cover_cache::{CachedCover, CoverCache};
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::library::{
    SORTS, SortMenu, cover_area, menu_area, menu_entries, menu_row, none_buttons,
};
use kashkol::screens::{Fixed, Refresh, TestPageFacts, exit_area, head_back_area};
use kashkol::screens::{details::Delete, untested::continue_area};
use kashkol::touch::Gesture;
use kashkol::view::{Item, Sort};
use kashkol::{catalogue::ReadingStatus, loading::Loading, log::Log, text::Fonts};
use ui::data::{Data, Key as Key_, Purpose, Value};
use ui::widgets::{Act, ScreenSize};
use ui::{keyboard::Press, screens::ScreenId, ui::Ui};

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

struct BooksFolder(PathBuf);

impl BooksFolder {
    fn new(name: &str) -> BooksFolder {
        let path =
            std::env::temp_dir().join(format!("kashkol-shelf-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("books")).unwrap();
        BooksFolder(path)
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

    fn app(&self, shape: ScreenShape) -> App {
        let fonts = Fonts::open(&fonts_folder()).expect("set KASHKOL_FONTS to the font folder");
        let covers = CoverCache::open(&self.0.join("books"), Some(self.0.join("cache")));
        let facts = TestPageFacts {
            mode: "normal".into(),
            screen: "made up".into(),
            ..TestPageFacts::default()
        };
        let mut app = App::new(
            fonts,
            covers,
            facts,
            Log::new(self.0.join("log")),
            ScreenMetrics::compute(shape),
        );
        // The status line of every picture: 10:42 with 76%.
        app.shared.fixed = Some(Fixed {
            time: 1_767_264_120,
            battery: Some((76, false)),
        });
        app
    }
}

impl Drop for BooksFolder {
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
fn drive(app: &mut App, gestures: &[Gesture]) -> (Ended, Last) {
    let (sender, receiver) = mpsc::channel();
    let (idle, screen_done) = mpsc::channel();
    let gestures = gestures.to_vec();
    let player = std::thread::spawn(move || {
        for gesture in gestures {
            if screen_done.recv().is_err() {
                return;
            }
            let _ = sender.send(Event::Touch(gesture));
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

fn tap((x, y): (i32, i32)) -> Gesture {
    Gesture::Tap { x, y }
}

/// A long press, which shows a book's details.
fn hold((x, y): (i32, i32)) -> Gesture {
    Gesture::Hold { x, y }
}

/// The menu, "Exit Kashkol" and "Exit to Kindle".
fn leave(metrics: &ScreenMetrics) -> [Gesture; 3] {
    let row = menu_row(metrics, menu_entries().len() - 1);
    [
        tap(centre(menu_area(metrics))),
        tap(centre(row)),
        tap((metrics.screen.width / 2, metrics.scale(636))),
    ]
}

fn urdu_font() -> bool {
    let there = fonts_folder().join("NotoNastaliqUrdu-Regular.ttf").exists();
    if !there {
        eprintln!("SKIPPED: no NotoNastaliqUrdu-Regular.ttf in the font folder");
    }
    there
}

#[test]
fn golden_pictures() {
    if !urdu_font() {
        return;
    }
    let folder = BooksFolder::new("golden");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let shot = |name: &str, gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        let (_, last) = drive(&mut app, gestures);
        let mut canvas = Canvas::new(last.size.0, last.size.1);
        canvas.pixels = last.picture;
        golden(name, &canvas);
    };
    shot("library", &[]);
    shot("details-english", &[hold(centre(cover_area(&metrics, 0)))]);
    shot("details-urdu", &[hold(centre(cover_area(&metrics, 2)))]);

    // The test page shows measured times, so it is drawn with fixed ones.
    let mut app = folder.app(ScreenShape::PW4);
    app.facts.memory = "made up".into();
    app.facts.touch = Some((500, 1200));
    let mut context = kashkol::screens::Context {
        fonts: &mut app.fonts,
        covers: &mut app.covers,
        facts: &app.facts,
        metrics,
        shared: &mut app.shared,
        book: None,
    };
    use kashkol::screens::Screen;
    kashkol::screens::test_page::TestPage.draw(&mut app.canvas, &mut context);
    golden("test-page", &app.canvas);

    let mut context = kashkol::screens::Context {
        fonts: &mut app.fonts,
        covers: &mut app.covers,
        facts: &app.facts,
        metrics,
        shared: &mut app.shared,
        book: None,
    };
    let mut busy = kashkol::screens::busy::Busy {
        message: "Reading your books".into(),
        detail: "216 books found".into(),
        close: false,
    };
    app.canvas.clear();
    busy.draw(&mut app.canvas, &mut context);
    golden("reading", &app.canvas);
}

#[test]
fn a_book_being_read_and_a_folder() {
    if !urdu_font() {
        return;
    }
    let folder = BooksFolder::new("reading-now");
    folder.made_up();
    let books = folder.0.join("books");
    fs::create_dir(books.join("Stories")).unwrap();
    for name in ["0.epub", "1.epub"] {
        fs::copy(books.join(name), books.join("Stories").join(name)).unwrap();
    }
    // A third row, to scroll to.
    for name in ["x.epub", "y.epub", "z.epub"] {
        fs::copy(books.join("2.epub"), books.join(name)).unwrap();
    }
    let data = folder.0.join("data");
    for (book, kept) in [
        ("1.epub", r#"return { ["percent_finished"] = 0.4 }"#),
        (
            "4.epub",
            r#"return { ["percent_finished"] = 1, ["summary"] = { ["status"] = "complete" } }"#,
        ),
    ] {
        let records = reading_data::RecordFolders::own(&data)
            .own_folder(books.join(book).to_str().unwrap())
            .unwrap();
        fs::create_dir_all(&records).unwrap();
        fs::write(records.join("metadata.epub.lua"), kept).unwrap();
    }
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let open = || {
        let mut app = folder.app(ScreenShape::PW4);
        app.covers = CoverCache::open_own(
            &books,
            Some(folder.0.join("cache")),
            Some(data.clone()),
            &Default::default(),
        );
        app
    };
    let shot = |name: &str, gestures: &[Gesture]| {
        let mut app = open();
        let (_, last) = drive(&mut app, gestures);
        let mut canvas = Canvas::new(last.size.0, last.size.1);
        canvas.pixels = last.picture;
        golden(name, &canvas);
    };
    let mut first = open();
    first
        .covers
        .library
        .set_time_left(std::path::Path::new("1.epub"), Some(5 * 3600));
    drop(first);
    shot("library-reading", &[]);
    // What was shown can be had again without opening the book.
    let mut app = open();
    drive(&mut app, &[]);
    let size = (214, 321);
    let book = books.join("1.epub");
    let kept = app.covers.cached_cover(&book, &metrics, size);
    assert!(matches!(&kept, CachedCover::Cover(pixels) if pixels.len() == 214 * 321));
    shot(
        "library-scrolled",
        &[Gesture::Swipe {
            x: 500,
            y: 1200,
            dy: -600,
        }],
    );
    shot(
        "library-folder",
        &[tap((metrics.margin() + 20, metrics.scale(700)))],
    );
    shot("library-menu", &[tap(centre(menu_area(&metrics)))]);
}

#[test]
fn every_entry_of_the_menu_opens_a_screen() {
    let folder = BooksFolder::new("menu");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let picture = |gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures).1.picture
    };
    let covers = picture(&[]);
    let menu = picture(&[tap(centre(menu_area(&metrics)))]);
    assert_ne!(covers, menu);
    for (at, label) in menu_entries().into_iter().enumerate() {
        let gestures = [
            tap(centre(menu_area(&metrics))),
            tap(centre(menu_row(&metrics, at))),
        ];
        let opened = picture(&gestures);
        assert!(opened != covers && opened != menu, "{label} does nothing");
    }
}

#[test]
fn a_book_is_marked_and_deleted() {
    let folder = BooksFolder::new("actions");
    folder.add("0.epub", &epub("Plain", "Nobody", "", None), 0);
    folder.add("1.epub", &epub("Other", "Nobody", "", None), 1);
    let books = folder.0.join("books");
    let data = folder.0.join("data");
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let app = || {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        app.shared.sources.data = Some(data.clone());
        app.covers = CoverCache::open_own(&books, None, Some(data.clone()), &Default::default());
        app
    };
    // Without a description the rows are File, Finished and Delete.
    let row = |n: i32| (500, metrics.scale(826 + 110 * (n - 1) + 55));
    let details = hold(centre(cover_area(&metrics, 0)));
    let mut first = app();
    drive(&mut first, &[details, tap(row(1))]);
    let kept = reading_data::RecordFolders::own(&data)
        .open(books.join("0.epub").to_str().unwrap())
        .unwrap();
    assert_eq!(kept.status(), Some(reading_data::ReadingStatus::Finished));
    let shown = &first.covers.library.catalogue.books;
    assert!(shown.iter().any(|b| b.status == ReadingStatus::Finished));

    let cancel = tap(centre(Delete::cancel_area(&metrics)));
    drive(&mut app(), &[details, tap(row(2)), cancel]);
    assert!(books.join("0.epub").is_file(), "Cancel removes nothing");
    let delete = tap(centre(Delete::delete_area(&metrics)));
    let mut last = app();
    drive(&mut last, &[details, tap(row(2)), delete]);
    assert!(!books.join("0.epub").exists());
    assert_eq!(last.covers.books.len(), 1);
}

#[test]
fn a_book_is_found_by_typing() {
    struct Nothing;
    impl Data for Nothing {
        fn get(&self, _: Key_) -> Value<'_> {
            Value::None
        }
        fn set(&mut self, _: Key_, _: Value<'_>) {}
    }
    let folder = BooksFolder::new("search");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    // Where the keys are, as the search screen lays them.
    let shape = ScreenShape::PW4;
    let mut ui = Ui::new(ScreenSize::new(shape.width, shape.height, shape.dpi));
    ui.open(ScreenId::TextEntry(Purpose::Search));
    let mut canvas = ui::canvas::Canvas::new(shape.width as u32, shape.height as u32);
    let mut fonts = ui::text::Fonts::open(&fonts_folder()).unwrap();
    ui.render(&mut canvas, &mut fonts, &Nothing);
    let key = |c: char| {
        let node = ui
            .nodes()
            .iter()
            .find(|n| n.act == Some(Act::Key(Press::Char(c))))
            .unwrap();
        let a = node.area;
        tap((a.x + a.w / 2, a.y + a.h / 2))
    };
    let picture = |gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures).1.picture
    };
    let open = tap((metrics.scale(200), metrics.header() / 2));
    let typed = [open, key('l'), key('i'), key('g')];
    assert_ne!(picture(&[open]), picture(&typed));
}

/// The longest head: a title of two lines, a series and a book begun.
#[test]
fn details_of_a_book_in_a_series() {
    let folder = BooksFolder::new("series");
    let series = r#"</dc:description><meta name="calibre:series" content="Harbour Tales"/><meta name="calibre:series_index" content="22"/><dc:description>"#;
    let title = "The Keeper Who Counted Ships That Never Arrive";
    folder.add("0.epub", &epub(title, "Ada Nobody", series, Some(1)), 0);
    let mut app = folder.app(ScreenShape::PW4);
    app.shared.sources.fonts = fonts_folder();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    drive(&mut app, &[hold(centre(cover_area(&metrics, 0)))]);
    golden("details-series", &app.canvas);
}

#[test]
fn the_delete_question() {
    let folder = BooksFolder::new("questions");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let shot = |name: &str, gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures);
        golden(name, &app.canvas);
    };
    // Delete is the last row of the details.
    let details = hold(centre(cover_area(&metrics, 1)));
    let row = (500, metrics.scale(920));
    shot("delete-question", &[details, tap(row)]);
}

/// Where the sort button is with no book being read.
fn sort_button(metrics: &ScreenMetrics) -> Gesture {
    let x = metrics.screen.width - metrics.margin() - 40;
    tap((x, metrics.scale(260)))
}

/// The row `at` of the box under it.
fn sort_row(metrics: &ScreenMetrics, at: usize) -> Gesture {
    let button = Rect {
        x: metrics.screen.width - metrics.margin() - metrics.scale(180),
        y: metrics.scale(192),
        w: metrics.scale(180),
        h: metrics.scale(136),
    };
    tap(centre(SortMenu::row(metrics, button, at)))
}

#[test]
fn the_sort_button_offers_the_orders_and_the_choice_is_kept() {
    let folder = BooksFolder::new("orders");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let data = folder.0.join("data");
    let app = || {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        app.covers = CoverCache::open_own(
            &folder.0.join("books"),
            None,
            Some(data.clone()),
            &Default::default(),
        );
        app
    };
    let first = app().covers.library.items.clone();
    for (at, (sort, ..)) in SORTS.iter().enumerate().rev() {
        let mut chosen = app();
        let picked = [sort_button(&metrics), sort_row(&metrics, at)];
        drive(&mut chosen, &picked);
        assert_eq!(chosen.covers.library.sort, *sort);
        assert_eq!(app().covers.library.sort, *sort, "kept");
        // The grid on the screen is in that order.
        let mut fresh = app();
        drive(&mut fresh, &[]);
        assert_eq!(chosen.canvas.pixels, fresh.canvas.pixels, "{sort:?}");
    }
    assert_eq!(app().covers.library.items, first);
    // Open, and closed by a tap beside it.
    let mut open = app();
    drive(&mut open, &[sort_button(&metrics)]);
    golden("sort-popup", &open.canvas);
    let mut closed = app();
    drive(&mut closed, &[sort_button(&metrics), tap((60, 1300))]);
    assert_eq!(closed.covers.library.sort, Sort::Recent);
    let mut plain = app();
    drive(&mut plain, &[]);
    assert_eq!(closed.canvas.pixels, plain.canvas.pixels);
}

/// Opened books come first at once, and after a start, with no check run.
#[test]
fn the_book_opened_last_is_in_front() {
    let folder = BooksFolder::new("recent");
    for (i, name) in ["a.epub", "b.epub", "c.epub"].iter().enumerate() {
        folder.add(name, &epub(name, "Nobody", "", None), 10 * i as u64);
    }
    let books = folder.0.join("books");
    let data = folder.0.join("data");
    let open = || CoverCache::open_own(&books, None, Some(data.clone()), &Default::default());
    let order = |covers: &CoverCache| -> Vec<String> {
        let library = &covers.library;
        let path = |item: &Item| match item {
            Item::Book(i) => library.catalogue.books[*i as usize]
                .path
                .display()
                .to_string(),
            Item::Folder { name, .. } => name.clone(),
            Item::Group { group, .. } => format!("{group:?}"),
        };
        library.items.iter().map(path).collect()
    };
    let front = |covers: &CoverCache| {
        let catalogue = &covers.library.catalogue;
        let current = catalogue.current()?;
        Some(catalogue.books[current].path.display().to_string())
    };
    let mut covers = open();
    // Never opened: the newest first.
    assert_eq!(order(&covers), ["a.epub", "b.epub", "c.epub"]);
    assert_eq!(front(&covers), None);
    let read = |name: &str, now| {
        let path = books.join(name);
        reading_data::note_read(&data, path.to_str().unwrap(), now).unwrap();
    };
    read("c.epub", 2_000_000_000);
    covers.library.notice_reading();
    assert_eq!(order(&covers), ["c.epub", "a.epub", "b.epub"]);
    assert_eq!(front(&covers).as_deref(), Some("c.epub"));
    // The clock was set back, as by an empty battery.
    read("b.epub", 100);
    // The start after that: the saved list is older than the record.
    let after = open();
    assert_eq!(order(&after), ["b.epub", "c.epub", "a.epub"]);
    assert_eq!(front(&after).as_deref(), Some("b.epub"));
    fs::remove_file(books.join("b.epub")).unwrap();
    let mut gone = open();
    gone.library.check(false);
    gone.library.finish();
    assert_eq!(order(&gone), ["c.epub", "a.epub"]);
    assert_eq!(front(&gone).as_deref(), Some("c.epub"));
}

#[test]
fn subjects_are_chips_and_the_sheet_is_behind_more() {
    let folder = BooksFolder::new("sheet");
    for (at, subject) in [
        "Poetry", "Poetry", "Poetry", "History", "History", "History", "Travel", "Travel", "Travel",
    ]
    .iter()
    .enumerate()
    {
        let subject =
            format!("</dc:description><dc:subject>{subject}</dc:subject><dc:description>");
        let name = format!("{at}.epub");
        folder.add(&name, &epub(&name, "Nobody", &subject, None), at as u64);
    }
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let shot = |gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.covers = CoverCache::open(&folder.0.join("books"), None);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures);
        app.canvas
    };
    golden("library-categories", &shot(&[]));
    let more = tap((600, metrics.scale(260)));
    golden("sort-sheet", &shot(&[more]));
}

/// A book deleted or renamed behind the app's back leaves the strip.
#[test]
fn a_book_gone_from_the_folder_leaves_the_strip() {
    let folder = BooksFolder::new("gone");
    for (i, name) in ["a.epub", "b.epub"].iter().enumerate() {
        folder.add(name, &epub(name, "Nobody", "", None), i as u64);
    }
    let books = folder.0.join("books");
    let data = folder.0.join("data");
    let path = books.join("b.epub");
    reading_data::note_read(&data, path.to_str().unwrap(), 2_000_000_000).unwrap();
    let mut app = folder.app(ScreenShape::PW4);
    app.shared.sources.fonts = fonts_folder();
    app.covers = CoverCache::open_own(&books, None, Some(data.clone()), &Default::default());
    drive(&mut app, &[]);
    fs::rename(&path, books.join("c.epub")).unwrap();
    // A tap on the strip, which finds it gone.
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    drive(&mut app, &[tap((500, metrics.scale(310)))]);
    app.covers.library.finish();
    app.covers.follow_library();
    let books = &app.covers.books;
    assert!(!books.contains(&path), "{books:?}");
    assert!(books.iter().any(|b| b.ends_with("c.epub")), "{books:?}");
    assert!(app.covers.library.catalogue.current().is_none());
}

#[test]
fn with_no_books_there_are_two_ways_to_one() {
    let folder = BooksFolder::new("none");
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let shot = |gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.covers = CoverCache::open(&folder.0.join("books"), None);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures);
        app.canvas
    };
    let none = shot(&[]);
    golden("library-none", &none);
    for button in none_buttons(&metrics) {
        assert_ne!(shot(&[tap(centre(button))]).pixels, none.pixels);
    }
}

#[test]
fn every_screen_size_can_be_used() {
    let folder = BooksFolder::new("sizes");
    folder.made_up();
    for (width, height, dpi) in [
        (1072, 1448, 300),
        (1236, 1648, 300),
        (1264, 1680, 300),
        (600, 800, 167),
    ] {
        let shape = ScreenShape {
            width,
            height,
            dpi,
            rotation: 0,
        };
        let metrics = ScreenMetrics::compute(shape);
        let mut app = folder.app(shape);
        app.warn_untested();
        let mut gestures = vec![
            // Anywhere else does nothing.
            tap((5, height / 2)),
            tap(centre(continue_area(&metrics))),
            hold(centre(cover_area(&metrics, 1))),
            tap(centre(head_back_area(&metrics))),
        ];
        gestures.extend(leave(&metrics));
        let (ended, last) = drive(&mut app, &gestures);
        assert_eq!(ended, Ended::Exit, "{width}x{height}");
        assert_eq!(last.size, (width, height));
        assert_eq!(last.picture.len(), (width * height) as usize);
    }
}

#[test]
fn the_users_custom_cover_and_details_come_first() {
    let folder = BooksFolder::new("custom");
    folder.add(
        "Book.epub",
        &epub("Own Title", "Own Author", "Own words.", Some(1)),
        0,
    );
    let data = folder.0.join("data");
    let book = folder.0.join("books/Book.epub");
    let sdr = reading_data::RecordFolders::own(&data)
        .own_folder(book.to_str().unwrap())
        .unwrap();
    fs::create_dir_all(&sdr).unwrap();
    fs::write(sdr.join("cover.png"), picture(9)).unwrap();
    let metadata = "return {\n    [\"custom_props\"] = {\n        [\"title\"] = \"Changed Title\",\n        [\"description\"] = \"<p>Changed words.</p>\",\n    },\n}\n";
    fs::write(sdr.join("custom_metadata.lua"), metadata).unwrap();
    let before: Vec<_> = fs::read_dir(&sdr)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();

    let mut app = folder.app(ScreenShape::PW4);
    app.covers = CoverCache::open_own(
        &folder.0.join("books"),
        Some(folder.0.join("cache")),
        Some(data),
        &Default::default(),
    );
    let card = app.covers.preview(0, (20, 30)).unwrap();
    assert_eq!(card.titles.title, "Changed Title");
    assert_eq!(card.titles.authors, "Own Author");
    assert_eq!(app.covers.description(0).as_deref(), Some("Changed words."));
    let custom = card.cover.unwrap();
    fs::remove_file(sdr.join("cover.png")).unwrap();
    let own = app.covers.preview(0, (20, 30)).unwrap().cover.unwrap();
    assert_ne!(custom, own, "the kept cover must follow the custom one");
    assert_eq!(before.len(), 2);
}

#[test]
fn a_thousand_books() {
    let folder = BooksFolder::new("thousand");
    let data = epub("A Title", "An Author", "Words.", Some(1));
    for i in 0..1000 {
        folder.add(&format!("{i:04}.epub"), &data, i);
    }
    let started = Instant::now();
    let mut app = folder.app(ScreenShape::PW4);
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let listing = started.elapsed();
    assert_eq!(app.covers.books.len(), 1000);
    let (sender, receiver) = mpsc::channel();
    for _ in 0..130 {
        sender
            .send(Event::Touch(Gesture::Swipe {
                x: 0,
                y: 1400,
                dy: -1400,
            }))
            .unwrap();
    }
    for gesture in leave(&metrics) {
        sender.send(Event::Touch(gesture)).unwrap();
    }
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
        "1000 books: listed in {listing:?}, 130 scrolls in {:?}, {}",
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
            Refresh::Page => "page",
            Refresh::Full => "full",
            Refresh::Fast => "fast",
        });
        Ok(())
    }

    fn show_area(&mut self, _: &Canvas, area: Rect, _: Refresh) -> io::Result<()> {
        assert!(area.h < 200, "only the count's line is refreshed");
        self.0.push("line");
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

/// An app still waiting for its list, and what delivers it.
fn waiting(folder: &BooksFolder) -> (App, mpsc::Sender<CoverCache>, Arc<AtomicUsize>) {
    let mut app = folder.app(ScreenShape::PW4);
    app.covers = CoverCache::empty();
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
    let folder = BooksFolder::new("slow");
    folder.made_up();
    let (mut app, deliver, found) = waiting(&folder);
    let (sender, receiver) = mpsc::channel();
    let covers = CoverCache::open(&folder.0.join("books"), None);
    let player = std::thread::spawn(move || {
        pause(800);
        found.store(3, Ordering::Relaxed);
        // Two counts within a second of the last change: one update.
        pause(400);
        found.store(4, Ordering::Relaxed);
        pause(1500);
        // Nothing new: nothing is refreshed.
        pause(1200);
        deliver.send(covers).unwrap();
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
    assert_eq!(app.covers.books.len(), 6);
    // The words, the count once, the books, their covers.
    assert_eq!(device.0, ["partial", "line", "full", "partial"]);
}

#[test]
fn exit_and_sleep_work_while_the_list_is_read() {
    let folder = BooksFolder::new("leave");
    let (mut app, _deliver, _) = waiting(&folder);
    let (sender, receiver) = mpsc::channel();
    let (x, y) = centre(exit_area(&ScreenMetrics::compute(ScreenShape::PW4)));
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
    // Shown, the sleep picture, nothing while asleep, shown again on waking.
    assert_eq!(device.0, ["partial", "full", "full"]);
}

/// The key of the search keyboard that types `c`.
fn letter(c: char) -> Gesture {
    struct Nothing;
    impl Data for Nothing {
        fn get(&self, _: Key_) -> Value<'_> {
            Value::None
        }
        fn set(&mut self, _: Key_, _: Value<'_>) {}
    }
    let shape = ScreenShape::PW4;
    let mut ui = Ui::new(ScreenSize::new(shape.width, shape.height, shape.dpi));
    ui.open(ScreenId::TextEntry(Purpose::Search));
    let mut canvas = ui::canvas::Canvas::new(shape.width as u32, shape.height as u32);
    let mut fonts = ui::text::Fonts::open(&fonts_folder()).unwrap();
    ui.render(&mut canvas, &mut fonts, &Nothing);
    let key = ui
        .nodes()
        .iter()
        .find(|n| n.act == Some(Act::Key(Press::Char(c))));
    let a = key.unwrap().area;
    tap((a.x + a.w / 2, a.y + a.h / 2))
}

/// A book of many pages.
fn long(title: &str) -> Vec<u8> {
    let text = format!("<p>{}</p>", "Boats came in before the rain. ".repeat(2)).repeat(150);
    let page = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>1</title></head><body>{text}</body></html>"#
    );
    let opf = format!(
        r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", page.as_bytes()),
    ])
}

/// The book opened last is in the strip as soon as the library is back,
/// whatever its mark, unless it is finished and was only looked at.
#[test]
fn the_book_read_from_the_search_is_in_the_strip() {
    use reading_data::{ReadingStatus, RecordFolders};
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let search = [tap((400, metrics.scale(135))), letter('z'), tap((500, 272))];
    let page = tap((900, 900));
    let leave_book = [tap((536, 724)), tap((86, 125))];
    let leave_search = tap((80, 153));
    // Bangla, Urdu, and a letter with its accent apart.
    let names = [
        "\u{9ac}\u{987} cafe\u{301}.epub",
        "\u{6a9}\u{62a}\u{627}\u{628}.epub",
        "plain.epub",
    ];
    let marks = [
        None,
        Some(ReadingStatus::Reading),
        Some(ReadingStatus::SetAside),
        Some(ReadingStatus::Finished),
    ];
    for (case, mark) in marks.into_iter().enumerate() {
        let name = names[case % names.len()];
        let folder = BooksFolder::new(&format!("strip-{case}"));
        folder.add(name, &long("Zeta"), 100);
        folder.add("other.epub", &long("Other"), 0);
        let books = folder.0.join("books");
        let data = folder.0.join("data");
        let target = books.join(name);
        // Books are only recorded once KOReader's data has been taken over.
        fs::create_dir_all(data.join("store")).unwrap();
        fs::write(data.join("store/done"), "version 1\n").unwrap();
        reading_data::note_read(&data, books.join("other.epub").to_str().unwrap(), 1_000).unwrap();
        if let Some(mark) = mark {
            let mut kept = RecordFolders::own(&data)
                .open(target.to_str().unwrap())
                .unwrap();
            kept.set_status(mark, "2026-12-01");
            kept.save().unwrap();
        }
        let app = || {
            let mut app = folder.app(ScreenShape::PW4);
            app.shared.sources.fonts = fonts_folder();
            app.shared.sources.data = Some(data.clone());
            let cache = Some(folder.0.join("cache"));
            app.covers =
                CoverCache::open_own(&books, cache, Some(data.clone()), &Default::default());
            app
        };
        let strip = |app: &App| {
            let catalogue = &app.covers.library.catalogue;
            let book = &catalogue.books[catalogue.current().expect("a strip")];
            (book.path.display().to_string(), book.permille)
        };
        let status = || {
            RecordFolders::own(&data)
                .open(target.to_str().unwrap())
                .unwrap()
                .status()
        };
        let finished = mark == Some(ReadingStatus::Finished);
        // Only looked at.
        let mut first = app();
        let gestures = [&search[..], &leave_book, &[leave_search]].concat();
        drive(&mut first, &gestures);
        assert!(data.join("store/history.lua").is_file());
        let wanted = if finished { "other.epub" } else { name };
        assert_eq!(strip(&first).0, wanted, "looked at, {mark:?}");
        // Read on.
        let mut second = app();
        let gestures = [
            &search[..],
            &[page, page, page],
            &leave_book,
            &[leave_search],
        ]
        .concat();
        drive(&mut second, &gestures);
        let (path, permille) = strip(&second);
        assert_eq!(path, name, "read, {mark:?}");
        assert!(permille > 0, "{mark:?}");
        let now = mark.or(Some(ReadingStatus::Reading));
        assert_eq!(status(), now, "the mark stays, {mark:?}");
        assert_eq!(
            strip(&app()),
            (path.clone(), permille),
            "next start, {mark:?}"
        );
        // Killed before anything more was saved of the list.
        let saved = fs::read(folder.0.join("cache/library.kki"));
        let mut third = app();
        let gestures = [&search[..], &[page, page, page], &leave_book].concat();
        drive(&mut third, &gestures);
        if let Ok(saved) = saved {
            fs::write(folder.0.join("cache/library.kki"), saved).unwrap();
        }
        assert!(strip(&app()).1 > permille, "after a kill, {mark:?}");
    }
}

/// The other ways to a book, and marking it finished afterwards.
#[test]
fn the_strip_follows_the_grid_a_folder_and_details() {
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    // The first cover of the grid under the strip, and "Read" in the details.
    let (first, read) = ((167, 708), (510, 326));
    let page = tap((900, 900));
    let leave_book = [tap((536, 724)), tap((86, 125))];
    let back = tap((80, 153));
    for (case, name) in ["z.epub", "f/z.epub", "z.epub"].into_iter().enumerate() {
        let folder = BooksFolder::new(&format!("routes-{case}"));
        let books = folder.0.join("books");
        let data = folder.0.join("data");
        fs::create_dir_all(books.join("f")).unwrap();
        fs::create_dir_all(data.join("store")).unwrap();
        fs::write(data.join("store/done"), "version 1\n").unwrap();
        folder.add(name, &long("Zeta"), 100);
        folder.add("other.epub", &long("Other"), 0);
        reading_data::note_read(&data, books.join("other.epub").to_str().unwrap(), 1_000).unwrap();
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        app.shared.sources.data = Some(data.clone());
        app.covers = CoverCache::open_own(&books, None, Some(data.clone()), &Default::default());
        let way = match case {
            0 => vec![tap(first)],
            1 => vec![tap(first), tap(centre(cover_area(&metrics, 0)))],
            _ => vec![hold(first), tap(read)],
        };
        let mut gestures = [&way[..], &[page, page], &leave_book].concat();
        if case > 0 {
            gestures.push(back);
        }
        drive(&mut app, &gestures);
        let catalogue = &app.covers.library.catalogue;
        let book = &catalogue.books[catalogue.current().unwrap()];
        assert_eq!(book.path.to_str(), Some(name), "case {case}");
        assert!(book.permille > 0, "case {case}");
        if case == 2 {
            // Marked finished after it was read: the next one has its place.
            let field = tap((400, metrics.scale(135)));
            let find = [field, letter('z'), hold((500, 272))];
            let finish = tap((500, metrics.scale(881)));
            drive(&mut app, &[&find[..], &[finish, back, back]].concat());
            let catalogue = &app.covers.library.catalogue;
            let book = &catalogue.books[catalogue.current().unwrap()];
            assert_eq!(book.path.to_str(), Some("other.epub"), "finished");
        }
    }
}
