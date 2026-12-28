//! A book searched in parts gives the matches of a search of the whole.

mod common;

use std::fs;

use common::{fonts_folder, zip};
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::reading::OpenBook;
use kashkol::screens::{Shared, ShownBook, Sources};
use kashkol_engine::{Document, Match};

/// Numbered words in long paragraphs, so that pages break inside lines of a
/// sentence, and a phrase of two neighbours is found in one place.
fn book() -> Vec<u8> {
    let text = (0..6)
        .map(|p| {
            let words = (p * 400..(p + 1) * 400)
                .map(|i| format!("w{i:04}"))
                .collect::<Vec<_>>();
            format!("<p>{}</p>", words.join(" "))
        })
        .collect::<String>();
    let page = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>1</title></head><body>{text}</body></html>"#
    );
    let opf = r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", page.as_bytes()),
    ])
}

fn places(found: Vec<Match>) -> Vec<(String, u32)> {
    found.into_iter().map(|m| (m.start, m.page)).collect()
}

fn in_parts(document: &Document, text: &str, step: u32) -> Vec<(String, u32)> {
    let pages = document.page_count().unwrap();
    (0..pages)
        .step_by(step as usize)
        .flat_map(|p| places(document.search_pages(text, 5000, p..p + step).unwrap()))
        .collect()
}

#[test]
fn a_phrase_over_the_border_of_two_parts_is_found_once() {
    let root = std::env::temp_dir().join(format!("kashkol-parts-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let path = root.join("made-up.epub");
    fs::write(&path, book()).unwrap();
    let sources = Sources {
        fonts: fonts_folder(),
        ..Sources::default()
    };
    let shape = ScreenShape {
        width: 1072,
        height: 1448,
        dpi: 300,
        rotation: 0,
    };
    let metrics = ScreenMetrics::load(None, shape).0;
    let settings = Shared::new(sources.clone()).settings;
    let reading = OpenBook::open(&path, &sources, &settings, &metrics).unwrap();
    let document = reading.document().unwrap();
    let pages = document.page_count().unwrap();
    assert!(pages > 4, "{pages}");

    let mut across = 0;
    for i in 0..2399 {
        let phrase = format!("w{i:04} w{:04}", i + 1);
        let whole = document.search(&phrase, 5000).unwrap();
        // The two ends lie on different pages.
        if let [only] = whole.as_slice() {
            let end = document.page_of_place(&only.end).unwrap();
            if end != only.page {
                across += 1;
                for step in [1, 2, 3] {
                    assert_eq!(
                        in_parts(document, &phrase, step),
                        places(document.search(&phrase, 5000).unwrap()),
                        "{phrase} by {step}"
                    );
                }
            }
        }
    }
    assert!(across >= 3, "{across} phrases run over a page");
    for step in [1, 2, 3] {
        assert_eq!(
            in_parts(document, "w0", step),
            places(document.search("w0", 5000).unwrap())
        );
    }
    let _ = fs::remove_dir_all(&root);
}
