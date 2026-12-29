//! A word held has its meaning in a card, with the bar of words over the page:
//! each of them does its work at one tap. The engine is one for the process, so
//! everything is in one test.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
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
use kashkol::screens::reading::OpenBook;
use kashkol::screens::words::overlay::{self, Choice, Question};
use kashkol::screens::{Context, Screen, ScreenRequest, Shared, ShownBook, Sources, TestPageFacts};
use kashkol::text::Fonts;
use kashkol_services::{Config, Workers};

fn book() -> Vec<u8> {
    let text = format!(
        "<p>{}</p>",
        "The keeper counted the ships again. ".repeat(3)
    )
    .repeat(40);
    let chapter = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" lang="en"><head><title>1</title></head><body>{text}</body></html>"#
    );
    let opf = r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", chapter.as_bytes()),
    ])
}

/// The first word found on a line at about `y`.
fn word(screen: &OpenBook, y: i32) -> (i32, i32) {
    let document = screen.document().expect("a book");
    (200..900)
        .step_by(20)
        .flat_map(|x| (y..y + 120).step_by(10).map(move |y| (x, y)))
        .find(|&at| {
            document
                .select(screen.page(), at, at, true)
                .is_some_and(|s| {
                    let boxes = document.boxes(screen.page(), &s.start, &s.end);
                    boxes.iter().any(|b| {
                        (b.x..b.x + b.width).contains(&at.0)
                            && (b.y..b.y + b.height).contains(&at.1)
                    })
                })
        })
        .expect("a word there")
}

struct Shown(Arc<Mutex<Vec<Vec<u8>>>>);

impl Device for Shown {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> std::io::Result<()> {
        self.0.lock().unwrap().push(canvas.pixels.clone());
        Ok(())
    }

    fn grab(&mut self, _: bool) -> std::io::Result<()> {
        Ok(())
    }
}

/// The screens shown at the start, then for each of the gestures.
fn driven(app: &mut App, gestures: Vec<Gesture>) -> Vec<Vec<Vec<u8>>> {
    let shown = Arc::new(Mutex::new(Vec::new()));
    let (sender, events) = std::sync::mpsc::channel();
    let seen = shown.clone();
    let player = std::thread::spawn(move || {
        let pause = Duration::from_millis(900);
        std::thread::sleep(pause);
        let mut steps = vec![seen.lock().unwrap().clone()];
        for gesture in gestures {
            let before = seen.lock().unwrap().len();
            sender.send(Event::Touch(gesture)).unwrap();
            std::thread::sleep(pause);
            steps.push(seen.lock().unwrap()[before..].to_vec());
        }
        sender.send(Event::Quit).unwrap();
        steps
    });
    let mut device = Shown(shown);
    app.run(
        &mut device,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    player.join().unwrap()
}

/// A folder of its own for one book and what is kept of it.
struct Case {
    root: PathBuf,
    path: PathBuf,
    sources: Sources,
    metrics: ScreenMetrics,
}

impl Case {
    fn new(root: &Path, name: &str) -> Case {
        let root = root.join(name);
        fs::create_dir_all(&root).unwrap();
        let path = root.join("en.epub");
        fs::write(&path, book()).unwrap();
        reading_data::import::Import {
            koreader: root.join("koreader"),
            books: root.clone(),
            data: root.join("data"),
            settings: None,
        }
        .run(&mut |_, _| {})
        .unwrap();
        let sources = Sources {
            fonts: fonts_folder(),
            cache: Some(root.join("cache")),
            data: Some(root.join("data")),
            ..Sources::default()
        };
        Case {
            root,
            path,
            sources,
            metrics: ScreenMetrics::compute(ScreenShape::PW4),
        }
    }

    fn workers(&self) -> Workers {
        Workers::new(Config {
            dictionaries: self.root.join("dict"),
            statistics: self.root.join("statistics.sqlite3"),
            statistics_settings: Default::default(),
            data: self.root.join("data"),
            app_version: "0".into(),
            subject_overrides: Vec::new(),
            covers: Arc::new(|_, _, _, _| {}),
            wake: Arc::new(|| {}),
        })
    }

    fn open(&self) -> OpenBook {
        let settings = Default::default();
        OpenBook::open(&self.path, &self.sources, &settings, &self.metrics)
            .unwrap_or_else(|why| panic!("{why}"))
    }

    fn run(&self, gestures: Vec<Gesture>) -> Vec<Vec<Vec<u8>>> {
        let mut app = App::new(
            Fonts::open(&fonts_folder()).unwrap(),
            CoverCache::empty(),
            TestPageFacts::default(),
            Log::default(),
            self.metrics,
        );
        app.shared.sources = self.sources.clone();
        app.shared.workers = Some(self.workers());
        app.start_with(Box::new(self.open()));
        driven(&mut app, gestures)
    }

    fn kept(&self) -> String {
        let own = reading_data::RecordFolders::own(&self.root.join("data"))
            .own_folder(self.path.to_str().unwrap())
            .unwrap();
        fs::read_to_string(own.join("metadata.epub.lua")).unwrap_or_default()
    }
}

fn hold((x, y): (i32, i32)) -> Gesture {
    Gesture::Hold { x, y }
}

fn tap((x, y): (i32, i32)) -> Gesture {
    Gesture::Tap { x, y }
}

/// The middle of a word of the bar.
fn on(bar: Rect, highlighted: bool, choice: Choice) -> (i32, i32) {
    let cells = overlay::cells(bar, highlighted, false);
    let (.., cell) = cells.into_iter().find(|c| c.0 == choice).unwrap();
    (cell.x + cell.w / 2, cell.y + cell.h / 2)
}

// A key of the keyboard and the button that saves a note.
const Q: (i32, i32) = (63, 1033);
const SAVE: (i32, i32) = (902, 145);
/// Clear of the clock under the page.
const PAGE: std::ops::Range<usize> = 0..1380 * 1072;

#[test]
fn each_word_over_the_card_works_at_one_tap() {
    let root = std::env::temp_dir().join(format!("kashkol-over-card-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    // A word near the top, one in the middle, and one that the card covers.
    for (name, line) in [("top", 60), ("middle", 400), ("bottom", 1150)] {
        let case = Case::new(&root, name);
        let screen = case.open();
        let at = word(&screen, line);
        let area = screen.page_area();
        drop(screen);
        let metrics = case.metrics;
        // Where the bar is to be seen: at the top, or, for a word there, over
        // the card.
        let bar = |highlighted| {
            let mut bar = overlay::bar(&metrics, area, &[], highlighted);
            if name == "top" {
                bar.y = 1448 - 751 - 32 - bar.h;
            }
            bar
        };
        let (chip, _) = overlay::offer(&metrics, bar(false));
        let mark = tap(on(bar(false), false, Choice::Highlight));

        let steps = case.run(vec![hold(at), mark, tap((chip.x + 40, chip.y + 40))]);
        assert!(
            case.kept().contains("underscore"),
            "{name}: {}",
            case.kept()
        );
        assert_eq!(steps[2].len(), 1, "{name}: Highlight, refreshes");
        assert!(
            steps[2][0][PAGE] != steps[0].last().unwrap()[PAGE],
            "{name}"
        );
        assert_eq!(steps[3].len(), 1, "{name}: the offer, refreshes");

        // The word is highlighted now: Add note, then Edit note.
        let note = tap(on(bar(true), true, Choice::Note));
        let steps = case.run(vec![hold(at), note, tap(Q), tap(SAVE)]);
        assert_eq!(steps[2].len(), 1, "{name}: Add note, refreshes");
        let kept = case.kept();
        assert!(kept.contains(r#"["note"] = "q","#), "{name}: {kept}");
        case.run(vec![hold(at), note, tap(Q), tap(SAVE)]);
        let kept = case.kept();
        assert!(kept.contains(r#"["note"] = "qq","#), "{name}: {kept}");

        // Remove asks, and its Delete takes the highlight away.
        let mut fonts = Fonts::open(&fonts_folder()).unwrap();
        let asked = Question::Delete { has_note: true };
        let delete = overlay::buttons(&metrics, &mut fonts, asked)[1];
        let steps = case.run(vec![
            hold(at),
            tap(on(bar(true), true, Choice::Highlight)),
            tap((delete.x + 20, delete.y + 20)),
        ]);
        assert_eq!(steps[2].len(), 1, "{name}: Remove, refreshes");
        let kept = case.kept();
        assert!(!kept.contains("underscore"), "{name}: {kept}");

        // Search: its page, not the one the word is on.
        let search = tap(on(bar(false), false, Choice::Search));
        let steps = case.run(vec![hold(at), search]);
        assert_eq!(steps[2].len(), 1, "{name}: Search, refreshes");
        let (opened, card) = (steps[0].last().unwrap(), steps[1].last().unwrap());
        let found = &steps[2][0];
        assert!(
            found[PAGE] != opened[PAGE] && found[PAGE] != card[PAGE],
            "{name}"
        );

        // Dictionary: the card is it, and stays. A tap with nothing added
        // closes the card and the selection, as ever.
        let meaning = tap(on(bar(false), false, Choice::Dictionary));
        let steps = case.run(vec![hold(at), meaning, tap((8, 660))]);
        let (opened, card) = (steps[0].last().unwrap(), steps[1].last().unwrap());
        assert!(steps[2].len() <= 1, "{name}: Dictionary, refreshes");
        for shown in &steps[2] {
            // Above the card nothing moved, and the card may only have got
            // its answer.
            let above = 0..697 * 1072;
            assert!(
                shown[above.clone()] == card[above],
                "{name}: the card stays"
            );
            assert!(shown[PAGE] != opened[PAGE], "{name}: the card stays");
        }
        assert_eq!(steps[3].len(), 1, "{name}: outside, refreshes");
        assert!(steps[3][0][PAGE] == opened[PAGE], "{name}");
        copy_takes_the_word(&case, at, bar(false));
    }
    fs::remove_dir_all(&root).unwrap();
}

/// Nothing shows what was copied, so the screens are asked.
fn copy_takes_the_word(case: &Case, at: (i32, i32), bar: Rect) {
    let mut fonts = Fonts::open(&fonts_folder()).unwrap();
    let mut covers = CoverCache::empty();
    let facts = TestPageFacts::default();
    let mut shared = Shared::new(case.sources.clone());
    shared.workers = Some(case.workers());
    let mut canvas = Canvas::new(1072, 1448);
    let mut context = Context {
        fonts: &mut fonts,
        covers: &mut covers,
        facts: &facts,
        metrics: case.metrics,
        shared: &mut shared,
        book: None,
    };
    let mut screen = case.open();
    screen.draw(&mut canvas, &mut context);
    screen.hold(at.0, at.1, &mut context);
    let ScreenRequest::Push(mut card) = screen.lift(at.0, at.1, &mut context) else {
        panic!("no card");
    };
    screen.draw(&mut canvas, &mut context);
    card.draw(&mut canvas, &mut context);
    let (x, y) = on(bar, false, Choice::Copy);
    assert_eq!(
        card.tap(x, y, &mut context),
        ScreenRequest::CloseAndTap(x, y)
    );
    assert_eq!(
        screen.tap(x, y, &mut context),
        ScreenRequest::Update(Refresh::Partial)
    );
    assert!(!screen.copied_text().is_empty());
}
