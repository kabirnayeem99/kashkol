//! Links and notes on a made-up book. The engine is one for the process, so
//! everything is in one test.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{fonts_folder, zip};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::device::refresh::Refresh;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::reader::layout_job::Prepared;
use kashkol::screens::reading::OpenBook;
use kashkol::screens::{
    Context, Screen, ScreenName, ScreenRequest, Shared, ShownBook, Sources, TestPageFacts,
};
use kashkol::text::Fonts;
use kashkol_engine::{Link, Target};
use reading_data::AppSettings;

fn page(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en"><head><title>x</title></head><body>{body}</body></html>"#
    )
}

/// Two chapters and a file of notes, large enough to be opened by the chapter.
fn book() -> Vec<u8> {
    let text = |n| "<p>The keeper counted the ships again. Then once more.</p>".repeat(n);
    let first = page(&format!(
        r##"<h2>One</h2><p>The first mark<a epub:type="noteref" href="#n1"><sup>1</sup></a> is here and the second<a id="r2" href="notes.xhtml#n2"><sup>2</sup></a> comes after it in the line.</p><p>Read about <a href="c2.xhtml#mill">the old mill</a> or see <a href="https://example.org/mill">the page about mills</a> for that.</p><p>This one <a href="#nowhere">leads nowhere</a> at all, whatever it says.</p>{}<aside epub:type="footnote" id="n1"><p>1. A note on the same file.</p></aside>"##,
        text(60)
    ));
    let second = page(&format!(
        r#"<h2>Two</h2>{}<h3 id="mill">The mill</h3>{}"#,
        text(30),
        text(1500)
    ));
    let notes = page(
        r#"<h2>Notes</h2><p id="n2"><a href="c1.xhtml#r2">2.</a> A note in another file.</p><p>Its second paragraph.</p><p id="n3">The next note.</p>"#,
    );
    let items: String = ["c1", "c2", "notes"]
        .map(|n| format!(r#"<item id="{n}" href="{n}.xhtml" media-type="application/xhtml+xml"/>"#))
        .concat();
    let opf = format!(
        r#"<?xml version="1.0"?><package version="3.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>en</dc:language></metadata><manifest>{items}</manifest><spine><itemref idref="c1"/><itemref idref="c2"/><itemref idref="notes"/></spine></package>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("c1.xhtml", first.as_bytes()),
        ("c2.xhtml", second.as_bytes()),
        ("notes.xhtml", notes.as_bytes()),
    ])
}

struct Desk {
    fonts: Fonts,
    covers: CoverCache,
    facts: TestPageFacts,
    metrics: ScreenMetrics,
    canvas: Canvas,
    shared: Shared,
    root: PathBuf,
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

    /// A book of its own, so that no layout of it is saved yet.
    fn open(&mut self, name: &str, preparer: Option<&Path>) -> OpenBook {
        let path = self.root.join(format!("{name}.epub"));
        fs::write(&path, book()).unwrap();
        self.shared.sources.preparer = preparer.map(Path::to_owned);
        let sources = self.shared.sources.clone();
        let screen = OpenBook::open(&path, &sources, &self.shared.settings, &self.metrics);
        let mut screen = screen.unwrap_or_else(|why| panic!("{why}"));
        self.draw(&mut screen);
        screen
    }

    fn draw(&mut self, screen: &mut OpenBook) -> Vec<u8> {
        self.with(|canvas, context| {
            canvas.clear();
            screen.draw(canvas, context);
        });
        self.canvas.pixels.clone()
    }

    fn tap(&mut self, screen: &mut OpenBook, at: (i32, i32)) -> ScreenRequest {
        let request = self.with(|_, context| screen.tap(at.0, at.1, context));
        self.draw(screen);
        request
    }

    /// Waits for the second process, then does the idle work.
    fn finish(&mut self, screen: &mut OpenBook) {
        for _ in 0..600 {
            self.with(|_, context| screen.event(&Prepared, context));
            if screen.preparing_process().is_none() {
                for _ in 0..10 {
                    if !screen.has_idle_work() {
                        break;
                    }
                    self.with(|canvas, context| screen.do_idle_work(canvas, context));
                }
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the second process never ends");
    }
}

/// The link of the page shown whose target ends so, and its middle.
fn mark(screen: &OpenBook, ends: &str) -> (Link, (i32, i32)) {
    let links = screen.document().unwrap().links(screen.page());
    let link = links
        .into_iter()
        .find(|l| l.href.ends_with(ends))
        .unwrap_or_else(|| panic!("no link to {ends}"));
    let b = link.boxes[0];
    let at = (b.x + b.width / 2, b.y + b.height / 2);
    (link, at)
}

/// The note a link of the page shown leads to.
fn note(screen: &OpenBook, ends: &str) -> Option<String> {
    match screen.document().unwrap().follow(&mark(screen, ends).0) {
        Some(Target::Found { note, .. }) => note,
        other => panic!("{ends}: {other:?}"),
    }
}

const BACK: (i32, i32) = (90, 1420);
const FORGET: (i32, i32) = (350, 1420);
const BUTTON: (i32, i32) = (536, 1368);
const PAGE: ScreenRequest = ScreenRequest::Redraw(Refresh::Page);
const CARD: ScreenRequest = ScreenRequest::Update(Refresh::Partial);

#[test]
fn links_lead_to_notes_and_back() {
    let root = std::env::temp_dir().join(format!("kashkol-links-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    reading_data::import::Import {
        koreader: root.join("koreader"),
        books: root.clone(),
        data: root.join("data"),
        settings: None,
    }
    .run(&mut |_, _| {})
    .unwrap();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let sources = Sources {
        fonts: fonts_folder(),
        cache: Some(root.join("cache")),
        data: Some(root.join("data")),
        ..Sources::default()
    };
    let mut desk = Desk {
        fonts: Fonts::open(&fonts_folder()).unwrap(),
        covers: CoverCache::empty(),
        facts: TestPageFacts::default(),
        metrics,
        canvas: Canvas::new(1072, 1448),
        shared: Shared::new(sources),
        root: root.clone(),
    };
    desk.shared.settings = AppSettings::default();

    whole(&mut desk);
    chapter(&mut desk);
    fs::remove_dir_all(&root).unwrap();
}

/// Without the way back that corner is the light's again; with its gesture off
/// it turns the page.
fn the_corner_without_a_way_back(desk: &mut Desk, screen: &mut OpenBook, there: u32) {
    let panel = ScreenRequest::Open(ScreenName::QuickPanel);
    assert_eq!(desk.tap(screen, BACK), panel);
    assert_eq!(screen.page(), there);
    desk.shared.settings.tap_bottom_left_light = false;
    desk.tap(screen, BACK);
    assert_eq!(screen.page(), there - 1);
}

fn whole(desk: &mut Desk) {
    let mut screen = desk.open("whole", None);
    let first = desk.draw(&mut screen);

    assert_eq!(note(&screen, "n1").unwrap(), "1. A note on the same file.");
    let other = note(&screen, "n2").unwrap();
    assert!(other.contains("another file"), "{other}");
    assert!(other.contains("second paragraph"), "{other}");
    assert!(!other.contains("next note"), "{other}");
    assert_eq!(note(&screen, "mill"), None, "a place, not a note");

    // The note opens over the page, and a tap above closes it.
    let (_, at) = mark(&screen, "n1");
    assert_eq!(desk.tap(&mut screen, at), CARD);
    assert_eq!(screen.card_text().unwrap(), "1. A note on the same file.");
    assert_eq!(desk.tap(&mut screen, (500, 100)), CARD);
    assert_eq!(screen.card_text(), None);
    assert_eq!(desk.draw(&mut screen), first);

    // To the note, to the link back, and so where it was.
    let (_, at) = mark(&screen, "n2");
    desk.tap(&mut screen, at);
    assert_eq!(desk.tap(&mut screen, BUTTON), PAGE);
    let there = screen.page();
    assert!(there > 2, "{there}");
    let (_, back) = mark(&screen, "r2");
    assert_eq!(desk.tap(&mut screen, back), PAGE);
    assert_eq!(screen.page(), 0);
    assert_eq!(desk.draw(&mut screen), first, "nothing to go back to");

    // A plain link jumps at once; Back returns, the cross forgets.
    let (_, mill) = mark(&screen, "mill");
    assert_eq!(desk.tap(&mut screen, mill), PAGE);
    assert_ne!(screen.page(), 0);
    assert_eq!(desk.tap(&mut screen, BACK), PAGE);
    assert_eq!(screen.page(), 0);
    desk.tap(&mut screen, mill);
    let there = screen.page();
    assert_eq!(desk.tap(&mut screen, FORGET), CARD);
    assert_eq!(screen.page(), there);
    the_corner_without_a_way_back(desk, &mut screen, there);

    // After some pages the way back goes by itself.
    screen.go_to(0);
    desk.draw(&mut screen);
    desk.tap(&mut screen, mill);
    for _ in 0..7 {
        desk.tap(&mut screen, (900, 700));
    }
    let there = screen.page();
    desk.tap(&mut screen, BACK);
    assert_eq!(screen.page(), there - 1);

    screen.go_to(0);
    desk.draw(&mut screen);
    let (_, broken) = mark(&screen, "nowhere");
    assert_eq!(
        desk.tap(&mut screen, broken),
        ScreenRequest::Redraw(Refresh::Partial)
    );
    assert_eq!(screen.page(), 0);
    desk.tap(&mut screen, (500, 100));
    let (_, web) = mark(&screen, "example.org/mill");
    assert_eq!(desk.tap(&mut screen, web), CARD);
    assert_eq!(screen.card_text().unwrap(), "https://example.org/mill");
    assert_eq!(desk.tap(&mut screen, BUTTON), CARD);
    assert_eq!(screen.card_text(), None);
}

/// While only the first chapter is laid out.
fn chapter(desk: &mut Desk) {
    // The second process does not come: the card says so and can jump.
    let fails = Path::new("/usr/bin/false");
    let mut screen = desk.open("fails", Some(fails));
    assert!(screen.preparing().is_some(), "a chapter alone");
    for _ in 0..600 {
        if screen.has_idle_work() {
            desk.with(|canvas, context| screen.do_idle_work(canvas, context));
        }
        desk.with(|_, context| screen.event(&Prepared, context));
        if screen.preparing_process().is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let (_, at) = mark(&screen, "n2");
    desk.tap(&mut screen, at);
    let said = screen.card_text().unwrap();
    assert!(said.contains("not ready"), "{said}");
    assert_eq!(desk.tap(&mut screen, BUTTON), PAGE);
    assert_eq!(screen.card_text(), None);
    assert_eq!(desk.tap(&mut screen, BACK), PAGE);
    assert_eq!(screen.page(), 0);

    // It does come: the card is there at once, and the note follows.
    let real = PathBuf::from(env!("CARGO_BIN_EXE_kashkol"));
    let mut screen = desk.open("comes", Some(&real));
    assert_eq!(note(&screen, "n1").unwrap(), "1. A note on the same file.");
    desk.with(|canvas, context| screen.do_idle_work(canvas, context));
    let (_, at) = mark(&screen, "n2");
    assert_eq!(desk.tap(&mut screen, at), CARD);
    assert_eq!(screen.card_text().unwrap(), "Looking for the note…");
    desk.finish(&mut screen);
    desk.draw(&mut screen);
    let said = screen.card_text().unwrap();
    assert!(screen.preparing().is_none());
    assert!(said.contains("another file"), "{said}");
}
