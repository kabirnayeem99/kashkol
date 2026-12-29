//! The cover on the screen shown while a book opens. `KASHKOL_SHOTS=DIR`
//! keeps a picture of each step.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use common::{fonts_folder, zip};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::{CachedCover, CoverCache};
use kashkol::device::events::Event;
use kashkol::device::events::Post;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::{Context, Screen, ScreenRequest, Shared, Sources, TestPageFacts, opening};
use kashkol::text::Fonts;

/// A made-up book; `cover` is the file of its cover picture, if it has one.
fn book(cover: Option<&[u8]>) -> Vec<u8> {
    let manifest = if cover.is_some() {
        r#"<item id="c" href="c.png" media-type="image/png" properties="cover-image"/>"#
    } else {
        ""
    };
    let meta = if cover.is_some() {
        r#"<meta name="cover" content="c"/>"#
    } else {
        ""
    };
    let opf = format!(
        r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>en</dc:language>{meta}</metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/>{manifest}</manifest><spine><itemref idref="a"/></spine></package>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let page = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>1</title></head><body><p>Words.</p></body></html>"#;
    let mut files = vec![
        ("mimetype", b"application/epub+zip".as_slice()),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", page.as_bytes()),
    ];
    if let Some(cover) = cover {
        files.push(("c.png", cover));
    }
    zip(&files)
}

/// Black above, white below.
fn picture(root: &Path) -> Vec<u8> {
    let mut canvas = Canvas::new(400, 600);
    canvas.pixels[..400 * 300].fill(0);
    let file = root.join("picture.png");
    kashkol::device::desktop::write_png(&file, &canvas).unwrap();
    fs::read(file).unwrap()
}

#[test]
fn the_opening_screen_has_the_books_own_cover_or_says_it_has_none() {
    let root = std::env::temp_dir().join(format!("kashkol-covers-{}", std::process::id()));
    let books = root.join("books");
    fs::create_dir_all(&books).unwrap();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let (width, height) = metrics.grid_cover();
    let size = (width as usize, height as usize);
    let good = picture(&root);
    for (name, cover, has) in [
        ("own", Some(good.as_slice()), true),
        ("none", None, false),
        ("damaged", Some(b"not a picture".as_slice()), false),
    ] {
        let path: PathBuf = books.join(format!("{name}.epub"));
        fs::write(&path, book(cover)).unwrap();
        let cache = root.join(format!("cache-{name}"));
        // Right after a start, nothing drawn yet: the list is not even read.
        let mut covers = CoverCache::open(&root.join("no-books"), Some(cache.clone()));
        assert_eq!(
            covers.cached_cover(&path, &metrics, size),
            CachedCover::Unknown
        );
        let (sender, events) = mpsc::channel();
        let mut shared = Shared::new(Sources {
            fonts: fonts_folder(),
            cache: Some(cache.clone()),
            ..Sources::default()
        });
        shared.post = Post::new(sender);
        let mut fonts = Fonts::open(&fonts_folder()).unwrap();
        let facts = TestPageFacts::default();
        let mut canvas = Canvas::new(1072, 1448);
        let mut context = Context {
            fonts: &mut fonts,
            covers: &mut covers,
            facts: &facts,
            metrics,
            shared: &mut shared,
            book: None,
        };
        // Where the cover goes, its middle and a row in its lower half.
        let at = |y: usize| canvas_row(&metrics, y) * 1072 + 1072 / 2;
        let shot = |canvas: &Canvas, step: &str| {
            if let Some(folder) = std::env::var_os("KASHKOL_SHOTS") {
                let file = PathBuf::from(folder).join(format!("opening-{name}-{step}.png"));
                kashkol::device::desktop::write_png(&file, canvas).unwrap();
            }
        };

        let mut screen = opening::start(
            path.clone(),
            "Made up".into(),
            context.shared.sources.clone(),
            context.shared.settings.clone(),
            metrics,
            Post::default(),
        );
        screen.find_cover(&path, String::new(), &mut context);
        screen.draw(&mut canvas, &mut context);
        shot(&canvas, "first");
        // The title and no cover yet: no frame where one would be.
        let edge = canvas_row(&metrics, 0) * 1072 + (1072 - size.0) / 2;
        assert_eq!(canvas.pixels[edge], 255, "{name}");

        let request = loop {
            let Ok(Event::Message(message)) = events.recv_timeout(Duration::from_secs(20)) else {
                panic!("{name}: the cover never came");
            };
            let request = screen.event(message.0.as_ref(), &mut context);
            if request != ScreenRequest::Nothing {
                break request;
            }
        };
        assert!(matches!(request, ScreenRequest::Redraw(_)), "{name}");
        canvas.clear();
        screen.draw(&mut canvas, &mut context);
        shot(&canvas, "then");
        if has {
            assert!(canvas.pixels[at(size.1 / 4)] < 64, "{name}");
            assert!(canvas.pixels[at(size.1 * 3 / 4)] > 192, "{name}");
        }
        // Kept for the next time.
        let kept = context.covers.cached_cover(&path, &metrics, size);
        match (has, &kept) {
            (true, CachedCover::Cover(_)) | (false, CachedCover::NoCover) => {}
            _ => panic!("{name}: {kept:?}"),
        }
        // And then there at once.
        let mut again = opening::start(
            path.clone(),
            "Made up".into(),
            context.shared.sources.clone(),
            context.shared.settings.clone(),
            metrics,
            Post::default(),
        );
        again.find_cover(&path, String::new(), &mut context);
        canvas.clear();
        again.draw(&mut canvas, &mut context);
        assert_ne!(canvas.pixels[edge], 255, "{name}");
        drop(again.wait(Duration::from_secs(20)));
        drop(screen.wait(Duration::from_secs(20)));
    }
    fs::remove_dir_all(root).unwrap();
}

/// The screen row `y` rows into the cover on the opening screen.
fn canvas_row(metrics: &ScreenMetrics, y: usize) -> usize {
    ((metrics.screen.height - metrics.grid_cover().1) * 2 / 5) as usize + y
}
