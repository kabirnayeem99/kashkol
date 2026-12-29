//! The cross over a page's corner: a tap there closes the book and keeps the
//! place, and with "Show close button" off the corner opens the toolbar.
//!
//! The engine is one for the process, so everything is in one test.

mod common;

use std::fs;
use std::io;
use std::sync::mpsc;
use std::time::Instant;

use common::{fonts_folder, zip};
use kashkol::app::{App, Limits};
use kashkol::canvas::{Canvas, DARK, WHITE};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::library::cover_area;
use kashkol::screens::{Sources, TestPageFacts};
use kashkol::text::Fonts;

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

/// Taps the next place each time the app has nothing left to do, and keeps
/// the picture it is left with.
struct Player {
    sender: mpsc::Sender<Event>,
    taps: std::vec::IntoIter<(i32, i32)>,
    last: Vec<u8>,
    seen: Vec<Vec<u8>>,
}

impl Device for Player {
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
        self.last.clone_from(&canvas.pixels);
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn idle(&mut self) {
        self.seen.push(self.last.clone());
        let event = self
            .taps
            .next()
            .map_or(Event::Quit, |(x, y)| Event::Touch(Gesture::Tap { x, y }));
        let _ = self.sender.send(event);
    }
}

/// Opens the book and taps, returning the picture after each step.
fn read(root: &std::path::Path, button: bool, taps: &[(i32, i32)]) -> Vec<Vec<u8>> {
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let books = root.join("books");
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::open(&books, None),
        TestPageFacts::default(),
        Log::default(),
        metrics,
    );
    app.shared.sources = Sources {
        fonts: fonts_folder(),
        data: Some(root.join("data")),
        ..Sources::default()
    };
    app.shared.settings.show_close_button = button;
    let cover = cover_area(&metrics, 0);
    let mut all = vec![(cover.x + cover.w / 2, cover.y + cover.h / 2)];
    all.extend(taps);
    let (sender, events) = mpsc::channel();
    let mut player = Player {
        sender,
        taps: all.into_iter(),
        last: Vec::new(),
        seen: Vec::new(),
    };
    app.run(
        &mut player,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    player.seen
}

/// The darkest grey where the cross crosses.
fn cross(picture: &[u8]) -> u8 {
    picture[24 * 1072 + 24]
}

#[test]
fn the_corner_closes_the_book() {
    let root = std::env::temp_dir().join(format!("kashkol-cross-{}", std::process::id()));
    fs::create_dir_all(root.join("books")).unwrap();
    let path = root.join("books/made.epub");
    fs::write(&path, book()).unwrap();
    reading_data::import::Import {
        koreader: root.join("koreader"),
        books: root.join("books"),
        data: root.join("data"),
        settings: None,
    }
    .run(&mut |_, _| {})
    .unwrap();
    let record = || {
        let folder = reading_data::RecordFolders::own(&root.join("data"))
            .own_folder(path.to_str().unwrap())
            .unwrap();
        fs::read_to_string(folder.join("metadata.epub.lua")).unwrap_or_default()
    };
    const NEXT: (i32, i32) = (900, 700);
    const CORNER: (i32, i32) = (150, 150);

    // Opened, turned a page, closed: the library again, and the place kept.
    let seen = read(&root, true, &[NEXT, CORNER]);
    let with_cross = seen.get(1).cloned().unwrap_or_default();
    let [library, first, second, after] = &seen[..] else {
        panic!("{} pictures", seen.len());
    };
    assert_eq!((cross(first), cross(second)), (DARK, DARK));
    assert_ne!(first, second);
    assert_ne!(after, second);
    assert_eq!(cross(after), cross(library));
    assert!(record().contains("last_xpointer"), "{}", record());

    // Off: no cross, and the corner opens the toolbar over the page.
    let seen = read(&root, false, &[CORNER]);
    let [library, page, toolbar] = &seen[..] else {
        panic!("{} pictures", seen.len());
    };
    assert_eq!(cross(page), WHITE);
    // The cross stands clear of the words: it is only where the page is white.
    let top = 0..500 * 1072;
    let covered = page[top.clone()].iter().zip(&with_cross[top]);
    assert!(covered.clone().any(|(page, cross)| page != cross));
    assert!(
        covered
            .filter(|(page, cross)| page != cross)
            .all(|(page, _)| *page == WHITE)
    );
    assert_ne!(toolbar, page);
    assert_ne!(toolbar, library);
    // The page is still there between the bars.
    let middle = 500 * 1072..900 * 1072;
    assert_eq!(toolbar[middle.clone()], page[middle]);
    fs::remove_dir_all(root).unwrap();
}
