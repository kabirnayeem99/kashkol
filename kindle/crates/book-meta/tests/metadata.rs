//! The values follow crengine's rules.

mod common;

use std::io::Cursor;

use book_meta::{Book, ImageKind, NotSure, read};
use common::*;

fn book(entries: &[Entry]) -> Book {
    read(Cursor::new(zip(entries)), "book.epub").expect("readable book")
}

fn with_metadata(version: &str, metadata: &str) -> Book {
    book(&parts(&opf(version, metadata, "", ""), vec![]))
}

fn cover_tag(book: &Book) -> Option<u8> {
    book.cover.as_ref().map(|c| c.data[c.data.len() - 3])
}

#[test]
fn reads_the_basic_fields() {
    let found = with_metadata(
        "2.0",
        r#"<dc:title>Title</dc:title><dc:title>Subtitle</dc:title>
<dc:creator>  First Writer </dc:creator><dc:creator>Second Writer</dc:creator>
<dc:language>bn</dc:language>
<dc:subject>one</dc:subject><dc:subject>two</dc:subject>
<dc:description>&lt;p&gt;About&lt;/p&gt;</dc:description>
<dc:identifier opf:scheme="ISBN">123</dc:identifier><dc:identifier> urn:x </dc:identifier>"#,
    );
    assert_eq!(found.title.as_deref(), Some("Title"));
    assert_eq!(
        found.authors.as_deref(),
        Some("First Writer\nSecond Writer")
    );
    assert_eq!(found.language.as_deref(), Some("bn"));
    assert_eq!(found.keywords.as_deref(), Some("one\ntwo"));
    assert_eq!(found.description.as_deref(), Some("<p>About</p>"));
    assert_eq!(found.identifiers.as_deref(), Some("ISBN:123\nurn:x"));
    assert_eq!((found.series, found.pages, found.cover), (None, None, None));
}

#[test]
fn keeps_and_collapses_spaces_as_crengine_does() {
    let title = |text: &str| {
        with_metadata("2.0", &format!("<dc:title>{text}</dc:title>"))
            .title
            .unwrap_or_default()
    };
    assert_eq!(title("\n    Two   words\r\n"), " Two words ");
    assert_eq!(title("a&#32;&#32;b"), "a  b");
    assert_eq!(title("a <!-- note --> b"), "a  b");
    assert_eq!(title("<![CDATA[x &amp;  y]]>"), "x &amp; y");
    assert_eq!(title("<span>in</span>side"), "inside");
}

#[test]
fn decodes_references_as_crengine_does() {
    let title = |text: &str| {
        with_metadata("2.0", &format!("<dc:title>{text}</dc:title>"))
            .title
            .unwrap_or_default()
    };
    assert_eq!(title("&amp; &lt; &eacute; &nbsp;."), "& < é \u{a0}.");
    assert_eq!(title("&#x995;&#2453; &#150;"), "কক –");
    assert_eq!(title("AT&T"), "AT&T");
    assert_eq!(title("a & b"), "a b");
    assert_eq!(title("&nothing;"), "&nothing;");
}

#[test]
fn reads_calibre_and_epub3_series() {
    let calibre = with_metadata(
        "2.0",
        r#"<meta name="calibre:series" content="A  Saga"/>
<meta name="calibre:series_index" content="2.5"/>"#,
    );
    assert_eq!(calibre.series.as_deref(), Some("A Saga"));
    assert_eq!(calibre.series_index, Some(2.5));

    let collection = r##"<meta property="belongs-to-collection" id="s">Cycle</meta>
<meta refines="#other" property="group-position">9</meta>
<meta refines="#s" property="group-position">3</meta>"##;
    let found = with_metadata("3.0", collection);
    assert_eq!(found.series.as_deref(), Some("Cycle"));
    assert_eq!(found.series_index, Some(3.0));
    assert_eq!(with_metadata("2.0", collection).series, None);

    let odd = with_metadata(
        "2.0",
        r#"<meta name="calibre:series" content="Set"/>
<meta name="calibre:series_index" content="one"/>"#,
    );
    assert_eq!(odd.series.as_deref(), Some("Set #one"));
    assert_eq!(odd.series_index, None);
}

#[test]
fn tolerates_prefixes_bom_and_utf16() {
    let text = r#"<?xml version="1.0"?>
<opf:package xmlns:opf="http://www.idpf.org/2007/opf"><opf:metadata>
<dc:title>শিরোনাম</dc:title></opf:metadata></opf:package>"#;
    let mut bom = vec![0xef, 0xbb, 0xbf];
    bom.extend(text.as_bytes());
    let mut utf16 = vec![0xff, 0xfe];
    utf16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    for data in [bom, utf16] {
        let mut entries = parts("", vec![]);
        entries[2] = entry("OPS/book.opf", data);
        assert_eq!(book(&entries).title.as_deref(), Some("শিরোনাম"));
    }
}

#[test]
fn is_not_sure_about_encodings_crengine_would_guess() {
    let why = |data: Vec<u8>| {
        let mut entries = parts("", vec![]);
        entries[2] = entry("OPS/book.opf", data);
        read(Cursor::new(zip(&entries)), "a.epub").unwrap_err()
    };
    let named = r#"<?xml version="1.0" encoding="UTF-16"?><package/>"#;
    let mut utf16 = vec![0xfe, 0xff];
    utf16.extend(named.encode_utf16().flat_map(u16::to_be_bytes));
    assert_eq!(why(utf16), NotSure::Encoding);

    let mut latin1 = simple_opf().into_bytes();
    latin1.push(0xe9);
    assert_eq!(why(latin1), NotSure::Encoding);

    // Declared wrongly, with text beyond the part crengine has already decoded.
    let wrong = simple_opf().replace("utf-8", "windows-1252") + &" ".repeat(5000) + "é";
    assert_eq!(why(wrong.into_bytes()), NotSure::Encoding);
}

#[test]
fn prefers_the_epub3_cover_and_skips_broken_ones() {
    let manifest = r#"<item id="old" href="old.jpg"/>
<item id="new" href="new.jpg" properties="cover-image"/>"#;
    let metadata = r#"<meta name="cover" content="old"/>"#;
    let images = |new: Vec<u8>| vec![entry("OPS/old.jpg", jpeg(1)), entry("OPS/new.jpg", new)];
    let epub3 = opf("3.0", metadata, manifest, "");
    let epub2 = opf("2.0", metadata, manifest, "");
    assert_eq!(cover_tag(&book(&parts(&epub3, images(jpeg(2))))), Some(2));
    assert_eq!(cover_tag(&book(&parts(&epub2, images(jpeg(2))))), Some(1));
    let broken = vec![0xff, 0xd8, 0, 0];
    assert_eq!(cover_tag(&book(&parts(&epub3, images(broken)))), Some(1));
    // Unknown data is settled on, as crengine does, and shows nothing.
    assert_eq!(book(&parts(&epub3, images(b"junk".to_vec()))).cover, None);
}

#[test]
fn names_the_image_kind() {
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\0\0\0\0....\0\0\0\x00IDAT";
    let gif = b"GIF89a\x01\0\x01\0\0\0\0\0;";
    let webp = b"RIFF\x20\0\0\0WEBPVP8 \x10\0\0\0.....";
    let svg = br#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"/>"#;
    for (data, kind) in [
        (&png[..], ImageKind::Png),
        (&gif[..], ImageKind::Gif),
        (&webp[..], ImageKind::Webp),
        (&svg[..], ImageKind::Svg),
    ] {
        let found = book(&parts(&simple_opf(), vec![entry("OPS/cover.jpg", data)]));
        let cover = found.cover.expect("a cover");
        assert_eq!((cover.kind, cover.data.as_slice()), (kind, data));
    }
}

#[test]
fn falls_back_to_the_first_page() {
    let manifest = r#"<item id="p" href="text/first.xhtml"/><item id="q" href="text/b.xhtml"/>"#;
    let spine = "\n<itemref idref=\"p\"/>\n";
    let opf = opf("2.0", "", manifest, spine);
    let cover = |page: &str| {
        let others = vec![
            entry("OPS/text/first.xhtml", page),
            entry("OPS/images/a b.jpg", jpeg(7)),
        ];
        cover_tag(&book(&parts(&opf, others)))
    };
    let page =
        |body: &str| format!("<html><head><title>T</title></head><body>\n{body}\n</body></html>");
    assert_eq!(cover(&page(r#"<img src="../images/a%20b.jpg">"#)), Some(7));
    assert_eq!(
        cover(&page(
            r#"<div><svg><image xlink:href="../images/a b.jpg"/></svg></div>"#
        )),
        Some(7)
    );
    assert_eq!(
        cover(&page(r#"<img src="../images/a b.jpg"/><p>words</p>"#)),
        None
    );
    assert_eq!(
        cover(&page(
            r#"<IMG ALT="Cover" SRC="../images/a b.jpg"/><p>words</p>"#
        )),
        Some(7)
    );
    let two = r#"<img src="../images/a b.jpg"/><img src="x.jpg"/>"#;
    assert_eq!(cover(&page(two)), None);
    let large = page(&format!(
        r#"<img src="../images/a b.jpg"/>{}"#,
        " ".repeat(5000)
    ));
    assert_eq!(cover(&large), None);
}

#[test]
fn a_one_line_spine_with_one_page_is_not_searched() {
    let manifest = r#"<item id="p" href="p.xhtml"/>"#;
    let others = || {
        vec![
            entry(
                "OPS/p.xhtml",
                r#"<html><body><img src="a.jpg"/></body></html>"#,
            ),
            entry("OPS/a.jpg", jpeg(3)),
        ]
    };
    let one = opf("2.0", "", manifest, r#"<itemref idref="p"/>"#);
    assert_eq!(book(&parts(&one, others())).cover, None);
}

#[test]
fn follows_percent_escapes_and_parent_directories() {
    let manifest = r#"<item id="c" href="../Art/%E0%A6%95%20x.jpg"/>"#;
    let opf = opf("2.0", r#"<meta name="cover" content="c"/>"#, manifest, "");
    let found = book(&parts(&opf, vec![entry("Art/ক x.jpg", jpeg(4))]));
    assert_eq!(cover_tag(&found), Some(4));
}

#[test]
fn matches_names_exactly() {
    // NFC and NFD spellings, and a difference of case, are different files.
    let pairs = [
        ("\u{9cb}.jpg", "\u{9c7}\u{9be}.jpg"),
        ("\u{622}.jpg", "\u{627}\u{653}.jpg"),
        ("Cover.jpg", "cover.jpg"),
    ];
    for (one, other) in pairs {
        for (href, stored) in [(one, other), (other, one), (one, one), (other, other)] {
            let manifest = format!(r#"<item id="c" href="{href}"/>"#);
            let opf = opf("2.0", r#"<meta name="cover" content="c"/>"#, &manifest, "");
            let found = book(&parts(&opf, vec![entry(format!("OPS/{stored}"), jpeg(5))]));
            assert_eq!(found.cover.is_some(), href == stored, "{href} {stored}");
        }
    }
}

#[test]
fn takes_the_first_of_duplicate_entries() {
    let mut entries = parts(&simple_opf(), vec![]);
    entries.push(entry("META-INF/container.xml", container("missing.opf")));
    assert_eq!(book(&entries).title.as_deref(), Some("A Made-up Title"));
}

#[test]
fn counts_pages_like_the_plugin() {
    let calibre = r##"<meta name="calibre:user_metadata:#pages" content="{&quot;#value#&quot;: 250, &quot;a&quot;: 1}"/>"##;
    let entries = parts(&opf("2.0", calibre, "", ""), vec![]);
    let pages = |name: &str| read(Cursor::new(zip(&entries)), name).map(|b| b.pages);
    assert_eq!(pages("x.epub"), Ok(Some(250)));
    assert_eq!(pages("x P(12).epub"), Ok(Some(12)));
    assert_eq!(pages("x.zip"), Ok(None));
}
