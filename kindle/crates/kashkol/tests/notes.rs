//! A note on a highlight, typed, kept, changed and removed. The engine is one
//! for the process, so everything is in one test.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{fonts_folder, zip};
use kashkol::canvas::{Canvas, Rect};
use kashkol::layout::{Key, Layout};
use kashkol::library::Library;
use kashkol::screens::reading::Reading;
use kashkol::screens::words::overlay;
use kashkol::screens::{Book, Context, Outcome, Refresh, Screen, Shared, Sources, Stats};
use kashkol::text::Fonts;
use reading_data::AppSettings;

fn book() -> Vec<u8> {
    let text = "<p>The keeper counted the ships again. Then once more.</p>".repeat(60);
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

struct Desk {
    fonts: Fonts,
    library: Library,
    stats: Stats,
    layout: Layout,
    canvas: Canvas,
    shared: Shared,
    root: PathBuf,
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

    /// As a screen over the open book is run.
    fn over<T>(&mut self, book: &mut Reading, f: impl FnOnce(&mut Canvas, &mut Context) -> T) -> T {
        let mut context = Context {
            fonts: &mut self.fonts,
            library: &mut self.library,
            stats: &self.stats,
            layout: self.layout,
            shared: &mut self.shared,
            book: Some(book),
        };
        f(&mut self.canvas, &mut context)
    }

    fn open(&mut self) -> Reading {
        let path = self.root.join("made.epub");
        if !path.exists() {
            fs::write(&path, book()).unwrap();
        }
        let sources = self.shared.sources.clone();
        let screen = Reading::open(&path, &sources, &self.shared.settings, &self.layout);
        screen.unwrap_or_else(|why| panic!("{why}"))
    }

    fn page(&mut self, screen: &mut Reading) -> Vec<u8> {
        self.with(|canvas, context| {
            canvas.clear();
            screen.draw(canvas, context);
        });
        self.canvas.pixels.clone()
    }

    fn tap(&mut self, screen: &mut Reading, at: (i32, i32)) -> Outcome {
        let outcome = self.with(|_, context| screen.tap(at.0, at.1, context));
        self.page(screen);
        outcome
    }

    /// The editor a touch opened.
    fn editor(&mut self, book: &mut Reading, outcome: Outcome) -> Box<dyn Screen> {
        let Outcome::Push(mut editor) = outcome else {
            panic!("no editor: {outcome:?}");
        };
        self.over(book, |canvas, context| {
            canvas.clear();
            editor.draw(canvas, context);
        });
        editor
    }

    /// Taps in the editor, one after the other; what the last led to.
    fn type_on(
        &mut self,
        book: &mut Reading,
        editor: &mut Box<dyn Screen>,
        taps: &[(i32, i32)],
    ) -> Outcome {
        let mut last = Outcome::Nothing;
        for &(x, y) in taps {
            last = self.over(book, |canvas, context| {
                let outcome = editor.tap(x, y, context);
                match outcome {
                    Outcome::Update(_) => drop(editor.update(canvas, context)),
                    Outcome::Redraw(_) => editor.draw(canvas, context),
                    _ => {}
                }
                outcome
            });
        }
        last
    }

    /// The finger rests.
    fn rest(&mut self, book: &mut Reading, editor: &mut Box<dyn Screen>) {
        assert!(editor.resting().is_some());
        self.over(book, |canvas, context| editor.rested(canvas, context));
        assert!(editor.resting().is_none());
    }

    fn drafts(&self) -> Vec<String> {
        let folder = self.root.join("data/drafts");
        let files = fs::read_dir(folder).into_iter().flatten();
        files
            .map(|f| fs::read_to_string(f.unwrap().path()).unwrap())
            .collect()
    }

    fn kept(&self) -> String {
        let path = self.root.join("made.epub");
        let own = reading_data::Locations::own(&self.root.join("data"))
            .own_folder(path.to_str().unwrap())
            .unwrap();
        fs::read_to_string(own.join("metadata.epub.lua")).unwrap_or_default()
    }
}

// The keys of the English keyboard, and the buttons over the box.
const Q: (i32, i32) = (63, 1033);
const A: (i32, i32) = (115, 1147);
const BACKSPACE: (i32, i32) = (955, 1261);
const NEW_LINE: (i32, i32) = (954, 1375);
const CANCEL: (i32, i32) = (170, 145);
const SAVE: (i32, i32) = (902, 145);

/// Whether something is drawn in the right margin.
fn marked(page: &[u8]) -> bool {
    (0..1300).any(|y| {
        page[y * 1072 + 1010..y * 1072 + 1072]
            .iter()
            .any(|&p| p < 128)
    })
}

#[test]
fn a_note_is_typed_kept_changed_and_removed() {
    let root = std::env::temp_dir().join(format!("kashkol-notes-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    reading_data::import::Import {
        koreader: root.join("koreader"),
        books: root.clone(),
        data: root.join("data"),
        settings: None,
    }
    .run(&mut |_, _| {})
    .unwrap();
    let layout = Layout::compute(Key::PW4);
    let sources = Sources {
        fonts: fonts_folder(),
        cache: Some(root.join("cache")),
        data: Some(root.join("data")),
        ..Sources::default()
    };
    let mut desk = Desk {
        fonts: Fonts::open(&fonts_folder()).unwrap(),
        library: Library::empty(),
        stats: Stats::default(),
        layout,
        canvas: Canvas::new(1072, 1448),
        shared: Shared::new(sources),
        root: root.clone(),
    };
    desk.shared.settings = AppSettings::default();
    let mut screen = desk.open();
    let plain = desk.page(&mut screen);
    assert!(!marked(&plain));

    // A word is held and highlighted, and the offered note taken.
    let word = (300..900)
        .step_by(20)
        .flat_map(|x| (400..520).step_by(10).map(move |y| (x, y)))
        .find(|&at| {
            let document = screen.document().unwrap();
            document.select(0, at, at, true).is_some_and(|s| {
                let boxes = document.boxes(0, &s.start, &s.end);
                boxes.iter().any(|b| {
                    (b.x..b.x + b.width).contains(&at.0) && (b.y..b.y + b.height).contains(&at.1)
                })
            })
        })
        .unwrap();
    desk.with(|_, context| screen.hold(word.0, word.1, context));
    desk.with(|_, context| screen.lift(word.0, word.1, context));
    let area: Rect = screen.page_area();
    let bar = overlay::bar(&desk.layout, area, &[], false);
    desk.tap(&mut screen, (bar.x + bar.w / 8, bar.y + bar.h / 2));
    let chip = overlay::offer(&desk.layout, bar).0;
    let outcome = desk.tap(&mut screen, (chip.x + 40, chip.y + 40));
    let mut editor = desk.editor(&mut screen, outcome);

    // Two lines, kept in a file while unsaved.
    desk.type_on(&mut screen, &mut editor, &[Q, Q, NEW_LINE, A]);
    desk.rest(&mut screen, &mut editor);
    assert_eq!(desk.drafts(), ["qq\na"]);
    assert!(!desk.kept().contains(r#"["note"]"#));

    // As after a crash: the words are there again.
    drop(editor);
    drop(screen);
    let mut screen = desk.open();
    desk.page(&mut screen);
    let list = |highlighted| {
        let bar = overlay::bar(&Layout::compute(Key::PW4), area, &[], highlighted);
        (bar.x + bar.w * 3 / 4, bar.y + bar.h / 4)
    };
    assert_eq!(
        desk.tap(&mut screen, word),
        Outcome::Update(Refresh::Partial)
    );
    let outcome = desk.tap(&mut screen, list(true));
    let mut editor = desk.editor(&mut screen, outcome);
    let saved = desk.type_on(&mut screen, &mut editor, &[SAVE]);
    assert_eq!(saved, Outcome::Back);
    editor.pause();
    assert!(desk.drafts().is_empty(), "{:?}", desk.drafts());
    assert!(
        desk.kept().contains(r#"["note"] = "qq\"#),
        "{}",
        desk.kept()
    );
    assert!(screen.take_changed(), "the selection goes with the editor");
    let noted = desk.page(&mut screen);
    assert!(marked(&noted), "a mark in the margin");

    // Changed, then cancelled: asked once, and the note stays.
    let kept = desk.kept();
    desk.tap(&mut screen, word);
    let outcome = desk.tap(&mut screen, list(true));
    let mut editor = desk.editor(&mut screen, outcome);
    let asked = desk.type_on(&mut screen, &mut editor, &[BACKSPACE, CANCEL]);
    assert_eq!(asked, Outcome::Redraw(Refresh::Partial));
    let delete = overlay::delete_button(&desk.layout, Rect::new(0, 0, 1072, 1448));
    let discard = (delete.x + 20, delete.y + 20);
    let gone = desk.type_on(&mut screen, &mut editor, &[discard]);
    assert_eq!(gone, Outcome::Back);
    assert_eq!(desk.kept(), kept);
    screen.take_changed();

    // Unchanged, one tap leaves.
    desk.page(&mut screen);
    desk.tap(&mut screen, word);
    let outcome = desk.tap(&mut screen, list(true));
    let mut editor = desk.editor(&mut screen, outcome);
    assert_eq!(
        desk.type_on(&mut screen, &mut editor, &[CANCEL]),
        Outcome::Back
    );
    screen.take_changed();

    // Emptied, the note goes and the highlight stays.
    desk.page(&mut screen);
    desk.tap(&mut screen, word);
    let outcome = desk.tap(&mut screen, list(true));
    let mut editor = desk.editor(&mut screen, outcome);
    let taps = [BACKSPACE, BACKSPACE, BACKSPACE, BACKSPACE, SAVE];
    assert_eq!(desk.type_on(&mut screen, &mut editor, &taps), Outcome::Back);
    screen.take_changed();
    assert!(!desk.kept().contains(r#"["note"]"#), "{}", desk.kept());
    assert!(desk.kept().contains("underscore"), "{}", desk.kept());
    assert!(!marked(&desk.page(&mut screen)));

    // Unsaved words go with their highlight.
    desk.tap(&mut screen, word);
    let outcome = desk.tap(&mut screen, list(true));
    let mut editor = desk.editor(&mut screen, outcome);
    desk.type_on(&mut screen, &mut editor, &[Q]);
    desk.rest(&mut screen, &mut editor);
    assert_eq!(desk.drafts(), ["q"]);
    drop(editor);
    desk.page(&mut screen);
    desk.tap(&mut screen, word);
    let bar = overlay::bar(&desk.layout, area, &[], true);
    desk.tap(&mut screen, (bar.x + bar.w / 4, bar.y + bar.h / 4));
    let delete = overlay::delete_button(&desk.layout, area);
    desk.tap(&mut screen, (delete.x + 20, delete.y + 20));
    assert!(!desk.kept().contains("underscore"), "{}", desk.kept());
    assert!(desk.drafts().is_empty(), "{:?}", desk.drafts());
    drop(screen);
    fs::remove_dir_all(Path::new(&root)).unwrap();
}
