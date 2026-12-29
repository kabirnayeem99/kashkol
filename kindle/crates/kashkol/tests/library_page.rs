//! The settings' Library page on made-up books: an update finds a new book,
//! a rebuild asks first, and leaving the page stops a check.

mod common;

use std::fs;
use std::path::PathBuf;

use common::fonts_folder;
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::{Context, Screen, ScreenRequest, Shared, Sources, TestPageFacts, settings};
use kashkol::text::Fonts;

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

    fn draw(&mut self, screen: &mut dyn Screen) {
        self.with(|canvas, context| {
            canvas.clear();
            screen.draw(canvas, context);
        });
    }

    fn tap(&mut self, screen: &mut dyn Screen, x: i32, y: i32) -> ScreenRequest {
        let request = self.with(|_, context| screen.tap(x, y, context));
        self.draw(screen);
        request
    }

    /// Waits for the running check, as its message would tell the screen.
    fn finish(&mut self, screen: &mut dyn Screen) {
        for _ in 0..500 {
            if self.covers.library.control().is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.with(|_, context| screen.event(&kashkol::library::LibraryScanned, context));
        }
        panic!("the check never ends");
    }
}

#[test]
fn library_page() {
    let root = std::env::temp_dir().join(format!("kashkol-library-page-{}", std::process::id()));
    let books: PathBuf = root.join("books");
    fs::create_dir_all(&books).unwrap();
    for name in ["Tides - A. Writer.epub", "Harbour - A. Writer.epub"] {
        fs::write(books.join(name), b"made up").unwrap();
    }
    let sources = Sources {
        at: None,
        fonts: fonts_folder(),
        cache: Some(root.join("cache")),
        data: Some(root.join("data")),
        settings: Some(root.join("settings.lua")),
        preparer: None,
    };
    let shape = ScreenShape {
        width: 1072,
        height: 1448,
        dpi: 300,
        rotation: 0,
    };
    let mut desk = Desk {
        fonts: Fonts::open(&fonts_folder()).unwrap(),
        covers: CoverCache::open(&books, Some(root.join("cache"))),
        facts: TestPageFacts::default(),
        metrics: ScreenMetrics::load(None, shape).0,
        canvas: Canvas::new(1072, 1448),
        shared: Shared::new(sources),
    };
    let count = |desk: &Desk| desk.covers.library.catalogue.books.len();
    assert_eq!(count(&desk), 2);

    let mut screen = desk.with(|_, context| settings::open(context)).unwrap();
    desk.draw(screen.as_mut());
    // The row of the settings that leads here.
    desk.tap(screen.as_mut(), 500, 465);
    let (update, rebuild) = (357, 500);

    fs::write(books.join("Lamp - A. Writer.epub"), b"made up").unwrap();
    desk.tap(screen.as_mut(), 500, update);
    desk.finish(screen.as_mut());
    assert_eq!(count(&desk), 3);
    desk.draw(screen.as_mut());

    // A rebuild asks first; saying no does nothing.
    let (cancel, yes) = (805, 920);
    desk.tap(screen.as_mut(), 500, rebuild);
    assert!(desk.covers.library.control().is_none());
    desk.tap(screen.as_mut(), 536, cancel);
    assert!(desk.covers.library.control().is_none());
    // Saying yes reads every book again.
    desk.tap(screen.as_mut(), 500, rebuild);
    desk.tap(screen.as_mut(), 536, yes);
    assert!(desk.covers.library.control().is_some());
    desk.finish(screen.as_mut());
    assert_eq!(count(&desk), 3);

    // Back from the page stops the check it started.
    desk.draw(screen.as_mut());
    desk.tap(screen.as_mut(), 500, update);
    assert!(desk.covers.library.control().is_some());
    desk.tap(screen.as_mut(), 60, 135);
    assert!(desk.covers.library.control().is_none());
    fs::remove_dir_all(&root).unwrap();
}
