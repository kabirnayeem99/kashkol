//! The screens about the open book, on made-up books: golden pictures without
//! the status line, which shows the time, and the taps. The engine is one for
//! the process, so everything is in one test.

mod common;

use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use common::{fonts_folder, zip};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::device::refresh::Refresh;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::Fixed;
use kashkol::screens::book_search;
use kashkol::screens::reading::OpenBook;
use kashkol::screens::{
    Context, Screen, ScreenRequest, Shared, ShownBook, Sources, TestPageFacts, contents,
};
use kashkol::text::Fonts;

/// A book of `parts` parts with `each` chapters in each.
fn book(language: &str, names: (&str, &str, &str), parts: usize, each: usize) -> Vec<u8> {
    let (part, chapter, sentence) = names;
    let page = |body: &str| {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" lang="{language}"><head><title>1</title></head><body>{body}</body></html>"#
        )
    };
    let text = format!("<p>{}</p>", sentence.repeat(8)).repeat(3);
    let (mut body, mut points, mut order) = (String::new(), String::new(), 0);
    let mut point = |label: String, anchor: usize, inside: String| {
        order += 1;
        format!(
            r#"<navPoint id="n{order}" playOrder="{order}"><navLabel><text>{label}</text></navLabel><content src="a.xhtml#c{anchor}"/>{inside}</navPoint>"#
        )
    };
    for p in 0..parts {
        let first = p * each;
        let mut inside = String::new();
        for c in first..first + each {
            body += &format!(r#"<h2 id="c{c}">{chapter} {}</h2>{text}"#, c + 1);
            inside += &point(format!("{chapter} {}", c + 1), c, String::new());
        }
        points += &point(format!("{part} {}", p + 1), first, inside);
    }
    let opf = format!(
        r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up tides</dc:title><dc:language>{language}</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="ncx" href="t.ncx" media-type="application/x-dtbncx+xml"/></manifest><spine toc="ncx"><itemref idref="a"/></spine></package>"#
    );
    let ncx = format!(
        r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head/><docTitle><text>t</text></docTitle><navMap>{points}</navMap></ncx>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("t.ncx", ncx.as_bytes()),
        ("a.xhtml", page(&body).as_bytes()),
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
    fn with<T>(
        &mut self,
        book: &mut OpenBook,
        f: impl FnOnce(&mut Canvas, &mut Context) -> T,
    ) -> T {
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: self.metrics,
            shared: &mut self.shared,
            book: Some(book),
        };
        f(&mut self.canvas, &mut context)
    }

    fn open(
        &mut self,
        book: &mut OpenBook,
        open: fn(&mut Context) -> Option<Box<dyn Screen>>,
    ) -> Box<dyn Screen> {
        let mut screen = self
            .with(book, |_, context| open(context))
            .expect("no screen");
        self.draw(book, screen.as_mut());
        screen
    }

    fn draw(&mut self, book: &mut OpenBook, screen: &mut dyn Screen) {
        self.with(book, |canvas, context| {
            canvas.clear();
            screen.draw(canvas, context);
        });
    }

    /// A tap, and what it changed drawn.
    fn tap(
        &mut self,
        book: &mut OpenBook,
        screen: &mut dyn Screen,
        x: i32,
        y: i32,
    ) -> ScreenRequest {
        let request = self.with(book, |_, context| screen.tap(x, y, context));
        if matches!(request, ScreenRequest::Update(_)) {
            self.with(book, |canvas, context| screen.update(canvas, context));
        }
        request
    }

    /// For the reading screen itself, which needs no book from outside.
    fn with_book<T>(&mut self, f: impl FnOnce(&mut Canvas, &mut Context) -> T) -> T {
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

    fn golden(&mut self, name: &str) {
        if let Some(folder) = std::env::var_os("KASHKOL_PICTURES") {
            write_png(
                &Path::new(&folder).join(format!("{name}.png")),
                &self.canvas.pixels,
            );
        }
        let mut pixels = self.canvas.pixels.clone();
        pixels[..80 * 1072].fill(255);
        golden(name, &pixels);
    }
}

fn write_png(path: &Path, pixels: &[u8]) {
    let file = BufWriter::new(File::create(path).unwrap());
    let mut encoder = png::Encoder::new(file, 1072, 1448);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
}

fn golden(name: &str, pixels: &[u8]) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("KASHKOL_BLESS").is_some() {
        write_png(&path, pixels);
        return;
    }
    let file = BufReader::new(File::open(&path).expect("no golden"));
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut wanted = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut wanted).unwrap();
    if wanted != pixels {
        let actual = std::env::temp_dir().join(format!("kashkol-{name}-actual.png"));
        write_png(&actual, pixels);
        panic!("{name} differs, see {}", actual.display());
    }
}

const ENGLISH: (&str, &str, &str) = ("Part", "Chapter", "The keeper counted the boats. ");
const URDU: (&str, &str, &str) = ("حصہ", "باب", "دریا کنارے ہوا چلتی تھی۔ ");

/// Where the rows of a list under tabs are, and the triangle at its foot.
const fn row(i: i32) -> i32 {
    302 + 106 * i + 53
}
const DOWN: (i32, i32) = (1030, 1398);

fn contents_screen(desk: &mut Desk, open_book: &dyn Fn(&str, &[u8]) -> OpenBook) {
    let mut reading = open_book("tides", &book("en", ENGLISH, 3, 9));
    assert!(reading.pages() > 25, "{}", reading.pages());

    let mut screen = desk.open(&mut reading, contents::open);
    desk.golden("contents");
    // The next screenful and back.
    let turned = desk.tap(&mut reading, screen.as_mut(), DOWN.0, DOWN.1);
    assert!(matches!(turned, ScreenRequest::Update(_)), "{turned:?}");
    let second = desk.canvas.pixels.clone();
    desk.draw(&mut reading, screen.as_mut());
    assert!(desk.canvas.pixels[80 * 1072..] == second[80 * 1072..]);
    // A chapter is gone to.
    assert_eq!(
        desk.tap(&mut reading, screen.as_mut(), 500, row(3)),
        ScreenRequest::Back
    );
    assert!(reading.page() > 0);
    assert!(reading.chapter_title().starts_with("Chapter "));

    // The one being read is marked and on the screen.
    reading.go_to(reading.pages() - 1);
    let mut screen = desk.open(&mut reading, contents::open);
    desk.golden("contents-end");
    assert_eq!(
        desk.tap(&mut reading, screen.as_mut(), 1000, 135),
        ScreenRequest::Back
    );
    drop(reading);

    let mut reading = open_book("urdu", &book("ur", URDU, 2, 3));
    desk.open(&mut reading, contents::open);
    desk.golden("contents-urdu");
    drop(reading);

    let mut reading = open_book("bare", &book("en", ENGLISH, 0, 0));
    desk.open(&mut reading, contents::open);
    desk.golden("contents-none");
    drop(reading);

    // Thousands of chapters: only those on screen are laid out.
    let mut reading = open_book("long", &book("en", ("Part", "Chapter", "A. "), 50, 100));
    let mut screen = desk.open(&mut reading, contents::open);
    let start = std::time::Instant::now();
    for _ in 0..20 {
        let turned = desk.tap(&mut reading, screen.as_mut(), DOWN.0, DOWN.1);
        assert!(matches!(turned, ScreenRequest::Update(_)));
    }
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

/// The bookmark button of the toolbar, and a row of the bookmarks.
const BOOKMARK: (i32, i32) = (1072 - 33 - 106 - 53, 125);
const fn mark_row(i: i32) -> i32 {
    302 + 150 * i + 75
}

/// Opens the toolbar, taps its bookmark button and closes it again.
fn toggle(desk: &mut Desk, reading: &mut OpenBook, golden: Option<&str>) {
    let draw = |desk: &mut Desk, reading: &mut OpenBook| {
        desk.with_book(|canvas, context| {
            canvas.clear();
            reading.draw(canvas, context);
        });
    };
    draw(desk, reading);
    for (x, y) in [(536, 724), BOOKMARK] {
        let request = desk.with_book(|_, context| reading.tap(x, y, context));
        assert_eq!(request, ScreenRequest::Update(Refresh::Partial));
        draw(desk, reading);
    }
    if let Some(name) = golden {
        desk.golden(name);
    }
    desk.with_book(|_, context| reading.tap(900, 700, context));
}

fn bookmark_screens(desk: &mut Desk, open_book: &dyn Fn(&str, &[u8]) -> OpenBook) {
    let data = book("en", ENGLISH, 3, 9);
    let mut reading = open_book("marks", &data);
    let mut screen = desk.open(&mut reading, contents::open);
    let tab = (360 + 150, 250);
    desk.tap(&mut reading, screen.as_mut(), tab.0, tab.1);
    desk.golden("bookmarks-none");
    drop(screen);

    reading.go_to(12);
    toggle(desk, &mut reading, Some("bookmark-toolbar"));
    let marked = reading.document().unwrap().place(12).unwrap();
    reading.go_to(3);
    toggle(desk, &mut reading, None);

    // Larger letters: the bookmark is still on its text.
    let mut style = reading.style().clone();
    style.font_size += style.font_size / 2;
    assert!(reading.set_style(style.clone()));
    let page = reading.document().unwrap().page_of_place(&marked).unwrap();
    assert!(page > 12, "{page}");

    let mut screen = desk.open(&mut reading, contents::open);
    desk.tap(&mut reading, screen.as_mut(), tab.0, tab.1);
    desk.golden("bookmarks");
    // Held, it asks; cancelled, nothing is gone.
    let hold = |desk: &mut Desk, reading: &mut OpenBook, screen: &mut dyn Screen| {
        let request = desk.with(reading, |_, context| screen.hold(500, mark_row(0), context));
        assert_eq!(request, ScreenRequest::Update(Refresh::Partial));
        desk.with(reading, |canvas, context| screen.update(canvas, context));
    };
    hold(desk, &mut reading, screen.as_mut());
    desk.golden("bookmarks-delete");
    desk.tap(&mut reading, screen.as_mut(), 346, 628);
    hold(desk, &mut reading, screen.as_mut());
    desk.tap(&mut reading, screen.as_mut(), 726, 628);
    // The one left leads to its text.
    let gone = desk.tap(&mut reading, screen.as_mut(), 500, mark_row(0));
    assert_eq!(gone, ScreenRequest::Back);
    assert_eq!(reading.page(), page);
    let empty = desk.tap(&mut reading, screen.as_mut(), 500, mark_row(1));
    assert_eq!(empty, ScreenRequest::Nothing);

    // A second tap on the button takes the bookmark away.
    toggle(desk, &mut reading, None);
    let mut screen = desk.open(&mut reading, contents::open);
    desk.tap(&mut reading, screen.as_mut(), tab.0, tab.1);
    let gone = desk.tap(&mut reading, screen.as_mut(), 500, mark_row(0));
    assert_eq!(gone, ScreenRequest::Nothing);
}

/// The middles of some keys of the English keyboard.
const K: (i32, i32) = (850, 1147);
const E: (i32, i32) = (273, 1033);
const P: (i32, i32) = (1008, 1033);
const R: (i32, i32) = (378, 1033);
const ENTER: (i32, i32) = (954, 1375);
/// Taps the bar of the results, which is at the foot of the page or, when
/// the mark is there, at its top.
fn bar_tap(desk: &mut Desk, reading: &mut OpenBook, x: i32) -> ScreenRequest {
    let border = 1249 * 1072;
    let foot = desk.canvas.pixels[border + 200..border + 900]
        .iter()
        .all(|&p| p == 0);
    read_tap(desk, reading, (36 + x, if foot { 1318 } else { 106 }))
}

fn read_tap(desk: &mut Desk, reading: &mut OpenBook, (x, y): (i32, i32)) -> ScreenRequest {
    let request = desk.with_book(|_, context| reading.tap(x, y, context));
    desk.with_book(|canvas, context| {
        canvas.clear();
        reading.draw(canvas, context);
    });
    request
}

/// The middle of the cross at the field's right end.
const CROSS: (i32, i32) = (946, 153);

fn search_screens(desk: &mut Desk, open_book: &dyn Fn(&str, &[u8]) -> OpenBook) {
    let mut reading = open_book("searched", &book("en", ENGLISH, 3, 9));
    reading.go_to(5);
    let origin = reading.document().unwrap().place(5).unwrap();
    let mut screen = desk.open(&mut reading, book_search::open);
    desk.golden("search-keyboard");
    // The arrow and the field, pixel for pixel where typing has them.
    let header = |desk: &Desk| desk.canvas.pixels[1072 * 90..1072 * 212].to_vec();
    let empty = header(desk);
    // Nothing typed, nothing searched.
    let enter = desk.tap(&mut reading, screen.as_mut(), ENTER.0, ENTER.1);
    assert_eq!(enter, ScreenRequest::Nothing);
    for key in [K, E, E, P, E, R] {
        desk.tap(&mut reading, screen.as_mut(), key.0, key.1);
    }
    let enter = desk.tap(&mut reading, screen.as_mut(), ENTER.0, ENTER.1);
    assert_eq!(enter, ScreenRequest::Redraw(Refresh::Partial));
    // A search that takes long says so, and the results follow.
    let wait = std::mem::take(&mut desk.shared.search_wait);
    desk.draw(&mut reading, screen.as_mut());
    desk.golden("search-working");
    let typed = header(desk);
    assert_ne!(typed, empty);
    while screen.has_idle_work() {
        desk.with(&mut reading, |canvas, context| {
            screen.do_idle_work(canvas, context)
        });
    }
    desk.golden("search-results");
    assert_eq!(header(desk), typed);
    desk.shared.search_wait = wait;
    // The next screenful, then a result there.
    let turned = desk.tap(&mut reading, screen.as_mut(), DOWN.0, DOWN.1);
    assert!(matches!(turned, ScreenRequest::Update(_)), "{turned:?}");
    let chosen = desk.tap(&mut reading, screen.as_mut(), 500, 300 + 95);
    assert_eq!(chosen, ScreenRequest::Back);
    drop(screen);
    desk.with_book(|canvas, context| {
        canvas.clear();
        reading.draw(canvas, context);
    });
    desk.golden("search-on-page");

    // On through the results to another page, and back to the start.
    let first = reading.page();
    for _ in 0..40 {
        let next = bar_tap(desk, &mut reading, 360);
        assert_eq!(next, ScreenRequest::Redraw(Refresh::Partial));
    }
    assert!(reading.page() > first);
    for _ in 0..40 {
        bar_tap(desk, &mut reading, 60);
    }
    assert_eq!(reading.page(), first);
    // All the results again, as they were.
    let list = bar_tap(desk, &mut reading, 530);
    let ScreenRequest::Push(mut list) = list else {
        panic!("{list:?}");
    };
    desk.draw(&mut reading, list.as_mut());
    assert!(!list.has_idle_work());
    drop(list);
    desk.with_book(|canvas, context| {
        canvas.clear();
        reading.draw(canvas, context);
    });
    bar_tap(desk, &mut reading, 760);
    assert_eq!(
        reading.document().unwrap().page_of_place(&origin),
        Some(reading.page())
    );
    // The bar is gone: the same place turns the page.
    let turned = read_tap(desk, &mut reading, (396, 1318));
    assert!(
        matches!(turned, ScreenRequest::Redraw(Refresh::Page | Refresh::Full)),
        "{turned:?}"
    );

    reading.go_to(0);
    search_selection(
        desk,
        &mut reading,
        (230, 250),
        (460, 250),
        "search-selection",
    );
    let mut urdu = open_book("sought", &book("ur", URDU, 2, 3));
    search_selection(desk, &mut urdu, (900, 435), (780, 435), "search-urdu");
    drop(urdu);

    // Nothing found.
    let mut screen = desk.open(&mut reading, book_search::open);
    for key in [P, P, P] {
        desk.tap(&mut reading, screen.as_mut(), key.0, key.1);
    }
    desk.tap(&mut reading, screen.as_mut(), ENTER.0, ENTER.1);
    desk.draw(&mut reading, screen.as_mut());
    desk.golden("search-none");
    // The field goes back to the keyboard, the arrow to the book.
    desk.tap(&mut reading, screen.as_mut(), 500, 153);
    desk.draw(&mut reading, screen.as_mut());
    desk.golden("search-again");
    // The cross of the results empties the field and brings the keyboard.
    desk.tap(&mut reading, screen.as_mut(), ENTER.0, ENTER.1);
    desk.draw(&mut reading, screen.as_mut());
    desk.tap(&mut reading, screen.as_mut(), CROSS.0, CROSS.1);
    desk.draw(&mut reading, screen.as_mut());
    assert_eq!(header(desk), empty);
    let back = desk.tap(&mut reading, screen.as_mut(), 60, 135);
    assert_eq!(back, ScreenRequest::Back);
}

/// Selects from one word to another and asks the selection's bar to search.
fn search_selection(
    desk: &mut Desk,
    reading: &mut OpenBook,
    from: (i32, i32),
    to: (i32, i32),
    name: &str,
) {
    desk.with_book(|canvas, context| {
        canvas.clear();
        reading.draw(canvas, context);
    });
    desk.with_book(|_, context| reading.hold(from.0, from.1, context));
    desk.with_book(|_, context| reading.drag(to.0, to.1, context));
    desk.with_book(|_, context| reading.lift(to.0, to.1, context));
    let chosen = desk.with_book(|_, context| reading.tap(652, 86, context));
    let ScreenRequest::Push(mut screen) = chosen else {
        panic!("{chosen:?}");
    };
    desk.draw(reading, screen.as_mut());
    desk.golden(name);
}

#[test]
fn screens_about_the_book() {
    if !fonts_folder().join("MutalaNastaliq-Regular.ttf").exists() {
        eprintln!("SKIPPED: no MutalaNastaliq-Regular.ttf in the font folder");
        return;
    }
    let root = std::env::temp_dir().join(format!("kashkol-inbook-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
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
    // The line under the page has a clock in it.
    desk.shared.fixed = Some(Fixed {
        time: 1_798_833_900,
        battery: Some((80, false)),
    });
    let settings = desk.shared.settings.clone();
    let open_book = |name: &str, data: &[u8]| {
        let path: PathBuf = root.join(format!("{name}.epub"));
        fs::write(&path, data).unwrap();
        OpenBook::open(&path, &sources, &settings, &metrics).unwrap_or_else(|why| panic!("{why}"))
    };

    contents_screen(&mut desk, &open_book);
    bookmark_screens(&mut desk, &open_book);
    search_screens(&mut desk, &open_book);

    fs::remove_dir_all(&root).unwrap();
}
