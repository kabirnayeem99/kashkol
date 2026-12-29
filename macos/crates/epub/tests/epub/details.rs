use std::fs;
use std::path::Path;

use kashkol_epub::{write_details, DetailsReport, EpubDetails, EpubError, NewCover};

use crate::builder::{page, read_zip, Epub};

const OLD: &[u8] = b"not really a jpeg";
const NEW: &[u8] = b"\xff\xd8\xff a new made-up picture";
const PNG: &[u8] = b"\x89PNG made-up";
const OPF: &str = "OEBPS/content.opf";

fn no_conversion(_: &str) -> Option<Vec<u8>> {
    None
}

fn no_match(_: &[u8]) -> Option<Vec<u8>> {
    None
}

fn cover(picture: &[u8]) -> NewCover<'_> {
    NewCover {
        picture,
        convert: &no_conversion,
        keep: &no_match,
    }
}

fn everything() -> EpubDetails {
    EpubDetails {
        title: "A Made Title".into(),
        authors: vec!["First Writer".into(), "Second Writer".into()],
        series: Some("Lamps".into()),
        series_index: Some(2.5),
        description: Some("<p>Oil & \"wicks\"</p>\n<p>more</p>".into()),
        tags: vec!["Fiction".into(), "Sea".into()],
        languages: vec!["ben".into()],
        publisher: Some("Harbour Press".into()),
        date: Some("2001-02-03".into()),
    }
}

struct Written {
    report: DetailsReport,
    files: Vec<(String, Vec<u8>)>,
}

impl Written {
    fn file(&self, name: &str) -> Option<&[u8]> {
        let found = self.files.iter().find(|(n, _)| n == name);
        found.map(|(_, content)| content.as_slice())
    }

    fn opf(&self) -> &str {
        std::str::from_utf8(self.file(OPF).unwrap()).unwrap()
    }
}

/// Writes the details, and checks what holds for every book: the input stays,
/// the package file parses, everything but it and pictures is byte for byte as
/// before, the identifier stays and a second run finds nothing to do.
fn write(book: &Epub, details: &EpubDetails, cover: Option<&NewCover<'_>>) -> Written {
    let directory = tempfile::tempdir().unwrap();
    let input = book.write_to(directory.path());
    let output = directory.path().join("out.epub");
    let before = fs::read(&input).unwrap();
    let dry = write_details(&input, None, details, cover).unwrap();
    assert!(!output.exists(), "a dry run writes nothing");
    let report = write_details(&input, Some(&output), details, cover).unwrap();
    assert_eq!(dry, report);
    assert_eq!(fs::read(&input).unwrap(), before, "input was changed");
    assert_eq!(output.exists(), report.changed());
    let left = fs::read_dir(directory.path()).unwrap().count();
    assert_eq!(
        left,
        1 + usize::from(report.changed()),
        "temporary file left"
    );
    let after = if report.changed() { &output } else { &input };
    let files = read_zip(after);
    let opf = files.iter().find(|(n, _)| n == OPF).unwrap();
    let opf = std::str::from_utf8(&opf.1).unwrap();
    roxmltree::Document::parse(opf).unwrap_or_else(|e| panic!("{e}: {opf}"));
    assert!(
        opf.contains("<dc:identifier id=\"uid\">x</dc:identifier>"),
        "{opf}"
    );
    assert!(opf.contains("unique-identifier=\"uid\""), "{opf}");
    for (name, content) in read_zip(&input) {
        if name != OPF && !name.ends_with("cover.jpg") {
            let now = files.iter().find(|f| f.0 == name);
            assert_eq!(now.map(|f| &f.1), Some(&content), "{name} changed");
        }
    }
    let again = write_details(after, None, details, cover).unwrap();
    assert_eq!(again.changes, [], "a second run changes nothing");
    Written { report, files }
}

fn has(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part} is not in {text}");
    }
}

#[test]
fn every_detail_in_an_epub_2() {
    let written = write(&Epub::new(), &everything(), None);
    has(
        written.opf(),
        &[
            "<dc:title>A Made Title</dc:title>",
            "opf:role=\"aut\">First Writer</dc:creator>",
            "opf:role=\"aut\">Second Writer</dc:creator>",
            "<meta name=\"calibre:series\" content=\"Lamps\"/>",
            "<meta name=\"calibre:series_index\" content=\"2.5\"/>",
            "<dc:description>&lt;p&gt;Oil &amp; &quot;wicks&quot;&lt;/p&gt;\n&lt;p&gt;more&lt;/p&gt;</dc:description>",
            "<dc:subject>Fiction</dc:subject>",
            "<dc:subject>Sea</dc:subject>",
            "<dc:language>bn</dc:language>",
            "<dc:publisher>Harbour Press</dc:publisher>",
            "<dc:date>2001-02-03</dc:date>",
        ],
    );
    assert!(!written.opf().contains("belongs-to-collection"));
    assert!(!written.opf().contains("<dc:language>en"));
}

#[test]
fn every_detail_in_an_epub_3() {
    let mut book = Epub::new();
    book.version3()
        .metadata("<dc:creator id=\"c\">Old Writer</dc:creator>")
        .metadata("<meta refines=\"#c\" property=\"file-as\">Writer, Old</meta>")
        .metadata("<dc:creator id=\"t\">A Translator</dc:creator>")
        .metadata("<meta refines=\"#t\" property=\"role\">trl</meta>")
        .metadata("<meta property=\"belongs-to-collection\" id=\"s\">Old Series</meta>")
        .metadata("<meta refines=\"#s\" property=\"group-position\">1</meta>");
    let written = write(&book, &everything(), None);
    has(
        written.opf(),
        &[
            "A Translator",
            "property=\"role\" scheme=\"marc:relators\">aut</meta>",
            "property=\"belongs-to-collection\" id=\"kashkol-series-1\">Lamps</meta>",
            "property=\"group-position\">2.5</meta>",
            "<meta name=\"calibre:series\" content=\"Lamps\"/>",
        ],
    );
    for gone in ["Old Writer", "Writer, Old", "Old Series"] {
        assert!(!written.opf().contains(gone), "{gone}");
    }
}

#[test]
fn what_the_book_says_already_is_not_written() {
    let mut book = Epub::new();
    book.metadata("<dc:creator>First   Writer</dc:creator>")
        .metadata("<dc:date>2001-02-03T04:05:06+00:00</dc:date>")
        .metadata("<dc:language>en-GB</dc:language>")
        .metadata("<dc:description><![CDATA[<b>Bold</b>]]></dc:description>")
        .metadata("<meta name=\"calibre:series\" content=\"Lamps\"/>")
        .metadata("<meta name=\"calibre:series_index\" content=\"2.0\"/>");
    let details = EpubDetails {
        title: "T".into(),
        authors: vec!["First Writer".into()],
        series: Some("Lamps".into()),
        series_index: Some(2.0),
        description: Some("<b>Bold</b>".into()),
        languages: vec!["eng".into()],
        date: Some("2001-02-03".into()),
        ..EpubDetails::default()
    };
    let written = write(&book, &details, Some(&cover(OLD)));
    assert_eq!(written.report.changes, []);
    // Empty fields take nothing away
    assert_eq!(
        write(&book, &EpubDetails::default(), None).report.changes,
        []
    );
}

#[test]
fn bangla_and_urdu() {
    let details = EpubDetails {
        title: "নদীর ধারের বাড়ি".into(),
        authors: vec!["دریا کنارے".into()],
        series: Some("গল্প".into()),
        tags: vec!["کہانی".into()],
        languages: vec!["urd".into()],
        ..EpubDetails::default()
    };
    let written = write(&Epub::new(), &details, None);
    has(
        written.opf(),
        &["নদীর ধারের বাড়ি", "دریا کنارے", "গল্প", "کہانی", ">ur<"],
    );
}

#[test]
fn a_cover_is_replaced_where_it_is() {
    let written = write(&Epub::new(), &EpubDetails::default(), Some(&cover(NEW)));
    assert_eq!(written.file("OEBPS/cover.jpg"), Some(NEW));
    // A book that names it already is not touched otherwise.
    assert!(written
        .opf()
        .contains("<meta name=\"cover\" content=\"img\"/>"));

    let mut book = Epub::new();
    book.version3();
    let written = write(&book, &EpubDetails::default(), Some(&cover(NEW)));
    has(written.opf(), &["properties=\"cover-image\""]);
}

#[test]
fn another_kind_of_picture_is_converted() {
    let convert =
        |media_type: &str| (media_type == "image/jpeg").then(|| b"\xff\xd8\xff converted".to_vec());
    let cover = NewCover {
        picture: PNG,
        convert: &convert,
        keep: &no_match,
    };
    let written = write(&Epub::new(), &EpubDetails::default(), Some(&cover));
    assert_eq!(
        written.file("OEBPS/cover.jpg"),
        Some(&b"\xff\xd8\xff converted"[..])
    );
}

#[test]
fn a_picture_the_book_keeps_is_only_declared() {
    let keep = |inside: &[u8]| Some(inside.to_vec());
    let cover = NewCover {
        picture: NEW,
        convert: &no_conversion,
        keep: &keep,
    };
    let mut book = Epub::new();
    book.no_cover_meta().version3();
    let written = write(&book, &EpubDetails::default(), Some(&cover));
    assert_eq!(written.file("OEBPS/cover.jpg"), Some(OLD));
    has(written.opf(), &["properties=\"cover-image\""]);
}

#[test]
fn a_picture_the_text_shows_stays() {
    let mut book = Epub::new();
    let chapter = format!("<p>{}</p><img src=\"cover.jpg\"/>", "word ".repeat(100));
    book.file("OEBPS/two.xhtml", page("", &chapter));
    let written = write(&book, &EpubDetails::default(), Some(&cover(NEW)));
    assert_eq!(written.file("OEBPS/cover.jpg"), Some(OLD));
    assert_eq!(written.file("OEBPS/kashkol-cover.jpg"), Some(NEW));
    has(written.opf(), &["href=\"kashkol-cover.jpg\""]);
    assert!(!written.opf().contains("content=\"img\""));
}

#[test]
fn a_cover_page_shows_the_new_picture() {
    let mut book = Epub::new();
    book.file("OEBPS/one.xhtml", page("", "<img src=\"cover.jpg\"/>"));
    let written = write(&book, &EpubDetails::default(), Some(&cover(NEW)));
    assert_eq!(written.file("OEBPS/cover.jpg"), Some(NEW));
    assert_eq!(written.file("OEBPS/kashkol-cover.jpg"), None);
}

#[test]
fn a_book_without_a_cover_gets_one_but_no_page() {
    let mut book = Epub::new();
    book.no_cover_meta().version3().remove_item("img");
    let written = write(&book, &EpubDetails::default(), Some(&cover(NEW)));
    assert_eq!(written.file("OEBPS/kashkol-cover.jpg"), Some(NEW));
    let opf = written.opf();
    has(opf, &["properties=\"cover-image\"", "name=\"cover\""]);
    assert_eq!(opf.matches("<itemref ").count(), 2, "{opf}");
}

#[test]
fn of_two_covers_one_is_left_named() {
    let mut book = Epub::new();
    book.version3();
    book.entry(
        "other",
        "other-cover.jpg",
        "media-type=\"image/jpeg\" properties=\"cover-image\"",
    )
    .file("OEBPS/other-cover.jpg", b"another picture");
    let written = write(&book, &EpubDetails::default(), Some(&cover(NEW)));
    // The one that EPUB 3 names is the cover, as the library reads it
    assert_eq!(written.file("OEBPS/other-cover.jpg"), Some(NEW));
    assert_eq!(written.file("OEBPS/cover.jpg"), Some(OLD));
    has(written.opf(), &["<meta name=\"cover\" content=\"other\"/>"]);
    assert_eq!(written.opf().matches("cover-image").count(), 1);
}

#[test]
fn obfuscated_fonts_and_their_key_stay() {
    let encryption = "<encryption xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\" xmlns:enc=\"http://www.w3.org/2001/04/xmlenc#\"><enc:EncryptedData><enc:EncryptionMethod Algorithm=\"http://www.idpf.org/2008/embedding\"/><enc:CipherData><enc:CipherReference URI=\"OEBPS/f.ttf\"/></enc:CipherData></enc:EncryptedData></encryption>";
    let mut book = Epub::new();
    book.item("f", "f.ttf", "font/ttf", b"obfuscated")
        .file("META-INF/encryption.xml", encryption);
    let written = write(&book, &everything(), Some(&cover(NEW)));
    assert_eq!(
        written.file("META-INF/encryption.xml"),
        Some(encryption.as_bytes())
    );
    assert_eq!(written.file("OEBPS/f.ttf"), Some(&b"obfuscated"[..]));
}

fn refused(book: &Epub) -> EpubError {
    let directory = tempfile::tempdir().unwrap();
    let input = book.write_to(directory.path());
    let output = directory.path().join("out.epub");
    let before = fs::read(&input).unwrap();
    let error = write_details(&input, Some(&output), &everything(), None).unwrap_err();
    assert_eq!(fs::read(&input).unwrap(), before);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    error
}

#[test]
fn protected_broken_and_unclear_books_are_left_alone() {
    let mut book = Epub::new();
    book.file(
        "META-INF/encryption.xml",
        "<encryption><EncryptedData><EncryptionMethod Algorithm=\"urn:secret\"/></EncryptedData></encryption>",
    );
    assert!(matches!(refused(&book), EpubError::DrmProtected { .. }));

    let mut book = Epub::new();
    book.file(OPF, "<package><metadata>");
    assert!(matches!(refused(&book), EpubError::InvalidEpub { .. }));

    let mut book = Epub::new();
    let opf = b"<package version=\"2.0\"><metadata><title>\xe9</title></metadata><manifest/><spine/></package>";
    book.file(OPF, opf);
    assert!(matches!(refused(&book), EpubError::InvalidEpub { .. }));
}

#[test]
fn a_write_that_cannot_be_made_leaves_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let input = Epub::new().write_to(directory.path());
    let before = fs::read(&input).unwrap();
    let nowhere = directory.path().join("gone").join("out.epub");
    let error = write_details(&input, Some(&nowhere), &everything(), None).unwrap_err();
    assert!(matches!(error, EpubError::Io { .. }), "{error}");
    let there = write_details(&input, Some(Path::new(&input)), &everything(), None).unwrap_err();
    assert!(matches!(there, EpubError::OutputExists { .. }), "{there}");
    assert_eq!(fs::read(&input).unwrap(), before);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}
