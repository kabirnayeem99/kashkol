//! How many times the panel is refreshed for each touch of the keyboard. Every
//! refresh waits for the one before, so letters that come one after another are
//! seen one by one.

mod common;

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use common::{fonts_folder, zip};
use kashkol::app::{App, Limits};
use kashkol::canvas::{Canvas, Rect};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::library::cover_area;
use kashkol::screens::{Context, ScreenRequest, Shared, Sources, TestPageFacts, search};
use kashkol::text::Fonts;
use reading_data::{Searches, keep_search};
use ui::data::{Data, Key as DataKey, Purpose, Value};
use ui::keyboard::Press;
use ui::screens::ScreenId;
use ui::ui::Ui;
use ui::widgets::{Act, ScreenSize};

/// The keyboard as the search pages lay it, asked for where a key is.
fn key_with(
    purpose: Purpose,
    wanted: impl Fn(Press) -> bool,
    symbols: bool,
    language: i64,
) -> Gesture {
    struct Words(i64);
    impl Data for Words {
        fn get(&self, key: DataKey) -> Value<'_> {
            match key {
                DataKey::KeyboardLanguage => Value::Int(self.0),
                // So that the cross that empties the field is there.
                DataKey::Entry => Value::Text("a"),
                _ => Value::None,
            }
        }
        fn set(&mut self, _: DataKey, _: Value<'_>) {}
    }
    let mut ui = Ui::new(ScreenSize::new(
        ScreenShape::PW4.width,
        ScreenShape::PW4.height,
        ScreenShape::PW4.dpi,
    ));
    ui.open(ScreenId::TextEntry(purpose));
    let mut canvas = ui::canvas::Canvas::new(
        ScreenShape::PW4.width as u32,
        ScreenShape::PW4.height as u32,
    );
    let mut fonts = ui::text::Fonts::open(&fonts_folder()).unwrap();
    let mut words = Words(language);
    ui.render(&mut canvas, &mut fonts, &words);
    let find = |ui: &Ui, wanted: &dyn Fn(Press) -> bool| {
        let node = ui
            .nodes()
            .iter()
            .find(|n| matches!(n.act, Some(Act::Key(p)) if wanted(p)));
        let acts: Vec<_> = ui.nodes().iter().filter_map(|n| n.act).collect();
        let a = node.unwrap_or_else(|| panic!("no key in {acts:?}")).area;
        Gesture::Tap {
            x: a.x + a.w / 2,
            y: a.y + a.h / 2,
        }
    };
    if symbols {
        let Gesture::Tap { x, y } = find(&ui, &|p| p == Press::Symbols) else {
            unreachable!()
        };
        ui.tap(x, y, &mut words);
        ui.render(&mut canvas, &mut fonts, &words);
    }
    find(&ui, &wanted)
}

fn key(press: Press) -> Gesture {
    key_with(Purpose::Search, |p| p == press, false, 0)
}

/// What clears the field of the page for `purpose`.
fn cross(purpose: Purpose) -> Gesture {
    key_with(purpose, |p| p == Press::Clear, false, 0)
}

fn letter(c: char) -> Gesture {
    key(Press::Char(c))
}

fn tap(x: i32, y: i32) -> Gesture {
    Gesture::Tap { x, y }
}

fn book(title: &str) -> Vec<u8> {
    let text = "<p>Boats came in before the rain.</p>".repeat(100);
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

/// How long the panel takes over one change here.
const PANEL: Duration = Duration::from_millis(60);
/// Longer than any wait of the app's after a touch.
const SETTLED: Duration = Duration::from_millis(700);

/// A panel that takes its time, noting what it was asked to show.
struct Counter {
    shown: Arc<Mutex<Vec<Rect>>>,
    free: Instant,
}

impl Counter {
    fn take(&mut self, area: Rect) -> io::Result<()> {
        self.wait()?;
        self.shown.lock().unwrap().push(area);
        self.free = Instant::now() + PANEL;
        Ok(())
    }
}

impl Device for Counter {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> io::Result<()> {
        self.take(Rect::new(0, 0, canvas.width, canvas.height))
    }

    fn show_area(&mut self, _: &Canvas, area: Rect, _: Refresh) -> io::Result<()> {
        self.take(area)
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn wait(&mut self) -> io::Result<()> {
        std::thread::sleep(self.free.saturating_duration_since(Instant::now()));
        Ok(())
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("kashkol-keys-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("books")).unwrap();
        fs::create_dir_all(path.join("data/store")).unwrap();
        fs::write(path.join("data/store/done"), "version 1\n").unwrap();
        Folder(path)
    }

    fn run(&self, steps: Vec<(&'static str, Vec<Gesture>)>) -> Vec<(&'static str, Vec<Rect>)> {
        let fonts = Fonts::open(&fonts_folder()).unwrap();
        let data = self.0.join("data");
        let books = self.0.join("books");
        let covers = CoverCache::open_own(&books, None, Some(data.clone()), &Default::default());
        let log = Log::new(self.0.join("log"));
        let mut app = App::new(
            fonts,
            covers,
            TestPageFacts::default(),
            log,
            ScreenMetrics::compute(ScreenShape::PW4),
        );
        app.shared.sources.fonts = fonts_folder();
        app.shared.sources.data = Some(data);
        let (sender, receiver) = mpsc::channel();
        let shown = Arc::new(Mutex::new(Vec::new()));
        let mut device = Counter {
            shown: shown.clone(),
            free: Instant::now(),
        };
        // The finger: one step, then time for the app to settle.
        let finger = std::thread::spawn(move || {
            std::thread::sleep(SETTLED * 3);
            let mut seen = Vec::new();
            for (name, gestures) in steps {
                shown.lock().unwrap().clear();
                for gesture in gestures {
                    let _ = sender.send(Event::Touch(gesture));
                }
                std::thread::sleep(SETTLED);
                seen.push((name, std::mem::take(&mut *shown.lock().unwrap())));
            }
            let _ = sender.send(Event::Quit);
            seen
        });
        let limits = Limits {
            total: Duration::from_secs(180),
            ..Limits::default()
        };
        app.run(&mut device, &receiver, limits, Instant::now(), None)
            .unwrap();
        finger.join().unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn one(name: &'static str, gesture: Gesture) -> (&'static str, Vec<Gesture>) {
    (name, vec![gesture])
}

/// What is typed, shifted, hidden and brought back, on either search page.
fn typing(purpose: Purpose) -> Vec<(&'static str, Vec<Gesture>)> {
    let mut steps = vec![one("first letter", letter('b'))];
    for c in "oatsbefo".chars() {
        steps.push(one("letter", letter(c)));
    }
    steps.extend([
        one("tenth letter", letter('r')),
        one("delete", key(Press::Backspace)),
        ("delete held", vec![hold(key(Press::Backspace))]),
        one("shift", key(Press::Shift)),
        one("capital", letter('a')),
        one("symbols", key(Press::Symbols)),
        one(
            "a figure",
            key_with(purpose, |p| p == Press::Char('1'), true, 0),
        ),
        one("letters again", key(Press::Symbols)),
        one("clear", cross(purpose)),
        (
            "ten quick presses",
            "boatsbefor".chars().map(letter).collect(),
        ),
        one("clear", cross(purpose)),
        one("to Bangla", key(Press::Language)),
        one(
            "Bangla letter",
            key_with(purpose, |p| p == Press::Char('ক'), false, 1),
        ),
        one("to Urdu", key(Press::Language)),
        one(
            "Urdu letter",
            key_with(purpose, |p| p == Press::Char('ق'), false, 2),
        ),
        one("to English", key(Press::Language)),
        ("language list", vec![hold(key(Press::Language))]),
    ]);
    steps
}

fn hold(gesture: Gesture) -> Gesture {
    match gesture {
        Gesture::Tap { x, y } => Gesture::Hold { x, y },
        other => other,
    }
}

/// Every touch is one change of the panel: in the library's search the
/// results come in a second one, once typing rests.
fn check(seen: &[(&'static str, Vec<Rect>)], results_after: bool) {
    for (step, shown) in seen {
        let most = match *step {
            "letter" | "first letter" | "tenth letter" | "capital" | "a figure" | "b"
            | "ten quick presses" | "delete" | "delete held" | "Bangla letter" | "Urdu letter"
                if results_after =>
            {
                2
            }
            // What opens says so first.
            "book" | "a result opened" => 2,
            // The covers come after the page, all together.
            "leave with it up" if results_after => 2,
            _ => 1,
        };
        assert!(shown.len() <= most, "{step}: {shown:?}");
        // The book search has nothing to take a word with a held delete.
        assert!(
            !shown.is_empty() || *step == "delete held",
            "{step}: nothing shown"
        );
    }
}

#[test]
fn library_search() {
    let folder = Folder::new("library");
    let books = folder.0.join("books");
    fs::write(books.join("0.epub"), book("Boats before rain")).unwrap();
    // The rest are only names, which is enough to search.
    for n in 0..5000 {
        fs::write(books.join(format!("Boat {n}.txt")), "").unwrap();
    }
    keep_search(&folder.0.join("data"), Searches::Library, "rain").unwrap();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let open = tap(400, metrics.scale(135));
    let back = tap(80, 153);
    let first_row = tap(500, 272);
    let chip = tap(120, 330);
    let tab = key(Press::Hide);
    let enter = tap(940, key_y(key(Press::Symbols)));
    let field = tap(400, 153);
    let mut steps = vec![one("open", open)];
    steps.extend(typing(Purpose::Search));
    steps.extend([
        // A tap beside the list of languages.
        one("list closed", tap(30, 200)),
        one("hide by the tab", tab),
        one("show by the field", field),
        one("hide by Enter", enter),
        one("show again", field),
        one("clear", cross(Purpose::Search)),
        one("a recent search", chip),
        one("show by the field", field),
        one("leave with it up", back),
        one("open again", open),
        one("b", letter('b')),
        one("a result opened", first_row),
    ]);
    check(&folder.run(steps), true);
}

fn key_y(gesture: Gesture) -> i32 {
    match gesture {
        Gesture::Tap { y, .. } => y,
        _ => unreachable!(),
    }
}

#[test]
fn book_search() {
    let folder = Folder::new("book");
    fs::write(folder.0.join("books/0.epub"), book("Boats")).unwrap();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let cover = cover_area(&metrics, 0);
    let mut steps = vec![
        one("book", tap(cover.x + cover.w / 2, cover.y + cover.h / 2)),
        one("toolbar", tap(536, 724)),
        one("open search", tap(771, 125)),
    ];
    steps.extend(typing(Purpose::BookSearch));
    steps.extend([
        one("list closed", tap(30, 200)),
        one("hide by the tab", key(Press::Hide)),
        one("show by the field", tap(400, 153)),
        one("b", letter('b')),
        one("search by Enter", tap(940, key_y(key(Press::Symbols)))),
        one("back to typing", tap(400, 153)),
        one("leave with it up", tap(80, 153)),
    ]);
    check(&folder.run(steps), false);
}

/// Results are looked for a moment after the last letter. A row tapped before
/// that opens the book it shows, not the one that is about to take its place.
#[test]
fn a_row_opens_the_book_it_shows() {
    let folder = Folder::new("row");
    for title in ["Amber", "Cab"] {
        fs::write(folder.0.join("books").join(format!("{title}.txt")), "x").unwrap();
    }
    let mut covers = CoverCache::open(&folder.0.join("books"), None);
    let mut shared = Shared::new(Sources {
        fonts: fonts_folder(),
        ..Sources::default()
    });
    let mut fonts = Fonts::open(&fonts_folder()).unwrap();
    let mut canvas = Canvas::new(ScreenShape::PW4.width, ScreenShape::PW4.height);
    let facts = TestPageFacts::default();
    let mut context = Context {
        fonts: &mut fonts,
        covers: &mut covers,
        facts: &facts,
        metrics: ScreenMetrics::compute(ScreenShape::PW4),
        shared: &mut shared,
        book: None,
    };
    let mut screen = search::open(&mut context).unwrap();
    screen.draw(&mut canvas, &mut context);
    let mut press = |gesture: Gesture, canvas: &mut Canvas, context: &mut Context| {
        let Gesture::Tap { x, y } = gesture else {
            unreachable!()
        };
        let request = screen.tap(x, y, context);
        if matches!(request, ScreenRequest::Update(_)) {
            screen.update(canvas, context);
        }
        if gesture == letter('a') {
            screen.rested(canvas, context);
        }
        request
    };
    press(letter('a'), &mut canvas, &mut context);
    let (row, amber) = (300..900)
        .step_by(20)
        .find_map(|y| match press(tap(400, y), &mut canvas, &mut context) {
            ScreenRequest::Read(path) => Some((y, path)),
            _ => None,
        })
        .unwrap();
    assert!(amber.ends_with("Amber.txt"), "{}", amber.display());
    // Only "Cab" has these letters, but the row still shows the other.
    press(letter('b'), &mut canvas, &mut context);
    let request = press(tap(400, row), &mut canvas, &mut context);
    assert_eq!(request, ScreenRequest::Read(amber));
}
