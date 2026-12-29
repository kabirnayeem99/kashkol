//! What arrives while the Kindle is asleep: a book that finishes opening, and
//! the book list.
//!
//! The engine is one for the process, and only one test here opens a book.

mod common;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::{fonts_folder, zip};
use kashkol::app::{App, Ended, Limits};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::events::{Message, Post};
use kashkol::device::hardware::Tools;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::loading::Loading;
use kashkol::log::Log;
use kashkol::screens::reading::OpenBook;
use kashkol::screens::{Context, Screen, ScreenRequest, Sources, TestPageFacts};
use kashkol::text::Fonts;

fn app() -> App {
    App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    )
}

fn book() -> Vec<u8> {
    let text = "<p>The keeper counted the ships again and wrote each one down.</p>".repeat(200);
    let page = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>1</title></head><body>{text}</body></html>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let opf = r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", page.as_bytes()),
    ])
}

/// Stands for the screen shown while a book opens: the book takes its place
/// when the result arrives.
struct Opening(Option<OpenBook>);

impl Screen for Opening {
    fn draw(&mut self, _: &mut Canvas, _: &mut Context) {}

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    fn event(&mut self, _: &dyn std::any::Any, _: &mut Context) -> ScreenRequest {
        self.0.take().map_or(ScreenRequest::Nothing, |book| {
            ScreenRequest::Replace(Box::new(book))
        })
    }
}

/// After waking, two taps at once, as of a reader who does not wait.
struct Reader {
    sender: mpsc::Sender<Event>,
    step: u32,
    woken: bool,
    last: Vec<u8>,
}

/// The darkest grey where the close button's cross crosses.
fn cross(picture: &[u8]) -> u8 {
    picture[24 * 1072 + 24]
}

impl Device for Reader {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> io::Result<()> {
        self.last.clone_from(&canvas.pixels);
        Ok(())
    }

    fn show_area(
        &mut self,
        canvas: &Canvas,
        _: kashkol::canvas::Rect,
        _: Refresh,
    ) -> io::Result<()> {
        self.show(canvas, Refresh::Partial)
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn sleeping(&mut self, on: bool) {
        self.woken |= !on;
    }

    fn idle(&mut self) {
        // Also told of before going to sleep.
        if !self.woken {
            return;
        }
        let tap = |x, y| Event::Touch(Gesture::Tap { x, y });
        let events = match self.step {
            0 => {
                assert_eq!(cross(&self.last), kashkol::canvas::DARK, "the book");
                // A page on, then the close button.
                vec![tap(900, 700), tap(150, 150)]
            }
            _ => vec![Event::Quit],
        };
        self.step += 1;
        for event in events {
            let _ = self.sender.send(event);
        }
    }
}

#[test]
fn a_book_opened_during_sleep_takes_every_touch_after_waking() {
    let root = std::env::temp_dir().join(format!("kashkol-asleep-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("made.epub");
    fs::write(&path, book()).unwrap();
    let mut app = app();
    app.shared.sources = Sources {
        fonts: fonts_folder(),
        ..Sources::default()
    };
    app.shared.settings.show_close_button = true;
    let opened = OpenBook::open(
        &path,
        &app.shared.sources,
        &app.shared.settings,
        &app.metrics,
    )
    .unwrap_or_else(|why| panic!("{why}"));
    app.start_with(Box::new(Opening(Some(opened))));
    let (sender, events) = mpsc::channel();
    let message = Event::Message(Message(Box::new(())));
    for event in [Event::Sleep, message, Event::Wake] {
        sender.send(event).unwrap();
    }
    let mut reader = Reader {
        sender,
        step: 0,
        woken: false,
        last: Vec::new(),
    };
    let ended = app
        .run(
            &mut reader,
            &events,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
    assert_eq!(ended, Ended::Quit);
    assert_ne!(
        cross(&reader.last),
        kashkol::canvas::DARK,
        "the book closed"
    );
    fs::remove_dir_all(root).unwrap();
}

/// Takes what is shown and does nothing else.
struct Deaf;

impl Device for Deaf {
    fn show(&mut self, _: &Canvas, _: Refresh) -> io::Result<()> {
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

/// Long enough for a question asked on a thread of its own to be noted.
const ASKED: Duration = Duration::from_millis(500);
/// The most a question that must come is waited for, on a busy computer.
const PATIENCE: Duration = Duration::from_secs(20);

#[test]
fn a_book_list_that_arrives_during_sleep_asks_the_kindle_nothing() {
    let root = std::env::temp_dir().join(format!("kashkol-asleep-list-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let asked = root.join("asked");
    let get = root.join("get");
    let script = format!("#!/bin/sh\necho \"$@\" >>'{}'\n", asked.display());
    fs::write(&get, script).unwrap();
    fs::set_permissions(&get, fs::Permissions::from_mode(0o755)).unwrap();
    let mut app = app();
    app.shared.tools = Some(Tools {
        get,
        set: root.join("set"),
        link: root.join("link"),
        backlight: root.join("brightness"),
        ..Tools::default()
    });
    let (deliver, done) = mpsc::channel();
    app.wait_for_books(Loading::new(done, Arc::new(AtomicUsize::new(0))));
    deliver.send(CoverCache::empty()).unwrap();
    let (sender, events) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let watched = asked.clone();
    let player = std::thread::spawn(move || {
        sender.send(Event::Sleep).unwrap();
        sender.send(Event::Listed).unwrap();
        std::thread::sleep(ASKED);
        let asleep = fs::read_to_string(&watched).unwrap_or_default();
        sender.send(Event::Wake).unwrap();
        let woken = Instant::now();
        while fs::read_to_string(&watched).unwrap_or_default().is_empty()
            && woken.elapsed() < PATIENCE
        {
            std::thread::sleep(ASKED);
        }
        sender.send(Event::Quit).unwrap();
        asleep
    });
    app.run(&mut Deaf, &events, Limits::default(), Instant::now(), None)
        .unwrap();
    assert_eq!(player.join().unwrap(), "", "asked while asleep");
    let awake = fs::read_to_string(&asked).unwrap_or_default();
    assert!(!awake.is_empty(), "asked on waking");
    fs::remove_dir_all(root).unwrap();
}
