use kashkol_epub::{check_epub, Finding, FindingKind, Severity};

use crate::builder::{ncx, page, Epub};

fn check(bytes: Vec<u8>) -> Vec<Finding> {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("a.epub");
    std::fs::write(&path, bytes).unwrap();
    check_epub(path).unwrap()
}

fn kinds(book: &Epub) -> Vec<FindingKind> {
    check(book.bytes()).into_iter().map(|f| f.kind).collect()
}

#[test]
fn good_book() {
    assert_eq!(check(Epub::new().bytes()), []);
}

#[test]
fn unreadable_books() {
    assert_eq!(check(b"junk".to_vec())[0].kind, FindingKind::InvalidZip);
    assert!(check_epub("/nonexistent/a.epub".into()).is_err());

    let mut no_opf = Epub::new();
    no_opf.file("META-INF/container.xml", "<container/>");
    assert_eq!(kinds(&no_opf), [FindingKind::InvalidContainer]);

    let mut unsafe_path = Epub::new();
    unsafe_path.file("a/../../b", "x");
    assert_eq!(kinds(&unsafe_path), [FindingKind::UnsafeContent]);

    let mut late = Epub::new();
    late.mimetype_first = false;
    assert_eq!(kinds(&late), [FindingKind::InvalidMimetype]);
}

#[test]
fn problems() {
    use FindingKind::*;
    let mut book = Epub::new();
    book.no_cover_meta()
        .entry("gone", "gone.css", "media-type=\"text/css\"")
        .file("OEBPS/loose.txt", "x")
        .file("iTunesArtwork", "x")
        .file("META-INF/calibre_bookmarks.txt", "x")
        .file("OEBPS/.DS_Store", "x")
        .item("f", "f.ttf", "font/ttf", "x")
        .item("js", "a.js", "text/javascript", "x")
        .file("OEBPS/toc.ncx", ncx(&["one.xhtml", "no.xhtml"]))
        .file("OEBPS/style.css", "@font-face{}")
        .file("OEBPS/one.xhtml", page("<script>x</script>", ""))
        .file(
            "OEBPS/two.xhtml",
            b"<html><head><meta charset=\"latin1\"/></head><body>\xe9<img src=\"no.png\"/></body></html>",
        )
        .page("c", "c.xhtml", page("", "<img src=\"no.png\"/>"));
    let found = kinds(&book);
    let expected = [
        MissingManifestFile,
        UnmanifestedFile,
        ItunesFile,
        CalibreBookmarks,
        OsArtifact,
        EmbeddedFont,
        Javascript,
        MissingCover,
        BrokenTocLink,
        BrokenCover,
        NonUtf8Html,
    ];
    for kind in expected {
        assert!(found.contains(&kind), "{kind:?} not in {found:?}");
    }
    let count = |kind| found.iter().filter(|k| **k == kind).count();
    assert_eq!((count(EmbeddedFont), count(Javascript)), (2, 2));
    assert_eq!(found.len(), expected.len() + 2);
}

#[test]
fn cover_problems() {
    let mut wrong_id = Epub::new();
    wrong_id
        .no_cover_meta()
        .metadata("<meta name=\"cover\" content=\"nothing\"/>");
    assert_eq!(kinds(&wrong_id), [FindingKind::BrokenCover]);
    let mut guide = Epub::new();
    guide.guide("cover", "gone.xhtml");
    assert_eq!(kinds(&guide), [FindingKind::BrokenCover]);
}

#[test]
fn drm() {
    let mut book = Epub::new();
    book.file(
        "META-INF/encryption.xml",
        "<encryption><EncryptedData><EncryptionMethod Algorithm=\"aes\"/></EncryptedData></encryption>",
    )
    .file("OEBPS/one.xhtml", b"\xff\xfe\x00encrypted");
    let findings = check(book.bytes());
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].kind, FindingKind::DrmProtected);
    assert_eq!(findings[0].severity, Severity::Error);
}
