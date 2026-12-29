use kashkol_reader::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const SYSTEM_FONTS: [&str; 5] = [
    "Helvetica.ttc",
    "KohinoorBangla.ttc",
    "NotoNastaliq.ttc",
    "Supplemental/Georgia.ttf",
    "Supplemental/Georgia Bold.ttf",
];

fn ready() {
    let cache = std::env::temp_dir().join(format!("kashkol-reader-test-{}", std::process::id()));
    let patterns = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../vendor/crengine/data/hyph");
    let fonts: Vec<PathBuf> = SYSTEM_FONTS
        .iter()
        .map(|f| Path::new("/System/Library/Fonts").join(f))
        .collect();
    set_up(&cache, &patterns, &fonts);
}

fn appearance() -> Appearance {
    Appearance {
        font: "Georgia".into(),
        fallback_fonts: ["Kohinoor Bangla", "Noto Nastaliq Urdu", "Helvetica"]
            .map(String::from)
            .to_vec(),
        width: 600,
        height: 800,
        margin_x: 40,
        margin_y: 40,
        font_size: 24,
        line_spacing: 100,
        two_columns: false,
        scale: 1.0,
        book_styles: true,
        book_fonts: true,
        paper: 0xFF_FFFF,
        ink: 0,
    }
}

fn book(folder: &TempDir, chapters: &[String]) -> PathBuf {
    let path = folder.path().join("book.epub");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let mut add = |name: &str, text: String| {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    };
    add("mimetype", "application/epub+zip".into());
    add("META-INF/container.xml", r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="a.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.into());
    let list = |f: &dyn Fn(usize) -> String| (0..chapters.len()).map(f).collect::<String>();
    add(
        "a.opf",
        format!(
            r#"<package xmlns="http://www.idpf.org/2007/opf" version="2.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title><dc:language>en</dc:language></metadata><manifest><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>{}</manifest><spine toc="ncx">{}</spine></package>"#,
            list(&|i| format!(
                r#"<item id="c{i}" href="c{i}.xhtml" media-type="application/xhtml+xml"/>"#
            )),
            list(&|i| format!(r#"<itemref idref="c{i}"/>"#)),
        ),
    );
    add(
        "toc.ncx",
        format!(
            r#"<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>{}</navMap></ncx>"#,
            list(&|i| format!(
                r#"<navPoint id="n{i}" playOrder="{i}"><navLabel><text>Chapter {i}</text></navLabel><content src="c{i}.xhtml"/></navPoint>"#
            )),
        ),
    );
    for (i, body) in chapters.iter().enumerate() {
        add(
            &format!("c{i}.xhtml"),
            format!(
                r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title></head><body>{body}</body></html>"#
            ),
        );
    }
    zip.finish().unwrap();
    path
}

fn paragraphs(word: &str, count: usize) -> String {
    (0..count)
        .map(|i| {
            format!(
                "<p>Paragraph {word}{i} has some words that fill a line or two of the page.</p>"
            )
        })
        .collect()
}

fn open(folder: &TempDir, chapters: &[String]) -> Document {
    ready();
    Document::open(&book(folder, chapters), &appearance(), "en", None).unwrap()
}

#[test]
fn pages_contents_and_places() {
    let dir = TempDir::new().unwrap();
    let doc = open(&dir, &[paragraphs("one", 60), paragraphs("two", 60)]);
    assert!(doc.page_count() > 6);
    assert_eq!(doc.language(), "en");
    let contents = doc.contents();
    let titles: Vec<_> = contents
        .iter()
        .map(|c| (c.depth, c.title.as_str()))
        .collect();
    assert_eq!(titles, [(1, "Chapter 0"), (1, "Chapter 1")]);
    assert_eq!(contents[0].page, 0);
    assert_eq!(
        doc.page_of_xpointer(&contents[1].xpointer),
        Some(contents[1].page)
    );
    assert!(doc.page_text(contents[1].page).contains("two0"));
    for page in 0..doc.page_count() {
        assert_eq!(
            doc.page_of_xpointer(&doc.xpointer_at_page(page)),
            Some(page)
        );
    }
    assert_eq!(
        doc.xpointer_at_page(9999),
        doc.xpointer_at_page(doc.page_count() - 1)
    );
    assert_eq!(
        doc.page_of_xpointer("/body/DocFragment[77]/body/p[1]/text().0"),
        None
    );
    assert_eq!(doc.page_of_xpointer("nonsense"), None);
}

/// KOReader writes [1] or leaves it out, depending on its version
#[test]
fn places_as_koreader_writes_them() {
    let dir = TempDir::new().unwrap();
    let doc = open(&dir, &[paragraphs("one", 60), paragraphs("two", 60)]);
    let short = "/body/DocFragment[2]/body/p[50]/text().10";
    let page = doc.page_of_xpointer(short).unwrap();
    assert!(doc.page_text(page).contains("two49"));
    let long = "/body[1]/DocFragment[2]/body[1]/p[50]/text()[1].10";
    assert_eq!(doc.page_of_xpointer(long), Some(page));
    drop(doc);
    let path = dir.path().join("book.epub");
    let old = Document::open(&path, &appearance(), "en", Some(FIRST_STABLE_DOM_VERSION)).unwrap();
    assert_eq!(old.dom_version(), FIRST_STABLE_DOM_VERSION);
    assert!(old
        .page_text(old.page_of_xpointer(short).unwrap())
        .contains("two49"));
}

#[test]
fn another_appearance_keeps_places() {
    let dir = TempDir::new().unwrap();
    let doc = open(&dir, &[paragraphs("one", 60), paragraphs("two", 60)]);
    let (pages, place) = (doc.page_count(), doc.xpointer_at_page(3));
    let first = doc.page_text(3);
    let first = first
        .split_whitespace()
        .find(|w| w.starts_with("one"))
        .unwrap();
    let mut large = appearance();
    large.font_size = 48;
    doc.set_appearance(&large);
    assert!(doc.page_count() > pages * 2);
    let page = doc.page_of_xpointer(&place).unwrap();
    assert!(page > 3);
    let near = doc.page_text(page) + &doc.page_text(page + 1);
    assert!(near.contains(first), "{first} is not in {near}");
    large.two_columns = true;
    large.width = 1200;
    let one_column = doc.page_count();
    doc.set_appearance(&large);
    assert!(doc.page_count() < one_column);
}

#[test]
fn selecting() {
    let dir = TempDir::new().unwrap();
    let doc = open(&dir, &[paragraphs("one", 60)]);
    let hit = &doc.search("one3 has some", 10)[0];
    let on_page = doc.boxes(hit.page, &hit.start, &hit.end);
    assert_eq!(on_page.len(), 1);
    let line = on_page[0];
    assert!(line.x >= 40 && line.y >= 40 && line.width > 50 && line.height < 60);
    let y = line.y + line.height / 2;
    let word = doc
        .select(hit.page, (line.x + 5, y), (line.x + 5, y), false)
        .unwrap();
    assert_eq!(word.text, "one3");
    let all = doc
        .select(
            hit.page,
            (line.x + 1, y),
            (line.x + line.width - 1, y),
            false,
        )
        .unwrap();
    assert_eq!(all.text, "one3 has some");
    let back = doc.select(
        hit.page,
        (line.x + line.width - 1, y),
        (line.x + 1, y),
        false,
    );
    assert_eq!(back.as_ref(), Some(&all));
    assert_eq!(
        doc.text(&all.start, &all.end).as_deref(),
        Some("one3 has some")
    );
    assert!(doc.boxes(hit.page + 2, &hit.start, &hit.end).is_empty());
    assert_eq!(doc.text("nonsense", "/body"), None);
    let last = doc.page_count() - 1;
    assert_eq!(doc.select(last, (300, 795), (300, 795), false), None);
}

#[test]
fn search_and_links() {
    let dir = TempDir::new().unwrap();
    let link = r##"<p><a href="c1.xhtml#there">go there</a></p><p><a href="https://example.org/x">away</a></p>"##;
    let doc = open(
        &dir,
        &[
            format!("{link}{}", paragraphs("one", 40)),
            format!(r#"{}<p id="there">Target</p>"#, paragraphs("two", 40)),
        ],
    );
    let found = doc.search("PARAGRAPH two39", 10);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "Paragraph two39");
    assert!(found[0].after.starts_with(" has some"));
    assert_eq!(doc.search("words that", 7).len(), 7);
    assert!(doc.search("not in it", 7).is_empty());
    assert!(doc.search("", 7).is_empty());
    let middle = |text: &str| {
        let hit = &doc.search(text, 1)[0];
        let b = doc.boxes(hit.page, &hit.start, &hit.end)[0];
        doc.link_at(hit.page, b.x + b.width / 2, b.y + b.height / 2)
    };
    let inside = middle("go there").unwrap();
    let page = doc.page_of_link(&inside).unwrap();
    assert!(doc.page_text(page).contains("Target"));
    assert_eq!(middle("away").as_deref(), Some("https://example.org/x"));
    assert_eq!(doc.page_of_link("https://example.org/x"), None);
    assert_eq!(doc.page_of_link("#not-there"), None);
    assert_eq!(middle("has some"), None);
}

#[test]
fn drawing() {
    let dir = TempDir::new().unwrap();
    let red = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
    let doc = open(
        &dir,
        &[format!(
            r#"<p>Text</p><p><img style="width: 100px; height: 100px" src="data:image/png;base64,{red}"/></p>"#
        )],
    );
    let count =
        |p: &PageImage, color: [u8; 3]| p.pixels.chunks(4).filter(|c| c[..3] == color).count();
    let light = doc.draw(0);
    assert_eq!((light.width, light.height), (600, 800));
    assert_eq!(light.pixels.len(), 600 * 800 * 4);
    assert_eq!(light.pixels[..3], [255, 255, 255]);
    assert!(count(&light, [0, 0, 0]) > 20);
    let mut dark = appearance();
    (dark.paper, dark.ink) = (0x1C_1C1E, 0xD8_D8D8);
    doc.set_appearance(&dark);
    let dark = doc.draw(0);
    assert_eq!(dark.pixels[..3], [0x1E, 0x1C, 0x1C]);
    assert!(count(&dark, [0xD8, 0xD8, 0xD8]) > 20);
    let is_red = |p: &PageImage| {
        p.pixels
            .chunks(4)
            .filter(|c| c[2] > 200 && c[0] < 60 && c[1] < 60)
            .count()
    };
    assert!(is_red(&light) > 5000, "{}", is_red(&light));
    assert_eq!(is_red(&light), is_red(&dark));
}

#[test]
fn other_scripts() {
    let dir = TempDir::new().unwrap();
    let urdu = "دکان کے اندر قدم رکھتے ہی گھڑیال";
    let bengali = "তারপর আর এক মুহূর্ত দেরি করলো না";
    let doc = open(
        &dir,
        &[format!(
            r#"<p dir="rtl" lang="ur">{urdu}</p><p lang="bn">{bengali}</p>"#
        )],
    );
    let text = doc.page_text(0);
    assert!(text.contains("گھڑیال") && text.contains("মুহূর্ত"), "{text}");
    let first = &doc.search("دکان", 1)[0];
    let b = doc.boxes(0, &first.start, &first.end)[0];
    assert!(b.x > 300, "{b:?}");
    let at = (b.x + b.width / 2, b.y + b.height / 2);
    assert_eq!(doc.select(0, at, at, false).unwrap().text, "دکان");
    let word = &doc.search("মুহূর্ত", 1)[0];
    assert_eq!(doc.text(&word.start, &word.end).as_deref(), Some("মুহূর্ত"));
}

#[test]
fn files_that_are_no_books() {
    ready();
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.epub");
    assert!(Document::open(&path, &appearance(), "en", None).is_err());
    std::fs::write(&path, b"PK\x03\x04 not a zip").unwrap();
    let _ = Document::open(&path, &appearance(), "en", None);
    std::fs::write(&path, vec![0; 100_000]).unwrap();
    let _ = Document::open(&path, &appearance(), "en", None);
}

#[test]
fn two_books_on_several_threads() {
    let (a, b) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let (a, b) = (
        open(&a, &[paragraphs("one", 100)]),
        open(&b, &[paragraphs("two", 100)]),
    );
    std::thread::scope(|s| {
        for (doc, word) in [(&a, "one"), (&b, "two"), (&a, "one")] {
            s.spawn(move || {
                for page in 0..doc.page_count() {
                    assert!(doc.page_text(page).contains(word));
                    doc.draw(page);
                }
            });
        }
    });
}

#[test]
fn two_books_that_look_different() {
    let (a, b) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let long =
        "<p>Extraordinarily uncomplicated considerations notwithstanding, internationalization \
        characteristically demonstrates disproportionate responsibilities.</p>"
            .repeat(4000);
    let first = open(&a, std::slice::from_ref(&long));
    let pictures: Vec<_> = (0..first.page_count()).map(|p| first.draw(p)).collect();
    let other = Appearance {
        font: "Helvetica".into(),
        fallback_fonts: vec!["Noto Nastaliq Urdu".into(), "Kohinoor Bangla".into()],
        font_size: 37,
        line_spacing: 140,
        scale: 2.0,
        two_columns: true,
        paper: 0x1C_1C1E,
        ink: 0xD8_D8D8,
        ..appearance()
    };
    let path = book(&b, &[long]);
    let second = Document::open(&path, &other, "de", None).unwrap();
    let others: Vec<_> = (0..second.page_count()).map(|p| second.draw(p)).collect();
    for p in 0..first.page_count().max(second.page_count()) {
        let (i, j) = (p as usize, p as usize);
        if i < pictures.len() {
            assert!(first.draw(p) == pictures[i], "page {p} of the first book");
        }
        if j < others.len() {
            assert!(second.draw(p) == others[j], "page {p} of the second book");
        }
    }
    first.set_appearance(&appearance());
    assert_eq!(first.page_count() as usize, pictures.len());
    assert!(first.draw(1) == pictures[1]);
    assert!(second.draw(1) == others[1]);
}
