//! The options of the Aa sheet's Text tab in the engine, on a made-up book.
//! The engine is one for the process, so everything is in one test.

mod common;

use common::{fonts_folder, zip};
use kashkol_engine::{Document, PageStyle, Picture, Setup, set_up};

/// A book in English with `text` as each of its paragraphs.
fn book(name: &str, text: &str) -> std::path::PathBuf {
    let paragraphs = format!("<p>{}</p>", format!("{text} ").repeat(8)).repeat(30);
    let page = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" lang="en"><head><title>1</title></head><body>{paragraphs}</body></html>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let opf = r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let path =
        std::env::temp_dir().join(format!("kashkol-text-{name}-{}.epub", std::process::id()));
    let data = zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", page.as_bytes()),
    ]);
    std::fs::write(&path, data).unwrap();
    path
}

/// The pages of the book, the place each begins at and the first one drawn.
fn laid_out(doc: &Document, style: &PageStyle) -> (Vec<String>, Picture) {
    doc.set_style(style).unwrap();
    let pages = doc.page_count().unwrap();
    let places = (0..pages).map(|i| doc.place(i).unwrap()).collect();
    (places, doc.draw(0).unwrap())
}

#[test]
fn the_text_options() {
    let fonts = std::fs::read_dir(fonts_folder())
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "ttf"))
        .collect();
    set_up(&Setup {
        fonts,
        ..Setup::default()
    })
    .unwrap();
    let plain = PageStyle::default();
    let without = PageStyle {
        kerning: 0,
        ..plain.clone()
    };
    let open = |name, text| Document::open(&book(name, text), &plain, "en", None).unwrap();

    let latin = open("latin", "AVATAR Wave Tokyo, a difficult affluent office.");
    let (places, first) = laid_out(&latin, &plain);
    assert_ne!(laid_out(&latin, &without).1.pixels, first.pixels);
    // Contrast and hinting draw the letters differently and break no line
    for style in [
        PageStyle {
            gamma: 43,
            ..plain.clone()
        },
        PageStyle {
            hinting: 0,
            ..plain.clone()
        },
        PageStyle {
            hinting: 1,
            ..plain.clone()
        },
    ] {
        assert_eq!(laid_out(&latin, &style).0, places, "{style:?}");
        // As laid out from the start
        let other = Document::open(
            &book("again", "AVATAR Wave Tokyo, a difficult affluent office."),
            &style,
            "en",
            None,
        )
        .unwrap();
        let fresh: Vec<String> = (0..other.page_count().unwrap())
            .map(|i| other.place(i).unwrap())
            .collect();
        assert_eq!(fresh, places, "{style:?}");
    }
    assert_eq!(laid_out(&latin, &plain).1.pixels, first.pixels);
    let wide = PageStyle {
        space_width: 120,
        min_space: 90,
        ..plain.clone()
    };
    assert_ne!(laid_out(&latin, &wide).1.pixels, first.pixels);

    // Bangla and Urdu in an English book are shaped whatever the kerning
    for (name, text) in [
        ("bangla", "সন্ধ্যায় নৌকাগুলো ঘাটে ফিরলে মাঝি গুনে রাখত।"),
        ("urdu", "دریا کنارے ٹھنڈی ہوا چلتی تھی۔"),
    ] {
        let quoted = open(name, text);
        let best = laid_out(&quoted, &plain);
        for kerning in 0..3 {
            let style = PageStyle {
                kerning,
                ..plain.clone()
            };
            let (places, first) = laid_out(&quoted, &style);
            assert_eq!(places, best.0, "{name} {kerning}");
            assert_eq!(first.pixels, best.1.pixels, "{name} {kerning}");
        }
    }
}
