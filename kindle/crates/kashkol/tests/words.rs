//! Selecting and highlighting on real pages, with made-up books. The engine is
//! one for the process, so everything is in one test.

mod common;

use std::fs;
use std::path::Path;

use common::{fonts_folder, zip};
use kashkol::app::{App, Limits};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::ScreenRequest::Update;
use kashkol::screens::reading::OpenBook;
use kashkol::screens::words::overlay::{self, Question};
use kashkol::screens::{
    Context, Screen, ScreenRequest, Shared, ShownBook, Sources, TestPageFacts, highlights,
};
use kashkol::text::Fonts;
use kashkol_services::{Config, Workers};
use reading_data::AppSettings;

fn book(sentence: &str, language: &str) -> Vec<u8> {
    let text = format!("<p>{}</p>", sentence.repeat(3)).repeat(40);
    let chapter = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" lang="{language}"><head><title>1</title></head><body>{text}</body></html>"#
    );
    let opf = format!(
        r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>{language}</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", chapter.as_bytes()),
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

    fn hold(&mut self, screen: &mut OpenBook, at: (i32, i32)) -> ScreenRequest {
        self.with(|_, context| screen.hold(at.0, at.1, context))
    }

    fn tap(&mut self, screen: &mut OpenBook, at: (i32, i32)) -> ScreenRequest {
        self.with(|_, context| screen.tap(at.0, at.1, context))
    }
}

/// Where the choices of a question are.
fn choices(desk: &mut Desk, asked: Question) -> Vec<kashkol::canvas::Rect> {
    overlay::buttons(&desk.metrics, &mut desk.fonts, asked)
}

/// A place on each choice of the question whether a highlight is to go.
fn remove_or_not(desk: &mut Desk) -> [(i32, i32); 2] {
    let asked = choices(desk, Question::Delete { has_note: false });
    [0, 1].map(|i| (asked[i].x + 20, asked[i].y + 20))
}

/// The middle of a word on the line at about `y`.
fn word(screen: &OpenBook, y: i32) -> (i32, i32) {
    let document = screen.document().expect("a book");
    (200..900)
        .step_by(20)
        .flat_map(|x| (y..y + 120).step_by(10).map(move |y| (x, y)))
        .find(|&at| {
            document
                .select(screen.page(), at, at, true)
                .is_some_and(|s| {
                    document
                        .boxes(screen.page(), &s.start, &s.end)
                        .iter()
                        .any(|b| {
                            (b.x..b.x + b.width).contains(&at.0)
                                && (b.y..b.y + b.height).contains(&at.1)
                        })
                })
        })
        .expect("a word there")
}

#[test]
fn words_are_selected_highlighted_and_removed() {
    let root = std::env::temp_dir().join(format!("kashkol-words-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let sources = Sources {
        fonts: fonts_folder(),
        cache: Some(root.join("cache")),
        data: Some(root.join("data")),
        ..Sources::default()
    };
    // Nothing is kept before KOReader's data, here none, has been taken over.
    let import = reading_data::import::Import {
        koreader: root.join("koreader"),
        books: root.clone(),
        data: root.join("data"),
        settings: None,
    };
    import.run(&mut |_, _| {}).unwrap();
    let mut desk = Desk {
        fonts: Fonts::open(&fonts_folder()).unwrap(),
        covers: CoverCache::empty(),
        facts: TestPageFacts::default(),
        metrics,
        canvas: Canvas::new(1072, 1448),
        shared: Shared::new(sources.clone()),
    };
    for (language, sentence) in [
        ("en", "The keeper counted the ships again. "),
        ("bn", "আর বাতাসে ভেজা মাটির গন্ধ। "),
        ("ur", "ہوا میں گیلی مٹی کی خوشبو تھی۔ "),
    ] {
        check(&mut desk, &sources, &root, language, sentence);
    }
    without_the_menu_marked_text_is_highlighted_at_once(&mut desk, &sources, &root);
    drop(desk);
    the_bars_words_are_whole_on_every_screen();
    one_tap_closes_the_dictionary_and_what_is_under_it();
    fs::remove_dir_all(&root).unwrap();
}

fn check(desk: &mut Desk, sources: &Sources, root: &Path, language: &str, sentence: &str) {
    let path = root.join(format!("{language}.epub"));
    fs::write(&path, book(sentence, language)).unwrap();
    let own = reading_data::RecordFolders::own(&root.join("data"))
        .own_folder(path.to_str().unwrap())
        .unwrap();
    let kept = || fs::read_to_string(own.join("metadata.epub.lua")).unwrap_or_default();
    let mut screen = OpenBook::open(&path, sources, &AppSettings::default(), &desk.metrics)
        .unwrap_or_else(|why| panic!("{why}"));
    let plain = desk.draw(&mut screen);
    let pages = screen.pages();

    // Held, dragged two lines down, lifted.
    let from = word(&screen, 400);
    let to = word(&screen, from.1 + 130);
    assert_eq!(desk.hold(&mut screen, from), Update(Refresh::Partial));
    assert_ne!(desk.draw(&mut screen), plain, "{language}");
    let dragged = desk.with(|_, context| screen.drag(to.0, to.1, context));
    assert_eq!(dragged, Update(Refresh::Partial), "{language}");
    let lifted = desk.with(|_, context| screen.lift(to.0, to.1, context));
    assert_eq!(lifted, Update(Refresh::Partial), "{language}");
    desk.draw(&mut screen);

    // The first choice of the bar marks them.
    let area = screen.page_area();
    let bar = overlay::bar(&desk.metrics, area, &[], false);
    let highlight = (bar.x + bar.w / 8, bar.y + bar.h / 2);
    assert_eq!(desk.tap(&mut screen, highlight), Update(Refresh::Partial));
    // A note is offered, and its cross takes the offer away.
    desk.draw(&mut screen);
    let cross = overlay::offer(&desk.metrics, bar).1;
    assert_eq!(
        desk.tap(&mut screen, (cross.x + 20, cross.y + 20)),
        Update(Refresh::Partial)
    );
    assert!(kept().contains("underscore"), "{language}: {}", kept());
    let marked_at = kept();
    let marked_at = marked_at.split(r#"["pos0"] = ""#).nth(1).unwrap();
    let marked_at = marked_at.split('"').next().unwrap().to_owned();
    let marked = desk.draw(&mut screen);
    assert_eq!(screen.pages(), pages, "laid out again");
    // Only thin lines under the words are new.
    let changed: Vec<usize> = (0..1448)
        .filter(|y| marked[y * 1072..][..1072] != plain[y * 1072..][..1072])
        .collect();
    assert!((8..=16).contains(&changed.len()), "{language}: {changed:?}");

    // Shown again when the book is opened again.
    drop(screen);
    let mut screen = OpenBook::open(&path, sources, &AppSettings::default(), &desk.metrics)
        .unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(desk.draw(&mut screen), marked, "{language}");

    // From the list: to its page, and away.
    // Below the marked lines, which would take the tap themselves.
    desk.tap(&mut screen, (900, 1100));
    assert_eq!(screen.page(), 1);
    let mut list = desk
        .with(|_, context| highlights::open(context))
        .expect("the list");
    let row = (500, desk.metrics.scale(300));
    let mut over = |screen: &mut OpenBook, desk: &mut Desk, at: (i32, i32), held: bool| {
        desk.with(|canvas, context| {
            let mut context = Context {
                fonts: &mut *context.fonts,
                covers: &mut *context.covers,
                facts: context.facts,
                metrics: context.metrics,
                shared: &mut *context.shared,
                book: Some(screen),
            };
            canvas.clear();
            list.draw(canvas, &mut context);
            if held {
                list.hold(at.0, at.1, &mut context)
            } else {
                list.tap(at.0, at.1, &mut context)
            }
        })
    };
    assert_eq!(over(&mut screen, desk, row, false), ScreenRequest::Back);
    assert_eq!(screen.page(), 0, "{language}");
    assert_eq!(desk.draw(&mut screen), marked);

    // Tapped on the page, then removed, which is asked first. In a line that is
    // marked from end to end: `from` may be in the half of a word's last letter
    // where a drag leaves that word out.
    let on = (500, from.1 + 90);
    assert_eq!(desk.tap(&mut screen, on), Update(Refresh::Partial));
    desk.draw(&mut screen);
    let bar = overlay::bar(&desk.metrics, area, &[], true);
    let remove = (bar.x + bar.w / 4, bar.y + bar.h / 4);
    // Not after all: one tap, and nothing lies over the page.
    desk.tap(&mut screen, remove);
    let [cancel, delete] = remove_or_not(desk);
    assert_eq!(desk.tap(&mut screen, cancel), Update(Refresh::Partial));
    assert_eq!(desk.draw(&mut screen), marked, "{language}: cancel");
    // Copy, and a tap beside the bar and the words, leave as much.
    let fourth = (bar.x + bar.w * 5 / 6, bar.y + bar.h * 3 / 4);
    for away in [fourth, (500, area.y + area.h - 20)] {
        desk.tap(&mut screen, on);
        desk.draw(&mut screen);
        desk.tap(&mut screen, away);
        assert_eq!(desk.draw(&mut screen), marked, "{language}: {away:?}");
    }
    desk.tap(&mut screen, on);
    desk.draw(&mut screen);
    desk.tap(&mut screen, remove);
    assert!(kept().contains("underscore"), "not before the answer");
    desk.tap(&mut screen, delete);
    assert!(!kept().contains("underscore"), "{language}: {}", kept());
    assert_eq!(desk.draw(&mut screen), plain, "{language}");

    // The same from the list, after holding its row.
    desk.hold(&mut screen, from);
    desk.with(|_, context| screen.lift(from.0, from.1, context));
    let bar = overlay::bar(&desk.metrics, area, &[], false);
    desk.tap(&mut screen, (bar.x + bar.w / 8, bar.y + bar.h / 2));
    assert!(kept().contains("underscore"), "one word: {}", kept());
    over(&mut screen, desk, row, true);
    let delete = *choices(desk, Question::Held { has_note: false })
        .last()
        .expect("a button");
    over(&mut screen, desk, (delete.x + 20, delete.y + 20), false);
    assert!(!kept().contains("underscore"), "{language}: {}", kept());
    // KOReader's place for it stays empty.
    assert!(!root.join(format!("{language}.sdr")).exists());
    look_at_a_highlight(desk, sources, &path, marked_at);
}

fn without_the_menu_marked_text_is_highlighted_at_once(
    desk: &mut Desk,
    sources: &Sources,
    root: &Path,
) {
    let path = root.join("menu.epub");
    fs::write(&path, book("The keeper counted the ships again. ", "en")).unwrap();
    let mut screen = OpenBook::open(&path, sources, &AppSettings::default(), &desk.metrics)
        .unwrap_or_else(|why| panic!("{why}"));
    let count = |screen: &mut OpenBook| screen.record().expect("a record").annotations().len();
    desk.draw(&mut screen);
    let from = word(&screen, 400);
    let to = word(&screen, from.1 + 130);
    let drag = |desk: &mut Desk, screen: &mut OpenBook, from: (i32, i32), to: (i32, i32)| {
        desk.hold(screen, from);
        desk.with(|_, context| screen.drag(to.0, to.1, context));
        desk.with(|_, context| screen.lift(to.0, to.1, context))
    };
    // With the menu nothing is marked before the choice.
    drag(desk, &mut screen, from, to);
    assert_eq!(count(&mut screen), 0);
    desk.tap(&mut screen, (500, 1300));

    desk.shared.settings.highlight_menu = false;
    assert_eq!(
        drag(desk, &mut screen, from, to),
        Update(Refresh::Partial),
        "marked at once"
    );
    assert_eq!(count(&mut screen), 1);
    let marked = screen.record().expect("a record").annotations().to_vec();
    // The offer of a note goes with its cross.
    desk.draw(&mut screen);
    let bar = overlay::bar(&desk.metrics, screen.page_area(), &[], false);
    let cross = overlay::offer(&desk.metrics, bar).1;
    desk.tap(&mut screen, (cross.x + 20, cross.y + 20));
    let shown = desk.draw(&mut screen);

    // A tap on it opens the bar; its handle moved leaves no second highlight.
    desk.tap(&mut screen, (500, from.1 + 90));
    assert_ne!(desk.draw(&mut screen), shown);
    let ends = &marked[0].id();
    assert_eq!(
        &screen.record().expect("a record").annotations()[0].id(),
        ends
    );
    let last = {
        let document = screen.document().expect("a book");
        let words = document
            .select(screen.page(), from, to, true)
            .expect("words");
        *document
            .boxes(screen.page(), &words.start, &words.end)
            .last()
            .expect("a line")
    };
    let handle = (last.x + last.width, last.y + last.height + 10);
    drag(desk, &mut screen, handle, (handle.0, handle.1 + 130));
    assert_eq!(count(&mut screen), 1, "one more for a moved handle");
    desk.tap(&mut screen, (500, 1300));

    // One word held still opens its meaning, and marks nothing.
    let lower = word(&screen, 900);
    desk.hold(&mut screen, lower);
    desk.with(|_, context| screen.lift(lower.0, lower.1, context));
    assert_eq!(count(&mut screen), 1);
    desk.shared.settings.highlight_menu = true;
}

/// Going to a highlight of a closed book moves the saved place only once a
/// page is turned.
fn look_at_a_highlight(desk: &mut Desk, sources: &Sources, path: &Path, marked_at: String) {
    let open = |desk: &Desk, sources: &Sources| {
        OpenBook::open(path, sources, &AppSettings::default(), &desk.metrics)
            .unwrap_or_else(|why| panic!("{why}"))
    };
    let next = (900, 700);
    let mut screen = open(desk, sources);
    let was = screen.page();
    desk.draw(&mut screen);
    desk.tap(&mut screen, next);
    desk.tap(&mut screen, next);
    let left = screen.page();
    assert_eq!(left, was + 2);
    screen.save_now();
    drop(screen);
    let there = Sources {
        at: Some(marked_at),
        ..sources.clone()
    };
    let mut peek = open(desk, &there);
    assert_eq!(peek.page(), 0);
    desk.draw(&mut peek);
    peek.save_now();
    drop(peek);
    assert_eq!(open(desk, sources).page(), left);
    let mut peek = open(desk, &there);
    desk.draw(&mut peek);
    desk.tap(&mut peek, next);
    peek.save_now();
    drop(peek);
    assert_eq!(open(desk, sources).page(), 1);
}

/// The four words are never cut, and the bar is touched over at least the
/// height it had with icons.
fn the_bars_words_are_whole_on_every_screen() {
    let mut fonts = ui::text::Fonts::open(&fonts_folder()).unwrap();
    for (width, height, dpi) in [
        (1072, 1448, 300),
        (1236, 1648, 300),
        (1264, 1680, 300),
        (1860, 2480, 300),
        (600, 800, 167),
        (758, 1024, 212),
    ] {
        let metrics = ScreenMetrics::compute(ScreenShape {
            width,
            height,
            dpi,
            ..ScreenShape::PW4
        });
        let area = kashkol::canvas::Rect::new(0, 0, width, height - metrics.scale(56));
        let bar = overlay::bar(&metrics, area, &[], false);
        assert!(
            overlay::touch(&metrics, bar).h >= metrics.scale(148),
            "{width}"
        );
        let style = ui::widgets::ScreenSize::new(width, height, dpi)
            .text(overlay::LABEL_PX)
            .bold();
        for (highlighted, note) in [(false, false), (true, false), (true, true)] {
            let bar = overlay::bar(&metrics, area, &[], highlighted);
            for (choice, label, cell) in overlay::cells(bar, highlighted, note) {
                let room = cell.w - metrics.scale(8);
                let wide = fonts.single(label, style).width;
                assert!(wide <= room as f32, "{label} at {width}: {wide} in {room}");
                let middle = (cell.x + cell.w / 2, cell.y + cell.h / 2);
                assert_eq!(
                    overlay::choice(bar, highlighted, middle.0, middle.1),
                    choice
                );
            }
        }
    }
}

/// Feeds the app one event after each wait and keeps what it showed.
struct Shown {
    shown: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}

impl Device for Shown {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> std::io::Result<()> {
        self.shown.lock().unwrap().push(canvas.pixels.clone());
        Ok(())
    }

    fn grab(&mut self, _: bool) -> std::io::Result<()> {
        Ok(())
    }
}

/// The screens shown at the start, then for each of the gestures.
fn driven(app: &mut App, gestures: Vec<Gesture>) -> Vec<Vec<Vec<u8>>> {
    let shown = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (sender, events) = std::sync::mpsc::channel();
    let seen = shown.clone();
    let player = std::thread::spawn(move || {
        let pause = std::time::Duration::from_millis(900);
        let mut steps = Vec::new();
        std::thread::sleep(pause);
        steps.push(seen.lock().unwrap().clone());
        for gesture in gestures {
            let before = seen.lock().unwrap().len();
            sender.send(Event::Touch(gesture)).unwrap();
            std::thread::sleep(pause);
            steps.push(seen.lock().unwrap()[before..].to_vec());
        }
        sender.send(Event::Quit).unwrap();
        steps
    });
    let mut device = Shown { shown };
    app.run(
        &mut device,
        &events,
        Limits::default(),
        std::time::Instant::now(),
        None,
    )
    .unwrap();
    player.join().unwrap()
}

/// One tap on the card's cross, or outside the card, and one refresh: the
/// page is as it was before the word was held.
fn one_tap_closes_the_dictionary_and_what_is_under_it() {
    let root = std::env::temp_dir().join(format!("kashkol-close-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let path = root.join("en.epub");
    fs::write(&path, book("The keeper counted the ships again. ", "en")).unwrap();
    let sources = Sources {
        fonts: fonts_folder(),
        cache: Some(root.join("cache")),
        data: Some(root.join("data")),
        ..Sources::default()
    };
    // The cross of the card, a place above the card, and the page's margin.
    let (cross, above) = ((1016, 0), (536, 200));
    for (what, close) in [("cross", cross), ("outside", above)] {
        let mut app = App::new(
            Fonts::open(&fonts_folder()).unwrap(),
            CoverCache::empty(),
            TestPageFacts::default(),
            Log::default(),
            metrics,
        );
        app.shared.sources = sources.clone();
        app.shared.workers = Some(Workers::new(Config {
            dictionaries: root.join("dict"),
            statistics: root.join(format!("{what}.sqlite3")),
            statistics_settings: Default::default(),
            data: root.join("data"),
            app_version: "0".into(),
            subject_overrides: Vec::new(),
            covers: std::sync::Arc::new(|_, _, _, _| {}),
            wake: std::sync::Arc::new(|| {}),
        }));
        let screen = OpenBook::open(&path, &sources, &app.shared.settings, &metrics)
            .unwrap_or_else(|why| panic!("{why}"));
        let at = word(&screen, 400);
        // The height of the card.
        let card_top = 1448 - 751;
        app.start_with(Box::new(screen));
        let close = match what {
            "cross" => (close.0, card_top + 60),
            _ => close,
        };
        let hold = Gesture::Hold { x: at.0, y: at.1 };
        let tap = Gesture::Tap {
            x: close.0,
            y: close.1,
        };
        let steps = driven(&mut app, vec![hold, tap]);
        assert_eq!(steps[2].len(), 1, "{what}: refreshes");
        // Clear of the clock under the page: nothing of the selection, its
        // bar or the card is left.
        let page = 0..1380 * 1072;
        let opened = steps[0].last().expect("the page");
        let card = steps[1].last().expect("the card");
        assert!(
            card[page.clone()] != opened[page.clone()],
            "{what}: no card"
        );
        assert!(steps[2][0][page.clone()] == opened[page], "{what}");
    }
    fs::remove_dir_all(&root).unwrap();
}

/// Held on the outer half of a word's first or last letter, which in Urdu is at
/// the other side, and dragged away: the word stays.
#[test]
fn a_drag_keeps_the_word_it_started_on() {
    let root = std::env::temp_dir().join(format!("kashkol-drag-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let sources = Sources {
        data: Some(root.join("data")),
        fonts: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts"),
        ..Sources::default()
    };
    for (language, sentence, rtl) in [
        ("en", "The keeper counted the ships again. ", false),
        ("bn", "আর বাতাসে ভেজা মাটির গন্ধ। ", false),
        ("ur", "ہوا میں گیلی مٹی کی خوشبو تھی۔ ", true),
    ] {
        let path = root.join(format!("{language}.epub"));
        fs::write(&path, book(sentence, language)).unwrap();
        let screen = OpenBook::open(&path, &sources, &AppSettings::default(), &metrics)
            .unwrap_or_else(|why| panic!("{why}"));
        let at = word(&screen, 600);
        let document = screen.document().expect("a book");
        let select = |from, to| {
            document
                .select(screen.page(), from, to, true)
                .expect("words")
        };
        let held = select(at, at);
        let area = document.boxes(screen.page(), &held.start, &held.end)[0];
        let y = area.y + area.height / 2;
        let (left, right) = (area.x + 2, area.x + area.width - 3);
        let (first, last) = if rtl { (right, left) } else { (left, right) };
        // Down to a later line, and up to an earlier one.
        let on = select((last, y), (500, y + 200));
        assert_eq!(on.start, held.start, "{language}: {}", on.text);
        let back = select((first, y), (500, y - 200));
        assert_eq!(back.end, held.end, "{language}: {}", back.text);
    }
    fs::remove_dir_all(&root).unwrap();
}
