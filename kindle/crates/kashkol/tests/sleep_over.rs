//! Transparent sleep pictures: the page stays where nothing is drawn. The book
//! and its words are made up.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{fonts_folder, zip};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::device::desktop::write_png;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::picture;
use kashkol::screens::reading::OpenBook;
use kashkol::screens::{Context, Screen, Shared, ShownBook, Sources, TestPageFacts, sleep};
use kashkol::text::Fonts;
use reading_data::SleepScreen;

const WIDTH: usize = 1072;
const SCREEN: usize = WIDTH * 1448;

fn book() -> Vec<u8> {
    let sentence = "The boats came in before the rain and the keeper counted them twice. ";
    let text = format!("<p>{}</p>", sentence.repeat(6)).repeat(12);
    let chapter = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>1</title></head><body><h2>Harbour</h2>{text}</body></html>"#
    );
    let opf = r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up tides</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", chapter.as_bytes()),
    ])
}

/// What a reader sees: with night mode the panel inverts all of it.
fn seen(name: &str, pixels: &[u8], night: bool) {
    let Some(folder) = std::env::var_os("KASHKOL_SHOTS") else {
        return;
    };
    let mut canvas = Canvas::new(1072, 1448);
    canvas.pixels = pixels
        .iter()
        .map(|&p| if night { 255 - p } else { p })
        .collect();
    write_png(&PathBuf::from(folder).join(format!("{name}.png")), &canvas).unwrap();
}

#[test]
fn the_page_stays_where_a_picture_is_clear() {
    let root = std::env::temp_dir().join(format!("kashkol-sleepover-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let own = root.join("sleep");
    fs::create_dir_all(&own).unwrap();
    let drawn = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("pictures/sleep");
    let sources = Sources {
        fonts: fonts_folder(),
        cache: Some(root.join("cache")),
        data: Some(root.join("data")),
        settings: Some(root.join("settings.lua")),
        ..Sources::default()
    };
    let path = root.join("tides.epub");
    fs::write(&path, book()).unwrap();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let mut shared = Shared::new(sources.clone());
    let mut reading = OpenBook::open(&path, &sources, &shared.settings, &metrics).unwrap();
    let mut fonts = Fonts::open(&fonts_folder()).unwrap();
    let mut covers = CoverCache::empty();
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
    context.shared.settings.statistics_on_picture = false;
    reading.draw(&mut canvas, &mut context);
    reading.go_to(1);
    reading.draw(&mut canvas, &mut context);
    let area = reading.page_area();
    let mut page = vec![reading.style().paper; SCREEN];
    let length = WIDTH * area.h as usize;
    let document = reading.document().unwrap();
    document
        .draw_into(reading.page(), &mut page[..length])
        .unwrap();
    assert!(page.iter().any(|&p| p < 128), "no text");
    // An old setting keeps its meaning.
    assert_eq!(
        context.shared.settings.sleep_screen,
        SleepScreen::Statistics
    );

    context.book = Some(&mut reading);
    for night in [false, true] {
        let kind = if night { "dark" } else { "page" };
        context.shared.settings.night_mode = night;
        // The drawing as a sticker.
        context.shared.settings.sleep_screen = SleepScreen::Overlay;
        canvas.clear();
        assert!(sleep::picture(&mut canvas, &mut context));
        let corner = |p: &[u8]| p[..WIDTH * 200].to_vec();
        assert!(corner(&canvas.pixels) == corner(&page), "the page is gone");
        assert!(canvas.pixels != page, "no sticker");
        seen(&format!("sleep-over-{kind}-sticker"), &canvas.pixels, night);

        context.shared.settings.sleep_screen = SleepScreen::Pictures;
        for name in ["cup", "lantern", "melon", "moon", "frame"] {
            let file = drawn.join(format!("kashkol-{name}.png"));
            let data = fs::read(&file).unwrap();
            let (art, alpha) = picture::png_layers(&data).unwrap();
            let alpha = alpha.expect("a transparent picture");
            assert_eq!((art.width, art.height), (WIDTH, 1448));
            let to = own.join(format!("kashkol-{name}.png"));
            fs::write(&to, &data).unwrap();
            context.shared.settings.sleep_picture = to.to_str().unwrap().to_owned();
            // Made ready and kept, then slept on; and again.
            context.shared.sleep_request(1072, 1448).prepare();
            let kept = fs::read(root.join("cache/sleep-next.sheet")).unwrap();
            assert!(kept.len() > 2 * SCREEN, "greys and alphas are kept");
            for round in 0..2 {
                canvas.clear();
                assert!(sleep::picture(&mut canvas, &mut context));
                for ((&shown, &under), (&grey, &a)) in
                    (canvas.pixels.iter().zip(&page)).zip(art.pixels.iter().zip(&alpha))
                {
                    let drawn = if night { 255 - grey } else { grey };
                    match a {
                        0 => assert_eq!(shown, under, "{name} {round}"),
                        // Dithering may move a grey by a step.
                        255 => assert!(shown.abs_diff(drawn) <= 17, "{name} {round}"),
                        _ => {}
                    }
                }
            }
            seen(&format!("sleep-over-{kind}-{name}"), &canvas.pixels, night);
        }
    }
    // With no book open it lies over what is on the screen.
    context.shared.settings.night_mode = false;
    context.book = None;
    canvas.pixels = (0..SCREEN).map(|i| (i % 16 * 17) as u8).collect();
    let before = canvas.pixels.clone();
    assert!(sleep::picture(&mut canvas, &mut context));
    assert!(
        canvas.pixels[..WIDTH * 20] != before[..WIDTH * 20],
        "the frame"
    );
    let middle = WIDTH * 724 + 536;
    assert_eq!(canvas.pixels[middle], before[middle]);
    drop(reading);
    let _ = fs::remove_dir_all(root);
}
