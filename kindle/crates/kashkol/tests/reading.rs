//! The reading screen with made-up books. The engine is one for the process, so
//! everything is in one test.

mod common;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use common::{fonts_folder, zip};
use kashkol::app::{App, Limits};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::events::Post;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::reader::appearance::{BookLanguage, Language, page_style};
use kashkol::screens::library::cover_area;
use kashkol::screens::opening;
use kashkol::screens::reading::OpenBook;
use kashkol::screens::{
    Context, Screen, ScreenName, ScreenRequest, Shared, ShownBook, Sources, TestPageFacts,
};
use kashkol::text::Fonts;
use kashkol_services::{Config, Workers};
use kashkol_stats::Statistics;
use reading_data::{AppSettings, SleepScreen, Spacing};

fn book(sentence: &str, language: &str) -> Vec<u8> {
    book_of(sentence, language, ["Part 1", "Part 2"])
}

/// A book of two chapters, with their titles in the table of contents.
fn book_of(sentence: &str, language: &str, titles: [&str; 2]) -> Vec<u8> {
    let chapter = |n: u32| {
        let text = format!("<p>{}</p>", sentence.repeat(2)).repeat(150);
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{n}</title></head><body><h1>Part {n}</h1>{text}</body></html>"#
        )
    };
    let opf = format!(
        r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>{language}</dc:language></metadata><manifest><item id="ncx" href="t.ncx" media-type="application/x-dtbncx+xml"/><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" media-type="application/xhtml+xml"/></manifest><spine toc="ncx"><itemref idref="a"/><itemref idref="b"/></spine></package>"#
    );
    let points: String = [(1, "a"), (2, "b")]
        .iter()
        .zip(titles)
        .map(|((n, file), title)| {
            format!(
                r#"<navPoint id="p{n}" playOrder="{n}"><navLabel><text>{title}</text></navLabel><content src="{file}.xhtml"/></navPoint>"#
            )
        })
        .collect();
    let ncx = format!(
        r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>{points}</navMap></ncx>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("t.ncx", ncx.as_bytes()),
        ("a.xhtml", chapter(1).as_bytes()),
        ("b.xhtml", chapter(2).as_bytes()),
    ])
}

struct Desk {
    fonts: Fonts,
    covers: CoverCache,
    facts: TestPageFacts,
    metrics: ScreenMetrics,
    canvas: Canvas,
    shared: Shared,
}

impl Desk {
    fn with<T>(&mut self, f: impl FnOnce(&mut Canvas, &mut Context) -> T) -> T {
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: self.metrics,
            shared: &mut self.shared,
            book: None,
        };
        f(&mut self.canvas, &mut context)
    }

    fn draw(&mut self, screen: &mut OpenBook) -> Vec<u8> {
        self.with(|canvas, context| {
            canvas.clear();
            screen.draw(canvas, context);
        });
        self.canvas.pixels.clone()
    }

    /// The idle work, to its end.
    fn work(&mut self, screen: &mut OpenBook) {
        for _ in 0..10 {
            if !screen.has_idle_work() {
                return;
            }
            assert!(
                self.with(|canvas, context| screen.do_idle_work(canvas, context))
                    .is_empty()
            );
        }
        panic!("the reading screen never rests");
    }

    fn tap(&mut self, screen: &mut OpenBook, x: i32) -> ScreenRequest {
        self.with(|_, context| screen.tap(x, 700, context))
    }
}

/// Taps each time the app has nothing left to do.
struct Player {
    sender: mpsc::Sender<Event>,
    step: u32,
    cover: (i32, i32),
    shown: Vec<Refresh>,
}

impl Device for Player {
    fn show(&mut self, _: &Canvas, refresh: Refresh) -> io::Result<()> {
        self.shown.push(refresh);
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn idle(&mut self) {
        let tap = |(x, y)| Event::Touch(Gesture::Tap { x, y });
        let events = match self.step {
            0 => vec![tap(self.cover)],
            1 => (0..3).map(|_| tap((900, 700))).collect(),
            _ => vec![Event::Quit],
        };
        self.step += 1;
        for event in events {
            let _ = self.sender.send(event);
        }
    }
}

fn open(
    path: &Path,
    sources: &Sources,
    settings: &AppSettings,
    metrics: &ScreenMetrics,
) -> OpenBook {
    OpenBook::open(path, sources, settings, metrics).unwrap_or_else(|why| panic!("{why}"))
}

fn refused(
    path: &Path,
    sources: &Sources,
    settings: &AppSettings,
    metrics: &ScreenMetrics,
) -> &'static str {
    match OpenBook::open(path, sources, settings, metrics) {
        Ok(_) => panic!("{} was opened", path.display()),
        Err(why) => why,
    }
}

/// On the second page. The page buttons turn as the taps do, but not under the
/// toolbar, and a sideways swipe does nothing until it is switched on.
fn other_ways_to_turn(desk: &mut Desk, screen: &mut OpenBook) {
    let turned = ScreenRequest::Redraw(Refresh::Page);
    for (toolbar, forward, page) in [(false, false, 0), (false, true, 1), (true, true, 1)] {
        if toolbar {
            desk.with(|_, context| screen.tap(536, 724, context));
        }
        let got = desk.with(|_, context| screen.page_button(forward, context));
        let asked = if toolbar {
            &ScreenRequest::Nothing
        } else {
            &turned
        };
        assert_eq!((&got, screen.page()), (asked, page));
    }
    desk.with(|_, context| screen.tap(536, 724, context));
    let side = desk.with(|_, context| screen.swipe_sideways(-500, context));
    assert_eq!((side, screen.page()), (ScreenRequest::Nothing, 1));
    desk.draw(screen);
}

/// What is drawn over and beside the page, and what it says.
fn around_the_page(desk: &mut Desk, sources: &Sources, metrics: &ScreenMetrics, root: &Path) {
    toolbar(desk, sources, metrics, root);
    reading_mark(desk, sources, metrics, root);
    notes_do_not_count(desk, sources, metrics, root);
}

/// The toolbar over an English book and over one read from the right.
fn toolbar(desk: &mut Desk, sources: &Sources, metrics: &ScreenMetrics, root: &Path) {
    // The buttons beside the chapter, and the position bar under them.
    let row = 1448 - 310 + 16 + 53;
    let (left, right, bar) = (86, 986, row + 106);
    for (name, language) in [("bar-en", "en"), ("bar-ur", "ur")] {
        let path = root.join(format!("{name}.epub"));
        fs::write(&path, book("Boats came in before the rain. ", language)).unwrap();
        let mut screen = open(&path, sources, &desk.shared.settings, metrics);
        let rtl = language == "ur";
        let page = desk.draw(&mut screen);
        let at = |desk: &mut Desk, screen: &mut OpenBook, x, y| {
            desk.with(|_, context| screen.tap(x, y, context))
        };

        // The middle opens it, and the page stays between the two bars.
        let opened = at(desk, &mut screen, 536, 724);
        assert_eq!(opened, ScreenRequest::Update(Refresh::Partial));
        let damage = desk.with(|canvas, context| screen.update(canvas, context));
        assert_eq!(damage.len(), 2);
        assert_eq!(
            desk.canvas.pixels[200 * 1072..1100 * 1072],
            page[200 * 1072..1100 * 1072]
        );

        // The three dots open the statistics.
        let dots = at(desk, &mut screen, 1072 - 33 - 53, 125);
        assert_eq!(dots, ScreenRequest::Open(ScreenName::Statistics));

        // The chapter buttons follow the direction of the bar.
        let (before, after) = if rtl { (right, left) } else { (left, right) };
        assert_eq!(at(desk, &mut screen, before, row), ScreenRequest::Nothing);
        let next = at(desk, &mut screen, after, row);
        assert_eq!(next, ScreenRequest::Redraw(Refresh::Partial), "{language}");
        let second = screen.page();
        assert!(second > 0 && screen.toolbar_open());
        desk.draw(&mut screen);
        at(desk, &mut screen, before, row);
        assert_eq!(screen.page(), 0);
        desk.draw(&mut screen);

        // The finger dragged along the bar turns once, where it is let go.
        let end = if rtl { 60 } else { 1012 };
        let dragged = desk.with(|_, context| screen.slide((536, bar), (end, bar - 40), context));
        assert_eq!(dragged, Some(ScreenRequest::Redraw(Refresh::Partial)));
        assert_eq!(screen.page(), screen.pages() - 1, "{language}");
        desk.draw(&mut screen);

        // A tap on the page between closes it, without turning.
        let last = screen.page();
        let closed = at(desk, &mut screen, 900, 700);
        assert_eq!(closed, ScreenRequest::Update(Refresh::Partial));
        assert!(!screen.toolbar_open());
        assert_eq!(screen.page(), last);
    }
}

/// Holding the margin marks a line, for the next opening too, until the page is
/// turned or the line is held again.
fn reading_mark(desk: &mut Desk, sources: &Sources, metrics: &ScreenMetrics, root: &Path) {
    let path = root.join("marked.epub");
    fs::write(&path, book("Nets dried along the wall. ", "en")).unwrap();
    let mut screen = open(&path, sources, &desk.shared.settings, metrics);
    let clean = desk.draw(&mut screen);
    let hold = |desk: &mut Desk, screen: &mut OpenBook, x, y| {
        let request = desk.with(|_, context| screen.hold(x, y, context));
        assert_eq!(request, ScreenRequest::Update(Refresh::Partial));
        desk.draw(screen)
    };
    let marked = hold(desk, &mut screen, 20, 700);
    let (page, line) = screen.marked_line().expect("a line beside the margin");
    assert_eq!(page, 0);
    assert!((line.y..line.y + line.h).contains(&700), "{line:?}");
    // Only the left margin differs, at the height of the line.
    let differs: Vec<usize> = (0..clean.len())
        .filter(|&i| clean[i] != marked[i])
        .collect();
    assert!(!differs.is_empty());
    for i in differs {
        assert!(i % 1072 < 80, "column {}", i % 1072);
        assert!((line.y..line.y + line.h).contains(&((i / 1072) as i32)));
    }
    screen.save_now();
    drop(screen);

    let mut screen = open(&path, sources, &desk.shared.settings, metrics);
    assert_eq!(screen.marked_line(), Some((page, line)), "kept");
    assert_eq!(hold(desk, &mut screen, 20, 700), clean, "taken away");
    hold(desk, &mut screen, 1060, 400);
    let (_, other) = screen.marked_line().unwrap();
    assert!(other.y < line.y, "the right margin has the same lines");
    desk.tap(&mut screen, 900);
    assert_eq!(screen.marked_line(), None, "read and turned");
}

/// The last page of the text is the end of the book when notes follow it.
fn notes_do_not_count(desk: &mut Desk, sources: &Sources, metrics: &ScreenMetrics, root: &Path) {
    let path = root.join("notes.epub");
    let made = book_of("The tide table hung by the door. ", "en", ["One", "Notes"]);
    fs::write(&path, made).unwrap();
    let mut shares = Vec::new();
    for leave_out in [true, false] {
        desk.shared.settings.leave_out_notes = leave_out;
        let mut screen = open(&path, sources, &desk.shared.settings, metrics);
        screen.go_to(screen.pages() / 2 - 2);
        desk.draw(&mut screen);
        desk.tap(&mut screen, 900);
        screen.save_now();
        drop(screen);
        let own = reading_data::RecordFolders::own(&root.join("data"));
        let record = own.open(path.to_str().unwrap()).unwrap();
        let whole = record.saved_place().fraction.unwrap();
        assert!((0.4..0.6).contains(&whole), "KOReader's share: {whole}");
        shares.push(record.share_without_notes());
    }
    desk.shared.settings.leave_out_notes = true;
    assert!(shares[0].unwrap() > 0.85, "{shares:?}");
    assert_eq!(shares[1], None);
}

/// Taps one place after the other, and keeps what the screen then showed.
struct Taps {
    sender: mpsc::Sender<Event>,
    places: Vec<(i32, i32)>,
    screen: Vec<u8>,
    after: Vec<Vec<u8>>,
}

impl Device for Taps {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> io::Result<()> {
        self.screen.clone_from(&canvas.pixels);
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn idle(&mut self) {
        let event = self.places.get(self.after.len());
        self.after.push(self.screen.clone());
        let _ = self.sender.send(match event {
            Some(&(x, y)) => Event::Touch(Gesture::Tap { x, y }),
            None => Event::Quit,
        });
    }
}

/// In the whole app, the Aa button opens its sheet over the book.
fn aa_opens(sources: &Sources, metrics: &ScreenMetrics, english: &Path) {
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        *metrics,
    );
    app.shared.sources.fonts = sources.fonts.clone();
    let screen = open(english, sources, &app.shared.settings, metrics);
    app.start_with(Box::new(screen));
    let (sender, events) = mpsc::channel();
    let mut taps = Taps {
        sender,
        places: vec![(536, 724), (563, 125)],
        screen: Vec::new(),
        after: Vec::new(),
    };
    app.run(&mut taps, &events, Limits::default(), Instant::now(), None)
        .unwrap();
    let [page, toolbar, sheet] = &taps.after[..] else {
        panic!("{} pictures", taps.after.len());
    };
    // The lower half, where no clock is.
    let lower = 724 * 1072..;
    assert!(page[lower.clone()] != toolbar[lower.clone()], "no toolbar");
    assert!(toolbar[lower.clone()] != sheet[lower], "Aa does nothing");
}

/// Sleeps once the screen rests, then wakes.
struct Night {
    sender: mpsc::Sender<Event>,
    toolbar: bool,
    step: u32,
    shown: Vec<u8>,
    /// Before sleeping, the sleep picture, and after waking.
    pictures: Vec<Vec<u8>>,
    asleep: bool,
}

impl Device for Night {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> io::Result<()> {
        self.shown.clone_from(&canvas.pixels);
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn sleeping(&mut self, on: bool) {
        if on && !self.asleep {
            self.pictures.push(self.shown.clone());
        }
        self.asleep = on;
    }

    fn idle(&mut self) {
        let tap = Event::Touch(Gesture::Tap { x: 536, y: 724 });
        let events = match (self.step, self.toolbar) {
            (0, true) => {
                self.pictures.push(self.shown.clone());
                vec![tap]
            }
            (0, false) | (1, true) => {
                self.pictures.push(self.shown.clone());
                vec![Event::Sleep, Event::Wake]
            }
            _ => {
                self.pictures.push(self.shown.clone());
                vec![Event::Quit]
            }
        };
        self.step += 1;
        for event in events {
            let _ = self.sender.send(event);
        }
    }
}

/// The sleep figures lie over the open book's page, never over what was on
/// it, and waking leaves nothing of them.
fn sleeps_over_the_page(sources: &Sources, metrics: &ScreenMetrics, english: &Path, root: &Path) {
    for toolbar in [false, true] {
        let root = root.join(format!("night-{toolbar}"));
        fs::create_dir_all(&root).unwrap();
        let mut app = App::new(
            Fonts::open(&fonts_folder()).unwrap(),
            CoverCache::empty(),
            TestPageFacts::default(),
            Log::default(),
            *metrics,
        );
        app.shared.sources.fonts = sources.fonts.clone();
        app.shared.sources.cache = Some(root.join("cache"));
        app.shared.settings.sleep_screen = SleepScreen::Statistics;
        app.shared.workers = Some(Workers::new(Config {
            dictionaries: root.join("dict"),
            statistics: root.join("statistics.sqlite3"),
            statistics_settings: Default::default(),
            data: root.join("data"),
            app_version: "0".into(),
            subject_overrides: Vec::new(),
            covers: Arc::new(|_, _, _, _| {}),
            wake: Arc::new(|| {}),
        }));
        // The page under the sleep figures has no cross, so none is drawn.
        app.shared.settings.show_close_button = false;
        let screen = open(english, sources, &app.shared.settings, metrics);
        app.start_with(Box::new(screen));
        let (sender, events) = mpsc::channel();
        let mut night = Night {
            sender,
            toolbar,
            step: 0,
            shown: Vec::new(),
            pictures: Vec::new(),
            asleep: false,
        };
        app.run(&mut night, &events, Limits::default(), Instant::now(), None)
            .unwrap();
        let (page, before, asleep, after) = match &night.pictures[..] {
            [page, asleep, after] if !toolbar => (page, page, asleep, after),
            [page, bars, asleep, after] if toolbar => (page, bars, asleep, after),
            other => panic!("{} pictures", other.len()),
        };
        // Above and below the box, clear of the clock and the toolbar.
        let rows = |p: &[u8], from: usize, to: usize| p[from * 1072..to * 1072].to_vec();
        for (from, to) in [(0, 360), (984, 1300)] {
            assert!(rows(page, from, to).iter().any(|&p| p < 128), "no text");
            assert!(
                rows(asleep, from, to) == rows(page, from, to),
                "not the page behind the box, toolbar {toolbar}"
            );
        }
        assert!(rows(asleep, 360, 984) != rows(page, 360, 984), "no box");
        assert!(
            rows(after, 200, 1300) == rows(before, 200, 1300),
            "left over after waking, toolbar {toolbar}"
        );
    }
}

/// Shown pages are counted, and the book appears in the statistics.
fn reading_time(sources: &Sources, metrics: &ScreenMetrics, english: &Path, root: &Path) {
    let database = root.join("statistics.sqlite3");
    let services = Workers::new(Config {
        dictionaries: root.join("dict"),
        statistics: database.clone(),
        statistics_settings: Default::default(),
        data: root.join("data"),
        app_version: "0".into(),
        subject_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(|| {}),
    });
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        *metrics,
    );
    app.shared.sources.fonts = sources.fonts.clone();
    app.shared.workers = Some(services);
    let screen = open(english, sources, &app.shared.settings, metrics);
    app.start_with(Box::new(screen));
    let (sender, events) = mpsc::channel();
    let mut player = Player {
        sender,
        step: 1,
        cover: (0, 0),
        shown: Vec::new(),
    };
    app.run(
        &mut player,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    // Closing the services writes what is left.
    drop(app);
    let statistics = Statistics::new(&database, Default::default());
    let books = statistics.books().unwrap();
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].title, "Made up");
}

#[test]
fn reading() {
    let root = std::env::temp_dir().join(format!("kashkol-reading-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let english = root.join("english.epub");
    fs::write(&english, book("The keeper counted the ships again. ", "en")).unwrap();
    let sources = Sources {
        at: None,
        fonts: fonts_folder(),
        cache: Some(root.join("cache")),
        data: Some(root.join("data")),
        settings: Some(root.join("settings.lua")),
        preparer: None,
    };
    // Places are kept once KOReader's data has been looked for.
    reading_data::import::Import {
        koreader: root.join("koreader"),
        books: root.clone(),
        data: root.join("data"),
        settings: None,
    }
    .run(&mut |_, _| {})
    .unwrap();
    let shape = ScreenShape {
        width: 1072,
        height: 1448,
        dpi: 300,
        rotation: 0,
    };
    let metrics = ScreenMetrics::load(None, shape).0;
    let mut desk = Desk {
        fonts: Fonts::open(&fonts_folder()).unwrap(),
        covers: CoverCache::empty(),
        facts: TestPageFacts::default(),
        metrics,
        canvas: Canvas::new(1072, 1448),
        shared: Shared::new(sources.clone()),
    };

    let mut screen = open(&english, &sources, &desk.shared.settings, &metrics);
    assert_eq!(screen.page(), 0);
    assert!(screen.pages() > 14, "{} pages", screen.pages());
    let first = desk.draw(&mut screen);
    // Nothing to go back to.
    assert_eq!(desk.tap(&mut screen, 100), ScreenRequest::Nothing);

    // The next page, prepared in advance, is the same as one drawn on demand.
    desk.work(&mut screen);
    let turned = ScreenRequest::Redraw(Refresh::Page);
    assert_eq!(desk.tap(&mut screen, 900), turned);
    let prepared = desk.draw(&mut screen);
    assert_ne!(prepared, first);
    assert_eq!(desk.tap(&mut screen, 100), turned);
    assert_eq!(desk.draw(&mut screen), first);
    assert_eq!(desk.tap(&mut screen, 900), turned);
    assert_eq!(desk.draw(&mut screen), prepared);

    other_ways_to_turn(&mut desk, &mut screen);

    // Flashes: every twelfth page and at a new chapter.
    let mut flashes = Vec::new();
    while screen.page() + 1 < screen.pages() {
        let request = desk.tap(&mut screen, 900);
        if request == ScreenRequest::Redraw(Refresh::Full) {
            flashes.push(screen.page());
        }
        desk.work(&mut screen);
    }
    assert!(flashes.len() >= 2, "{flashes:?}");
    assert!(flashes.windows(2).all(|w| w[1] - w[0] <= 12), "{flashes:?}");
    assert!(flashes.iter().any(|p| p % 12 != 0), "{flashes:?}");
    assert_eq!(desk.tap(&mut screen, 900), ScreenRequest::Nothing);
    let (last, pages) = (screen.page(), screen.pages());
    drop(screen);

    // The place is kept in the data folder, and the book opens there again.
    let kept = fs::read_to_string(
        reading_data::RecordFolders::own(&root.join("data"))
            .own_folder(english.to_str().unwrap())
            .unwrap()
            .join("metadata.epub.lua"),
    )
    .unwrap();
    assert!(kept.contains("last_xpointer"), "{kept}");
    assert!(
        kept.contains("Part 2"),
        "the chapter for the library: {kept}"
    );
    let screen = open(&english, &sources, &desk.shared.settings, &metrics);
    assert_eq!((screen.page(), screen.pages()), (last, pages));
    drop(screen);

    // With swipes on, leftwards is the next page.
    let settings = root.join("settings.lua");
    let text = fs::read_to_string(&settings).unwrap();
    let on = text.replace("gesture.swipe_pages = false", "gesture.swipe_pages = true");
    assert_ne!(on, text, "{text}");
    fs::write(&settings, on).unwrap();
    desk.shared = Shared::new(sources.clone());
    let mut screen = open(&english, &sources, &desk.shared.settings, &metrics);
    let back = desk.with(|_, context| screen.swipe_sideways(500, context));
    assert_eq!((back, screen.page()), (turned, last - 1));
    drop(screen);

    // A size and spacing chosen as the Aa sheet does stay after reopening,
    // and the book is at the same text.
    let mut screen = open(&english, &sources, &desk.shared.settings, &metrics);
    screen.go_to(3);
    let settings = &mut desk.shared.settings;
    settings.english_size = 36;
    settings.english_spacing = Spacing::Loose;
    settings.night_mode = true;
    let chosen = page_style(
        settings,
        Language::of("en"),
        &Default::default(),
        screen.style(),
        300,
    );
    assert!(screen.set_style(chosen.clone()));
    // Night inverts the screen, not the page.
    assert_eq!((screen.style().paper, screen.style().ink), (255, 0));
    let (style, at, pages) = (screen.style().clone(), screen.page(), screen.pages());
    let before = desk.draw(&mut screen);
    drop(screen);
    desk.shared.save_settings();
    desk.shared.release();
    desk.shared = Shared::new(sources.clone());
    let mut screen = open(&english, &sources, &desk.shared.settings, &metrics);
    assert_eq!(screen.style(), &style);
    assert_eq!((screen.page(), screen.pages()), (at, pages));
    assert_eq!(desk.draw(&mut screen), before);
    drop(screen);

    around_the_page(&mut desk, &sources, &metrics, &root);
    sleeps_over_the_page(&sources, &metrics, &english, &root);
    aa_opens(&sources, &metrics, &english);
    reading_time(&sources, &metrics, &english, &root);

    let damaged = root.join("damaged.epub");
    fs::write(&damaged, b"PK\x03\x04 and then nothing").unwrap();
    assert!(refused(&damaged, &sources, &desk.shared.settings, &metrics).contains("damaged"));
    let gone: PathBuf = root.join("gone.epub");
    assert!(refused(&gone, &sources, &desk.shared.settings, &metrics).contains("no longer there"));
    let kind = root.join("scan.djvu");
    fs::write(&kind, b"AT&TFORM").unwrap();
    assert!(refused(&kind, &sources, &desk.shared.settings, &metrics).contains("another reader"));
    // Opening and closing without a turn writes nothing over the saved place,
    // which is what an opening given up with Back does.
    let sidecar = reading_data::RecordFolders::own(&root.join("data"))
        .own_folder(english.to_str().unwrap())
        .unwrap()
        .join("metadata.epub.lua");
    let before = fs::read(&sidecar).unwrap();
    let opening = opening::start(
        english.clone(),
        "Made up".into(),
        sources.clone(),
        desk.shared.settings.clone(),
        metrics,
        Post::default(),
    );
    drop(opening.wait(Duration::from_secs(60)));
    drop(opening);
    assert_eq!(fs::read(&sidecar).unwrap(), before);

    // Given up in the middle of laying a book out: the engine is free again at
    // once, and no half saved layout is left.
    let long = root.join("long.epub");
    fs::write(
        &long,
        book("Slowly the fog came over the harbour wall. ", "en"),
    )
    .unwrap();
    let cached = || fs::read_dir(root.join("cache")).map_or(0, Iterator::count);
    let before = cached();
    let mut opening = opening::start(
        long,
        "Made up".into(),
        sources.clone(),
        desk.shared.settings.clone(),
        metrics,
        Post::default(),
    );
    opening.show_cover(
        opening::Cover {
            width: 4,
            height: 4,
            pixels: vec![200; 16],
            titled: false,
        },
        true,
    );
    desk.with(|canvas, context| {
        canvas.clear();
        opening.draw(canvas, context);
    });
    // Ready to be inverted by the panel.
    // Inside its frame.
    let at = ((1448 - 4) * 2 / 5 + 1) * 1072 + (1072 - 4) / 2 + 1;
    assert_eq!(desk.canvas.pixels[at], !200);
    let started = Instant::now();
    drop(opening);
    drop(open(&english, &sources, &desk.shared.settings, &metrics));
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(cached() <= before + 1);

    // Three quick taps end three pages on, and only that page is drawn.
    let shelf = root.join("shelf");
    fs::create_dir_all(&shelf).unwrap();
    fs::copy(&english, shelf.join("quick.epub")).unwrap();
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::open(&shelf, None),
        TestPageFacts::default(),
        Log::default(),
        metrics,
    );
    app.shared.sources.cache = sources.cache.clone();
    app.shared.sources.data = sources.data.clone();
    let cover = cover_area(&metrics, 0);
    let (sender, events) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let mut player = Player {
        sender,
        step: 0,
        cover: (cover.x + cover.w / 2, cover.y + cover.h / 2),
        shown: Vec::new(),
    };
    app.run(
        &mut player,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    assert!(
        player.shown.ends_with(&[Refresh::Full, Refresh::Page]),
        "{:?}",
        player.shown
    );
    assert_eq!(
        player.shown.iter().filter(|&&r| r == Refresh::Page).count(),
        1
    );
    let screen = open(
        &shelf.join("quick.epub"),
        &sources,
        &app.shared.settings,
        &metrics,
    );
    assert_eq!(screen.page(), 3);
    drop(screen);
    fs::remove_dir_all(&root).unwrap();
}
