//! The last three searches under an empty field, in the library and in a book.
//! With `KASHKOL_PICTURES` set, the two screens are written there.

mod common;

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

use common::{fonts_folder, zip};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::reading::OpenBook;
use kashkol::screens::{
    Context, Screen, ScreenRequest, Shared, Sources, TestPageFacts, book_search, search,
};
use kashkol::text::Fonts;
use reading_data::{Searches, keep_search, searches};

fn book() -> Vec<u8> {
    let text = "<p>Mr. Bennet let Netherfield at last.</p>".repeat(40);
    let page = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>1</title></head><body>{text}</body></html>"#
    );
    let opf = r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", page.as_bytes()),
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
        book: Option<&mut OpenBook>,
        f: impl FnOnce(&mut Canvas, &mut Context) -> T,
    ) -> T {
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: self.metrics,
            shared: &mut self.shared,
            book: book.map(|b| b as &mut dyn kashkol::screens::ShownBook),
        };
        f(&mut self.canvas, &mut context)
    }

    fn draw(&mut self, book: Option<&mut OpenBook>, screen: &mut dyn Screen) {
        self.with(book, |canvas, context| {
            canvas.clear();
            screen.draw(canvas, context);
        });
    }

    fn picture(&self, name: &str) {
        let Some(folder) = std::env::var_os("KASHKOL_PICTURES") else {
            return;
        };
        let file = BufWriter::new(File::create(Path::new(&folder).join(name)).unwrap());
        let mut encoder = png::Encoder::new(file, 1072, 1448);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&self.canvas.pixels).unwrap();
    }
}

/// The first chip and "Clear", in the library and in a book.
/// A chip and "Clear", the same in the library and in a book.
const PAST: ((i32, i32), (i32, i32)) = ((100, 346), (962, 256));

#[test]
fn past_searches_are_shown_searched_and_forgotten() {
    let root = std::env::temp_dir().join(format!("kashkol-searches-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let books = root.join("books");
    fs::create_dir_all(&books).unwrap();
    let path = books.join("made-up.epub");
    fs::write(&path, book()).unwrap();
    let data = root.join("data");
    let sources = Sources {
        at: None,
        fonts: fonts_folder(),
        cache: Some(root.join("cache")),
        data: Some(data.clone()),
        settings: Some(root.join("settings.lua")),
        preparer: None,
    };
    let shape = ScreenShape {
        width: 1072,
        height: 1448,
        dpi: 300,
        rotation: 0,
    };
    let metrics = ScreenMetrics::load(None, shape).0;
    let mut desk = Desk {
        fonts: Fonts::open(&fonts_folder()).unwrap(),
        covers: CoverCache::open(&books, Some(root.join("cache"))),
        facts: TestPageFacts::default(),
        metrics,
        canvas: Canvas::new(1072, 1448),
        shared: Shared::new(sources.clone()),
    };
    let library = || searches(&data, Searches::Library);
    let in_books = || searches(&data, Searches::Books);
    for one in [
        "a very long search that does not fit in one chip",
        "جین",
        "নদী",
    ] {
        keep_search(&data, Searches::Library, one).unwrap();
    }
    for one in ["ball", "Netherfield", "Bennet"] {
        keep_search(&data, Searches::Books, one).unwrap();
    }

    // The library: the newest chip searches, and stays first.
    let mut screen = desk.with(None, |_, c| search::open(c)).unwrap();
    desk.draw(None, screen.as_mut());
    desk.picture("search-last.png");
    let shown = desk.canvas.pixels.clone();
    keep_search(&data, Searches::Library, "newer").unwrap();
    // A screen opened again reads the file again.
    let mut screen = desk.with(None, |_, c| search::open(c)).unwrap();
    desk.draw(None, screen.as_mut());
    assert_ne!(desk.canvas.pixels, shown);
    let (chip, clear) = PAST;
    let request = desk.with(None, |_, c| screen.tap(chip.0, chip.1, c));
    assert!(matches!(request, ScreenRequest::Update(_)), "{request:?}");
    assert_eq!(library()[0], "newer");
    let mut screen = desk.with(None, |_, c| search::open(c)).unwrap();
    desk.draw(None, screen.as_mut());
    desk.with(None, |_, c| screen.tap(clear.0, clear.1, c));
    assert!(library().is_empty());
    assert_eq!(in_books(), ["Bennet", "Netherfield", "ball"]);
    keep_search(&data, Searches::Library, "harbour").unwrap();

    // In a book: a chip searches at once.
    let settings = desk.shared.settings.clone();
    let mut reading = OpenBook::open(&path, &sources, &settings, &metrics).unwrap();
    let open = |desk: &mut Desk, reading: &mut OpenBook| {
        let mut screen = desk
            .with(Some(reading), |_, c| book_search::open(c))
            .unwrap();
        desk.draw(Some(reading), screen.as_mut());
        screen
    };
    keep_search(&data, Searches::Books, "নদী").unwrap();
    keep_search(&data, Searches::Books, "دریا").unwrap();
    keep_search(&data, Searches::Books, "Netherfield").unwrap();
    let mut screen = open(&mut desk, &mut reading);
    desk.picture("search-last-book.png");
    assert_eq!(in_books(), ["Netherfield", "دریا", "নদী"]);
    let (chip, clear) = PAST;
    keep_search(&data, Searches::Books, "Bennet").unwrap();
    let mut again = open(&mut desk, &mut reading);
    let request = desk.with(Some(&mut reading), |_, c| again.tap(chip.0, chip.1, c));
    assert!(matches!(request, ScreenRequest::Redraw(_)), "{request:?}");
    assert_eq!(in_books()[0], "Bennet");

    desk.with(Some(&mut reading), |_, c| screen.tap(clear.0, clear.1, c));
    assert!(in_books().is_empty());

    // Searched in parts, the matches are those of the whole.
    {
        use kashkol::screens::ShownBook;
        let document = reading.document().unwrap();
        let places = |found: Vec<kashkol_engine::Match>| {
            found.into_iter().map(|m| m.start).collect::<Vec<_>>()
        };
        let pages = document.page_count().unwrap();
        assert!(pages > 1);
        let parts = (0..pages)
            .flat_map(|p| places(document.search_pages("Bennet", 1000, p..p + 1).unwrap()))
            .collect::<Vec<_>>();
        assert_eq!(parts, places(document.search("Bennet", 1000).unwrap()));
        assert_eq!(parts.len(), 40);
    }

    // A long search: the screen says so, a part is searched between touches
    // and the results are shown once. The field stops it.
    keep_search(&data, Searches::Books, "Netherfield").unwrap();
    desk.shared.search_wait = std::time::Duration::ZERO;
    for stop in [false, true] {
        let mut screen = open(&mut desk, &mut reading);
        desk.with(Some(&mut reading), |_, c| screen.tap(chip.0, chip.1, c));
        desk.draw(Some(&mut reading), screen.as_mut());
        assert!(screen.has_idle_work());
        if stop {
            let field = desk.with(Some(&mut reading), |_, c| screen.tap(500, 153, c));
            assert!(matches!(field, ScreenRequest::Redraw(_)), "{field:?}");
        } else {
            let mut shown = 0;
            while screen.has_idle_work() {
                let areas = desk.with(Some(&mut reading), |on, c| screen.do_idle_work(on, c));
                let ready = screen.has_partial_picture();
                shown += u32::from(!areas.is_empty() && (ready || !screen.has_idle_work()));
            }
            assert!((1..=2).contains(&shown), "{shown}");
        }
        assert!(!screen.has_idle_work());
    }
    assert_eq!(library(), ["harbour"]);
    drop(reading);
    fs::remove_dir_all(&root).unwrap();
}
