//! A book's first opening, on a made-up book: one chapter at once, a second
//! process for the rest, and what happens when that succeeds, fails, is
//! killed or is left behind. The second process is the program itself, or a
//! script that stands in for it.

#![cfg(unix)]

mod common;
#[path = "section/ahead.rs"]
mod laid_out_ahead;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::{sync::Arc, time::Duration};

const WIDTH: usize = 1072;

use common::{fonts_folder, zip};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::device::refresh::Refresh;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::reader::layout_job::Prepared;
use kashkol::reader::reading_time;
use kashkol::screens::Fixed;
use kashkol::screens::reading::OpenBook;
use kashkol::screens::sleep;
use kashkol::screens::{
    Context, LayoutState, Screen, ScreenName, ScreenRequest, Shared, ShownBook, Sources,
    TestPageFacts, registry,
};
use kashkol::statistics;
use kashkol::text::Fonts;
use kashkol_services::{Config, Workers};
use laid_out_ahead::alive;
use reading_data::{RecordFolders, SleepScreen};

fn book(chapters: u32) -> Vec<u8> {
    let chapter = |n: u32| {
        let text = "<p>The keeper counted the ships again. Then once more.</p>".repeat(600);
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{n}</title></head><body><h1>Part {n}</h1>{text}</body></html>"#
        )
    };
    let items: String = (1..=chapters)
        .map(|n| {
            format!(r#"<item id="c{n}" href="c{n}.xhtml" media-type="application/xhtml+xml"/>"#)
        })
        .collect();
    let spine: String = (1..=chapters)
        .map(|n| format!(r#"<itemref idref="c{n}"/>"#))
        .collect();
    let points: String = (1..=chapters)
        .map(|n| {
            format!(
                r#"<navPoint id="p{n}" playOrder="{n}"><navLabel><text>Part {n}</text></navLabel><content src="c{n}.xhtml"/></navPoint>"#
            )
        })
        .collect();
    let ncx = format!(
        r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>{points}</navMap></ncx>"#
    );
    let opf = format!(
        r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>en</dc:language></metadata><manifest><item id="ncx" href="t.ncx" media-type="application/x-dtbncx+xml"/>{items}</manifest><spine toc="ncx">{spine}</spine></package>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let files: Vec<(String, String)> = (1..=chapters)
        .map(|n| (format!("c{n}.xhtml"), chapter(n)))
        .collect();
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("t.ncx", ncx.as_bytes()),
    ];
    entries.extend(files.iter().map(|(n, t)| (n.as_str(), t.as_bytes())));
    zip(&entries)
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

    /// As a screen over the open book is run.
    fn over<T>(
        &mut self,
        book: &mut OpenBook,
        f: impl FnOnce(&mut Canvas, &mut Context) -> T,
    ) -> T {
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: self.metrics,
            shared: &mut self.shared,
            book: Some(book),
        };
        f(&mut self.canvas, &mut context)
    }

    /// A book of its own, so that no layout of it is saved yet.
    fn open(&mut self, name: &str, program: &Path) -> (PathBuf, OpenBook) {
        let path = self.root.join(format!("{name}.epub"));
        if !path.exists() {
            fs::write(&path, book(3)).unwrap();
        }
        self.shared.sources.preparer = Some(program.to_owned());
        let sources = self.shared.sources.clone();
        let screen = OpenBook::open(&path, &sources, &self.shared.settings, &self.metrics);
        let mut screen = screen.unwrap_or_else(|why| panic!("{why}"));
        self.draw(&mut screen);
        (path, screen)
    }

    fn draw(&mut self, screen: &mut OpenBook) {
        self.with(|canvas, context| {
            canvas.clear();
            screen.draw(canvas, context);
        });
    }

    /// The idle work, to its end; the parts of the screen it changed.
    fn work(&mut self, screen: &mut OpenBook) -> usize {
        let mut changed = 0;
        for _ in 0..10 {
            if !screen.has_idle_work() {
                return changed;
            }
            changed += self
                .with(|canvas, context| screen.do_idle_work(canvas, context))
                .len();
        }
        panic!("the reading screen never rests");
    }

    /// Waits for the second process, then does what follows.
    fn finish(&mut self, screen: &mut OpenBook) -> usize {
        for _ in 0..600 {
            self.with(|_, context| screen.event(&Prepared, context));
            if screen.preparing_process().is_none() {
                // Not opened whole right after a touch.
                std::thread::sleep(Duration::from_millis(1600));
                return self.work(screen);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the second process never ends");
    }

    fn turn(&mut self, screen: &mut OpenBook, x: i32) -> ScreenRequest {
        let request = self.with(|_, context| screen.tap(x, 700, context));
        self.draw(screen);
        request
    }

    /// The folders of second processes that are still there.
    fn left(&self) -> usize {
        fs::read_dir(self.root.join("cache/preparing")).map_or(0, |d| d.count())
    }

    fn read(&self, screen: &mut OpenBook) -> Option<f64> {
        screen.record().unwrap().saved_place().fraction
    }
}

fn place(screen: &OpenBook) -> String {
    screen.document().unwrap().place(screen.page()).unwrap()
}

fn script(root: &Path, name: &str, text: &str) -> PathBuf {
    let path = root.join(name);
    fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn a_first_opening() {
    let root = std::env::temp_dir().join(format!("kashkol-chapter-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let fails = script(&root, "fails", "exit 1");
    let empty = script(&root, "empty", "exit 0");
    let slow = script(&root, "slow", "exec sleep 60");
    let real = PathBuf::from(env!("CARGO_BIN_EXE_kashkol"));
    reading_data::import::Import {
        koreader: root.join("koreader"),
        books: root.clone(),
        data: root.join("data"),
        settings: None,
    }
    .run(&mut |_, _| {})
    .unwrap();
    let shape = ScreenShape {
        width: 1072,
        height: 1448,
        dpi: 300,
        rotation: 0,
    };
    let metrics = ScreenMetrics::load(None, shape).0;
    let shared = Shared::new(Sources {
        at: None,
        fonts: fonts_folder(),
        cache: Some(root.join("cache")),
        data: Some(root.join("data")),
        settings: Some(root.join("settings.lua")),
        preparer: None,
    });
    let mut desk = Desk {
        fonts: Fonts::open(&fonts_folder()).unwrap(),
        covers: CoverCache::empty(),
        facts: TestPageFacts::default(),
        metrics,
        canvas: Canvas::new(1072, 1448),
        shared,
        root: root.clone(),
    };
    what_was_known_is_kept(&mut desk, &real);
    succeeds(&mut desk, &real);
    for (name, program) in [("fails", &fails), ("empty", &empty)] {
        fails_and_offers_the_whole(&mut desk, name, program);
    }
    is_stopped(&mut desk, &slow);
    closed_early(&mut desk, &real);
    cannot_be_opened(&mut desk, &real, &slow);
    let killed = script(&root, "killed", "kill -9 $$");
    is_given_up(&mut desk, &slow, &killed);
    sleeps_over_a_chapter(&mut desk, &slow);
    shows_a_new_look_chapter_first(&mut desk, &real);
    changes_the_look_again(&mut desk, &real, &slow);
    undoes_a_new_look(&mut desk, &real, &slow);
    fails_after_a_new_look(&mut desk, &real, &fails);
    counts_across_a_new_look(&mut desk, &real);
    hides_results_over_a_chapter(&mut desk, &real, &slow);
    laid_out_ahead::is_laid_out_ahead(&mut desk, &real, &slow);
    laid_out_ahead::makes_way_while_laid_out_ahead(&mut desk, &slow, &fails);
    fs::remove_dir_all(&root).unwrap();
}

/// A new look of a whole book is shown from its chapter alone, and the rest
/// is laid out by the second process.
fn shows_a_new_look_chapter_first(desk: &mut Desk, real: &Path) {
    let (_, mut screen) = desk.open("looked", real);
    desk.work(&mut screen);
    desk.finish(&mut screen);
    assert!(screen.document().unwrap().section().is_none());
    desk.turn(&mut screen, 900);
    let at = place(&screen);

    // Contrast only draws anew
    let mut style = screen.style().clone();
    style.gamma = 36;
    assert!(screen.set_style(style.clone()));
    assert_eq!(screen.preparing(), None);

    style.font_size += 4;
    assert!(screen.set_style(style));
    assert_eq!(screen.preparing(), Some(LayoutState::Running));
    let document = screen.document().unwrap();
    assert!(document.section().is_some());
    assert_eq!(document.page_of_place(&at), Some(screen.page()));
    desk.draw(&mut screen);
    desk.work(&mut screen);
    desk.finish(&mut screen);
    let document = screen.document().unwrap();
    assert!(document.section().is_none());
    assert_eq!(document.page_of_place(&at), Some(screen.page()));
    assert_eq!(screen.preparing(), None);
    assert_eq!(desk.left(), 0);
}

/// A book laid out whole before, read with `program` as its second process.
fn whole(desk: &mut Desk, name: &str, real: &Path, program: &Path) -> (PathBuf, OpenBook) {
    let (_, mut screen) = desk.open(name, real);
    desk.work(&mut screen);
    desk.finish(&mut screen);
    drop(screen);
    let (path, screen) = desk.open(name, program);
    assert_eq!(screen.preparing(), None, "{name}");
    (path, screen)
}

fn resize(screen: &mut OpenBook, by: i32) {
    let mut style = screen.style().clone();
    style.font_size = style.font_size.saturating_add_signed(by);
    assert!(screen.set_style(style));
}

/// A second process for the new look, which is running.
fn running(desk: &mut Desk, screen: &mut OpenBook) -> u32 {
    desk.work(screen);
    let process = screen.preparing_process().unwrap();
    assert!(alive(process));
    assert_eq!(desk.left(), 1);
    process
}

/// Another look while the chapter is there, sleep and leaving the book: the
/// process of the look before is gone, and the place stays.
fn changes_the_look_again(desk: &mut Desk, real: &Path, slow: &Path) {
    let (_, mut screen) = whole(desk, "again", real, slow);
    desk.turn(&mut screen, 900);
    let at = place(&screen);
    let shows = |screen: &OpenBook| {
        let document = screen.document().unwrap();
        assert!(document.section().is_some());
        assert_eq!(document.page_of_place(&at), Some(screen.page()));
    };

    resize(&mut screen, 4);
    shows(&screen);
    let first = running(desk, &mut screen);
    resize(&mut screen, 4);
    assert!(!alive(first));
    assert_eq!(desk.left(), 0);
    assert_eq!(screen.preparing(), Some(LayoutState::Running));
    shows(&screen);

    let second = running(desk, &mut screen);
    screen.free_memory();
    assert!(!alive(second));
    assert_eq!(desk.left(), 0);

    let third = running(desk, &mut screen);
    drop(screen);
    assert!(!alive(third));
    assert_eq!(desk.left(), 0);
}

/// The old look again before the new one is laid out: it is still saved, so
/// the whole book comes without a second process.
fn undoes_a_new_look(desk: &mut Desk, real: &Path, slow: &Path) {
    let (_, mut screen) = whole(desk, "undone", real, slow);
    desk.turn(&mut screen, 900);
    let pages = screen.pages();
    resize(&mut screen, 4);
    let process = running(desk, &mut screen);
    // The top of the page in view, which the old look may show a page sooner.
    let at = place(&screen);
    resize(&mut screen, -4);
    assert!(!alive(process));
    desk.finish(&mut screen);
    assert_eq!(screen.preparing(), None);
    assert_eq!(screen.pages(), pages);
    let document = screen.document().unwrap();
    assert!(document.section().is_none());
    assert_eq!(document.page_of_place(&at), Some(screen.page()));
    assert_eq!(desk.left(), 0);
}

/// The second process fails: the chapter stays, and another look tries again.
fn fails_after_a_new_look(desk: &mut Desk, real: &Path, fails: &Path) {
    let (_, mut screen) = whole(desk, "new-fails", real, fails);
    desk.turn(&mut screen, 900);
    let at = place(&screen);
    for by in [4, 2] {
        resize(&mut screen, by);
        assert_eq!(screen.preparing(), Some(LayoutState::Running));
        desk.work(&mut screen);
        desk.finish(&mut screen);
        assert_eq!(screen.preparing(), Some(LayoutState::Failed));
        let document = screen.document().unwrap();
        assert!(document.section().is_some());
        assert_eq!(document.page_of_place(&at), Some(screen.page()));
        assert_eq!(desk.left(), 0);
    }
}

/// What is read while a new look is laid out is kept on disk, also after a
/// first opening has told its own.
fn counts_across_a_new_look(desk: &mut Desk, real: &Path) {
    counts(desk, "relaid");
    let (path, mut screen) = desk.open("relaid", real);
    let seen = |desk: &mut Desk, screen: &mut OpenBook, visible| {
        desk.with(|_, context| screen.set_visible(visible, context));
    };
    let read = |desk: &mut Desk, screen: &mut OpenBook| {
        desk.with(|_, context| screen.set_visible(true, context));
        std::thread::sleep(Duration::from_secs(6));
        desk.turn(screen, 900);
        desk.with(|_, context| screen.set_visible(true, context));
    };
    read(desk, &mut screen);
    desk.work(&mut screen);
    desk.finish(&mut screen);
    seen(desk, &mut screen, true);
    // The look is chosen on a sheet over the page.
    seen(desk, &mut screen, false);
    resize(&mut screen, 4);
    read(desk, &mut screen);
    screen.save_now();
    let file = RecordFolders::own(&desk.root.join("data"))
        .own_folder(path.to_str().unwrap())
        .unwrap()
        .join("chapter-first.log");
    assert!(file.exists());
    desk.work(&mut screen);
    desk.finish(&mut screen);
    seen(desk, &mut screen, true);
    drop(screen);
    let today = today(desk);
    assert!(!file.exists());
    // Six seconds before the change and six after it.
    assert!(today.1 >= 12, "{today:?}");
}

/// The bar of a search's results goes while only a chapter is there.
fn hides_results_over_a_chapter(desk: &mut Desk, real: &Path, slow: &Path) {
    let (_, mut screen) = whole(desk, "found", real, slow);
    let mut search = desk.over(&mut screen, |_, context| {
        registry::open(ScreenName::BookSearch, context).unwrap()
    });
    desk.over(&mut screen, |canvas, context| {
        search.draw(canvas, context);
        // "keep", Enter, and the first result.
        for (x, y) in [(850, 1147), (273, 1033), (273, 1033), (1008, 1033)] {
            search.tap(x, y, context);
        }
        search.tap(954, 1375, context);
        search.draw(canvas, context);
        while search.has_idle_work() {
            search.do_idle_work(canvas, context);
        }
        assert_eq!(search.tap(500, 395, context), ScreenRequest::Back);
    });
    drop(search);
    // The rows of the page under the close cross, where the bar may lie, are the book's.
    let bare = |desk: &mut Desk, screen: &mut OpenBook| {
        desk.draw(screen);
        let mut page = vec![255; WIDTH * 1448];
        let length = WIDTH * screen.page_area().h as usize;
        let document = screen.document().unwrap();
        document
            .draw_into(screen.page(), &mut page[..length])
            .unwrap();
        desk.canvas.pixels[80 * WIDTH..1300 * WIDTH] == page[80 * WIDTH..1300 * WIDTH]
    };
    assert!(!bare(desk, &mut screen), "no bar");
    resize(&mut screen, 4);
    assert!(screen.document().unwrap().section().is_some());
    assert!(bare(desk, &mut screen));
    resize(&mut screen, -4);
    desk.finish(&mut screen);
    assert!(screen.document().unwrap().section().is_none());
    assert!(!bare(desk, &mut screen), "the bar is back");
}

/// While only a chapter is there, the sleep figures lie over its page.
fn sleeps_over_a_chapter(desk: &mut Desk, slow: &Path) {
    counts(desk, "night");
    desk.shared.settings.sleep_screen = SleepScreen::Statistics;
    let (path, mut screen) = desk.open("night", slow);
    // Something read before: with no figures at all there is no box.
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
    let lane = &desk.shared.workers.as_ref().unwrap().statistics;
    reading_time::open(lane, path, Default::default(), 100, 0, now - 300);
    for page in 1..=4 {
        reading_time::turn(lane, page, now - 300 + i64::from(page) * 60);
    }
    reading_time::close(lane, now).wait();
    assert!(screen.document().unwrap().section().is_some());
    desk.turn(&mut screen, 900);
    let before = desk.canvas.pixels.clone();
    assert!(desk.over(&mut screen, sleep::picture));
    let mut page = vec![255; WIDTH * 1448];
    let length = WIDTH * screen.page_area().h as usize;
    let document = screen.document().unwrap();
    document
        .draw_into(screen.page(), &mut page[..length])
        .unwrap();
    let rows = |p: &[u8], from: usize, to: usize| p[from * WIDTH..to * WIDTH].to_vec();
    for (from, to) in [(0, 360), (984, 1300)] {
        assert!(rows(&page, from, to).iter().any(|&p| p < 128), "no text");
        assert!(rows(&desk.canvas.pixels, from, to) == rows(&page, from, to));
    }
    assert!(rows(&desk.canvas.pixels, 360, 984) != rows(&page, 360, 984));
    desk.draw(&mut screen);
    assert!(rows(&desk.canvas.pixels, 0, 1300) == rows(&before, 0, 1300));
    desk.shared.workers = None;
}

/// Statistics of its own for what follows.
fn counts(desk: &mut Desk, name: &str) {
    desk.shared.workers = Some(Workers::new(Config {
        dictionaries: desk.root.join("dict"),
        statistics: desk.root.join(format!("{name}.sqlite3")),
        statistics_settings: Default::default(),
        data: desk.root.join("data"),
        app_version: "0".into(),
        subject_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(|| {}),
    }));
}

/// Pages and seconds of today, after the book is closed; the statistics go.
fn today(desk: &mut Desk) -> (u64, u64) {
    let workers = desk.shared.workers.take().unwrap();
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
    let done = reading_time::close(&workers.statistics, now);
    done.wait().unwrap().unwrap();
    let today = workers
        .statistics
        .run(move |r, _| {
            let today = statistics::overview(&r.statistics, now).unwrap().today;
            r.statistics.release();
            today
        })
        .wait()
        .unwrap();
    assert!(workers.close().is_empty());
    (today.pages, today.seconds)
}

/// Closed while only a chapter is there: what was read is told when the book
/// is opened again, and once only, also if the app died in between.
fn closed_early(desk: &mut Desk, real: &Path) {
    let (path, mut screen) = desk.open("early", real);
    desk.with(|_, context| screen.set_visible(true, context));
    std::thread::sleep(Duration::from_secs(6));
    desk.turn(&mut screen, 900);
    desk.with(|_, context| screen.set_visible(true, context));
    drop(screen);
    let file = RecordFolders::own(&desk.root.join("data"))
        .own_folder(path.to_str().unwrap())
        .unwrap()
        .join("chapter-first.log");
    let kept = fs::read(&file).unwrap();

    let mut told = Vec::new();
    for again in 0..3 {
        if again == 1 {
            // Written to the statistics, but not yet removed.
            fs::write(&file, &kept).unwrap();
        }
        counts(desk, "early");
        let (_, mut screen) = desk.open("early", real);
        desk.work(&mut screen);
        desk.finish(&mut screen);
        desk.with(|_, context| screen.set_visible(true, context));
        drop(screen);
        told.push(today(desk));
        assert!(!file.exists());
    }
    assert_eq!(told[0].0, 1);
    assert!((6..9).contains(&told[0].1), "{told:?}");
    assert_eq!(told, [told[0]; 3]);
}

/// The whole book cannot be opened: the reader stays on the page. No chapter
/// either: the screen gives way.
fn cannot_be_opened(desk: &mut Desk, real: &Path, slow: &Path) {
    let (_, mut screen) = desk.open("whole-fails", real);
    desk.turn(&mut screen, 900);
    desk.turn(&mut screen, 900);
    let kept = (screen.page(), place(&screen));
    desk.work(&mut screen);
    screen.fail_next_whole();
    desk.finish(&mut screen);
    assert_eq!(screen.preparing(), Some(LayoutState::Failed));
    assert_eq!((screen.page(), place(&screen)), kept);

    let (path, mut screen) = desk.open("gone", slow);
    while screen.page() + 1 < screen.pages() {
        desk.turn(&mut screen, 900);
    }
    fs::remove_file(path).unwrap();
    let request = desk.turn(&mut screen, 900);
    assert!(matches!(request, ScreenRequest::Replace(_)), "{request:?}");
}

/// A book whose second process keeps being lost is opened whole.
fn is_given_up(desk: &mut Desk, slow: &Path, killed: &Path) {
    let (_, mut screen) = desk.open("slept", slow);
    for _ in 0..3 {
        assert_eq!(screen.preparing(), Some(LayoutState::Running));
        desk.work(&mut screen);
        assert!(screen.preparing_process().is_some());
        screen.free_memory();
    }
    drop(screen);
    let (_, screen) = desk.open("slept", slow);
    assert_eq!(screen.preparing(), None);

    let (_, mut screen) = desk.open("no-memory", killed);
    desk.work(&mut screen);
    desk.finish(&mut screen);
    drop(screen);
    let (_, screen) = desk.open("no-memory", killed);
    assert_eq!(screen.preparing(), None);
}

/// The chapter's title, the figures shown, the reading time and the saved
/// place, while there is one chapter and after it.
fn what_was_known_is_kept(desk: &mut Desk, real: &Path) {
    counts(desk, "kept");
    desk.shared.fixed = Some(Fixed {
        time: 1_798_833_900,
        battery: Some((80, false)),
    });
    let (_, mut screen) = desk.open("kept", real);
    screen.record().unwrap().set_chapter_title("Saved before");
    let seen = |desk: &mut Desk, screen: &mut OpenBook| {
        desk.with(|_, context| screen.set_visible(true, context));
    };
    // Six seconds on a page are counted; less than five are not.
    let read = |desk: &mut Desk, screen: &mut OpenBook| {
        seen(desk, screen);
        std::thread::sleep(Duration::from_secs(6));
        desk.turn(screen, 900);
        seen(desk, screen);
    };
    read(desk, &mut screen);

    // The line under the page and the toolbar say the same on any page of it.
    let under = |desk: &mut Desk, screen: &mut OpenBook| {
        let line = desk.canvas.pixels[1380 * WIDTH..].to_vec();
        desk.with(|canvas, context| {
            screen.tap(536, 724, context);
            screen.update(canvas, context);
        });
        let bar = desk.canvas.pixels[(1448 - 310) * WIDTH..].to_vec();
        desk.with(|_, context| screen.tap(536, 724, context));
        desk.draw(screen);
        (line, bar)
    };
    let first = under(desk, &mut screen);
    desk.turn(&mut screen, 900);
    seen(desk, &mut screen);
    assert!(under(desk, &mut screen) == first, "a page figure is shown");

    screen.save_now();
    let title = |screen: &mut OpenBook| {
        let table = screen.record().unwrap().table();
        table.str("chapter_title").unwrap_or_default().to_string()
    };
    assert_eq!(title(&mut screen), "Saved before");
    let kept = screen.record().unwrap().saved_place().xpointer;
    assert!(kept.is_some());
    assert_eq!(desk.read(&mut screen), None);

    desk.work(&mut screen);
    desk.finish(&mut screen);
    assert_eq!(screen.preparing(), None);
    assert_eq!(screen.record().unwrap().saved_place().xpointer, kept);
    assert!(desk.read(&mut screen).is_some());
    assert_eq!(title(&mut screen), "Part 1");
    assert!(under(desk, &mut screen) != first, "the figures are back");

    read(desk, &mut screen);
    let today = today(desk);
    // One page read before the change and one across it, none of them twice.
    assert_eq!(today.0, 2);
    assert!((12..30).contains(&today.1), "{}", today.1);
    desk.shared.fixed = None;
}

/// Chapter ends are crossed both ways, and the place stays over the switch.
fn succeeds(desk: &mut Desk, real: &Path) {
    let (path, mut screen) = desk.open("succeeds", real);
    assert_eq!(screen.preparing(), Some(LayoutState::Running));
    let first = screen.pages();
    assert!(first > 1);
    while screen.page() + 1 < screen.pages() {
        desk.turn(&mut screen, 900);
    }
    let end = place(&screen);
    let crossed = desk.turn(&mut screen, 900);
    assert_eq!(
        (screen.page(), crossed),
        (0, ScreenRequest::Redraw(Refresh::Full))
    );
    assert!(
        place(&screen).contains("DocFragment[2]"),
        "{}",
        place(&screen)
    );
    desk.turn(&mut screen, 100);
    assert_eq!(screen.page() + 1, screen.pages());
    assert_eq!(place(&screen), end);
    desk.turn(&mut screen, 900);
    desk.turn(&mut screen, 900);
    let kept = place(&screen);
    assert_eq!(desk.read(&mut screen), None, "no share of one chapter");

    desk.work(&mut screen);
    assert!(screen.preparing_process().is_some());
    let changed = desk.finish(&mut screen);
    assert_eq!(screen.preparing(), None);
    // The line under the page, as the page is the same.
    assert_eq!(changed, 1);
    assert!(screen.pages() > first);
    assert_eq!(
        screen.document().unwrap().page_of_place(&kept),
        Some(screen.page())
    );
    assert!(desk.read(&mut screen).is_some_and(|read| read > 0.3));
    assert_eq!(desk.left(), 0);
    drop(screen);
    // The next time it is whole at once.
    let (_, screen) = desk.open(path.file_stem().unwrap().to_str().unwrap(), real);
    assert_eq!(screen.preparing(), None);
}

fn fails_and_offers_the_whole(desk: &mut Desk, name: &str, program: &Path) {
    let (path, mut screen) = desk.open(name, program);
    desk.work(&mut screen);
    desk.finish(&mut screen);
    assert_eq!(screen.preparing(), Some(LayoutState::Failed), "{name}");
    assert_eq!(desk.left(), 0);
    for wanted in [ScreenName::Contents, ScreenName::BookSearch] {
        let mut offer = desk.over(&mut screen, |_, context| {
            registry::open(wanted, context).unwrap()
        });
        let button = kashkol::screens::busy::close_area(&desk.metrics);
        let (x, y) = (button.x + button.w / 2, button.y + button.h / 2);
        let tapped = desk.with(|canvas, context| {
            canvas.clear();
            offer.draw(canvas, context);
            offer.tap(x, y, context)
        });
        assert_eq!(tapped, ScreenRequest::ReadWhole(path.clone()));
    }
    // Still read a chapter at a time.
    while screen.page() + 1 < screen.pages() {
        desk.turn(&mut screen, 900);
    }
    desk.turn(&mut screen, 900);
    assert_eq!(screen.page(), 0);
}

/// Back, a change of look, sleep and being killed, with one process at most.
fn is_stopped(desk: &mut Desk, slow: &Path) {
    let (_, mut screen) = desk.open("stopped", slow);
    let start = |desk: &mut Desk, screen: &mut OpenBook| {
        desk.work(screen);
        let process = screen.preparing_process().unwrap();
        assert!(alive(process));
        assert_eq!(desk.left(), 1);
        process
    };

    let process = start(desk, &mut screen);
    // While it runs, nothing of the whole book is listed.
    desk.over(&mut screen, |_, context| {
        let mut still = registry::open(ScreenName::Contents, context).unwrap();
        assert_eq!(still.tap(0, 700, context), ScreenRequest::Nothing);
    });
    let mut style = screen.style().clone();
    style.font_size += 4;
    assert!(screen.set_style(style));
    assert!(!alive(process));
    assert_eq!(desk.left(), 0);
    desk.draw(&mut screen);

    let process = start(desk, &mut screen);
    screen.free_memory();
    assert!(!alive(process));
    assert_eq!(desk.left(), 0);

    // Killed from outside, as when memory runs out.
    let process = start(desk, &mut screen);
    let killed = std::process::Command::new("kill")
        .args(["-9", &process.to_string()])
        .status();
    assert!(killed.unwrap().success());
    desk.finish(&mut screen);
    assert_eq!(screen.preparing(), Some(LayoutState::Failed));
    assert_eq!(desk.left(), 0);
    drop(screen);

    // Back closes the book.
    let (_, mut screen) = desk.open("closed", slow);
    let process = start(desk, &mut screen);
    drop(screen);
    assert!(!alive(process));
    assert_eq!(desk.left(), 0);
}
