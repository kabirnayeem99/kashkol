//! The settings' Library page on made-up books: an update finds a new book,
//! a rebuild asks first, and leaving the page stops a check.

mod common;

use std::fs;
use std::path::PathBuf;

use common::fonts_folder;
use kashkol::canvas::Canvas;
use kashkol::layout::{Key, Layout};
use kashkol::library::Library;
use kashkol::screens::{Context, Outcome, Screen, Shared, Sources, Stats, settings};
use kashkol::text::Fonts;

struct Desk {
    fonts: Fonts,
    library: Library,
    stats: Stats,
    layout: Layout,
    canvas: Canvas,
    shared: Shared,
}

impl Desk {
    fn with<T>(&mut self, f: impl FnOnce(&mut Canvas, &mut Context) -> T) -> T {
        let mut context = Context {
            fonts: &mut self.fonts,
            library: &mut self.library,
            stats: &self.stats,
            layout: self.layout,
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

    fn tap(&mut self, screen: &mut dyn Screen, x: i32, y: i32) -> Outcome {
        let outcome = self.with(|_, context| screen.tap(x, y, context));
        self.draw(screen);
        outcome
    }

    /// Waits for the running check, as its message would tell the screen.
    fn finish(&mut self, screen: &mut dyn Screen) {
        for _ in 0..500 {
            if self.library.shelf.control().is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.with(|_, context| screen.event(&kashkol::shelf::Checked, context));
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
    let key = Key {
        width: 1072,
        height: 1448,
        dpi: 300,
        rotation: 0,
    };
    let mut desk = Desk {
        fonts: Fonts::open(&fonts_folder()).unwrap(),
        library: Library::open(&books, Some(root.join("cache"))),
        stats: Stats::default(),
        layout: Layout::load(None, key).0,
        canvas: Canvas::new(1072, 1448),
        shared: Shared::new(sources),
    };
    let count = |desk: &Desk| desk.library.shelf.catalog.books.len();
    assert_eq!(count(&desk), 2);

    let mut screen = desk.with(|_, context| settings::open(context)).unwrap();
    desk.draw(screen.as_mut());
    // The row of the settings that leads here.
    desk.tap(screen.as_mut(), 500, 245);
    let (update, rebuild) = (357, 500);

    fs::write(books.join("Lamp - A. Writer.epub"), b"made up").unwrap();
    desk.tap(screen.as_mut(), 500, update);
    desk.finish(screen.as_mut());
    assert_eq!(count(&desk), 3);
    desk.draw(screen.as_mut());

    // A rebuild asks first; saying no does nothing.
    let (cancel, yes) = (805, 920);
    desk.tap(screen.as_mut(), 500, rebuild);
    assert!(desk.library.shelf.control().is_none());
    desk.tap(screen.as_mut(), 536, cancel);
    assert!(desk.library.shelf.control().is_none());
    // Saying yes reads every book again.
    desk.tap(screen.as_mut(), 500, rebuild);
    desk.tap(screen.as_mut(), 536, yes);
    assert!(desk.library.shelf.control().is_some());
    desk.finish(screen.as_mut());
    assert_eq!(count(&desk), 3);

    // Back from the page stops the check it started.
    desk.draw(screen.as_mut());
    desk.tap(screen.as_mut(), 500, update);
    assert!(desk.library.shelf.control().is_some());
    desk.tap(screen.as_mut(), 60, 135);
    assert!(desk.library.shelf.control().is_none());
    fs::remove_dir_all(&root).unwrap();
}
