use std::path::Path;

use kashkol_epub::{clean_up_book, Action, CleanUpOptions, EpubError};

use crate::builder::{clean, ncx, page, zip_files, Cleaned, Epub};

fn only(set: impl FnOnce(&mut CleanUpOptions)) -> CleanUpOptions {
    let mut options = CleanUpOptions::none();
    set(&mut options);
    options
}

fn changed_files(cleaned: &Cleaned, action: Action) -> Vec<&str> {
    let reports = cleaned.report.actions.iter();
    let mut reports = reports.filter(|r| r.action == action);
    let report = reports.next().expect("action did not run");
    report.changes.iter().map(|c| c.file.as_str()).collect()
}

fn clean_up(bytes: &[u8]) -> Result<kashkol_epub::CleanUpReport, EpubError> {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("in.epub");
    let output = directory.path().join("out.epub");
    std::fs::write(&input, bytes).unwrap();
    let result = clean_up_book(input, output.clone(), CleanUpOptions::default());
    assert_eq!(output.exists(), result.is_ok());
    let files = std::fs::read_dir(directory.path()).unwrap().count();
    assert_eq!(files, 1 + usize::from(result.is_ok()));
    result
}

#[test]
fn default_turns_everything_on() {
    let value = serde_json::to_value(CleanUpOptions::default()).unwrap();
    let options = value.as_object().unwrap();
    assert_eq!(options.len(), 22);
    assert!(options.values().all(|v| v == true));
    let none = serde_json::to_value(CleanUpOptions::none()).unwrap();
    assert!(none.as_object().unwrap().values().all(|v| v == false));
}

#[test]
fn clean_book_is_copied_exactly() {
    let directory = tempfile::tempdir().unwrap();
    let input = Epub::new().write_to(directory.path());
    let output = directory.path().join("out.epub");
    let report = clean_up_book(input.clone(), output.clone(), CleanUpOptions::default()).unwrap();
    assert!(!report.changed);
    assert_eq!(
        std::fs::read(input).unwrap(),
        std::fs::read(output).unwrap()
    );
}

#[test]
fn mimetype_is_repaired() {
    let mut book = Epub::new();
    book.mimetype_first = false;
    let cleaned = clean(&book, CleanUpOptions::none());
    assert!(cleaned.report.changed && cleaned.report.mimetype_repaired);
    assert_eq!(cleaned.files[0].0, "mimetype");
}

#[test]
fn refuses_existing_output() {
    let directory = tempfile::tempdir().unwrap();
    let input = Epub::new().write_to(directory.path());
    let before = std::fs::read(&input).unwrap();
    let result = clean_up_book(input.clone(), input.clone(), CleanUpOptions::default());
    assert!(matches!(result, Err(EpubError::OutputExists { .. })));
    assert_eq!(std::fs::read(input).unwrap(), before);
}

#[test]
fn missing_files() {
    let mut book = Epub::new();
    book.entry("gone", "gone.xhtml", "media-type=\"application/xhtml+xml\"")
        .spine("gone")
        .guide("text", "gone.xhtml")
        .entry(
            "web",
            "https://example.org/a.mp3",
            "media-type=\"audio/mpeg\"",
        )
        .entry("case", "Big.PNG", "media-type=\"image/png\"")
        .file("OEBPS/big.png", "x")
        .file("OEBPS/toc.ncx", ncx(&["one.xhtml", "gone.xhtml#1"]));
    let cleaned = clean(&book, only(|o| o.remove_missing_files = true));
    assert!(!cleaned.opf().contains("gone"));
    assert!(!cleaned.opf().contains("guide"));
    assert!(cleaned.opf().contains("https://example.org/a.mp3"));
    assert!(cleaned.opf().contains("Big.PNG"));
    assert!(!cleaned.text("OEBPS/toc.ncx").contains("gone"));
}

fn with_extra_files() -> Epub {
    let mut book = Epub::new();
    book.file("OEBPS/extra é.xhtml", page("", "<svg/>"))
        .file("OEBPS/.DS_Store", "x")
        .file("META-INF/com.apple.ibooks.display-options.xml", "<a/>");
    book
}

#[test]
fn unmanifested_files_are_added_when_both_options_are_on() {
    let options = only(|o| {
        o.add_unmanifested_files = true;
        o.remove_unmanifested_files = true;
    });
    let mut book = with_extra_files();
    let cleaned = clean(book.version3(), options);
    assert!(cleaned.has("OEBPS/extra é.xhtml"));
    assert!(cleaned.opf().contains(
        "\n  <item href=\"extra%20%C3%A9.xhtml\" id=\"id1\" media-type=\"application/xhtml+xml\" properties=\"svg\"/>\n"
    ));
    assert!(!cleaned.opf().contains("DS_Store"));
    assert!(!cleaned.opf().contains("apple"));
    assert_eq!(cleaned.report.actions.len(), 1);
}

#[test]
fn unmanifested_files_are_removed() {
    let cleaned = clean(
        &with_extra_files(),
        only(|o| o.remove_unmanifested_files = true),
    );
    assert!(!cleaned.has("OEBPS/extra é.xhtml"));
    assert!(cleaned.has("OEBPS/.DS_Store"));
    assert!(cleaned.has("META-INF/com.apple.ibooks.display-options.xml"));
}

#[test]
fn broken_toc_links() {
    let nav = page(
        "",
        "<nav epub:type=\"toc\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><ol>\n<li><a href=\"ONE.xhtml\">1</a></li>\n<li><a href=\"no.xhtml\">2</a></li>\n</ol></nav>",
    );
    let mut book = Epub::new();
    book.file(
        "OEBPS/toc.ncx",
        ncx(&["one.xhtml", "no.xhtml", "TWO.xhtml#a"]),
    )
    .file("OEBPS/nav.xhtml", nav)
    .entry(
        "nav",
        "nav.xhtml",
        "media-type=\"application/xhtml+xml\" properties=\"nav\"",
    );
    let options = only(|o| o.remove_broken_ncx_links = true);
    let cleaned = clean(&book, options.clone());
    let toc = cleaned.text("OEBPS/toc.ncx");
    assert!(!toc.contains("no.xhtml"));
    assert!(toc.contains("playOrder=\"2\"") && !toc.contains("playOrder=\"3\""));
    let nav = cleaned.text("OEBPS/nav.xhtml");
    assert!(nav.contains("ONE.xhtml") && !nav.contains("no.xhtml"));

    let mut hopeless = Epub::new();
    hopeless.file("OEBPS/toc.ncx", ncx(&["a.xhtml", "b.xhtml"]));
    let cleaned = clean(&hopeless, options);
    assert!(!cleaned.report.changed);
    assert_eq!(cleaned.report.warnings.len(), 1);
}

const XPGT: &str = "application/vnd.adobe-page-template+xml";

fn with_page_template() -> Epub {
    let mut book = Epub::new();
    book.item(
        "t",
        "p.xpgt",
        XPGT,
        "<a><b margin-left=\"1\" x=\"2\" margin-top=\"3\"/></a>",
    )
    .file(
        "OEBPS/one.xhtml",
        page(
            "<link rel=\"stylesheet\" href=\"p.xpgt\"/>\n<link rel=\"stylesheet\" href=\"style.css\"/>\n",
            "",
        ),
    )
    .file("OEBPS/style.css", "@import url(p.xpgt);\np{}");
    book
}

#[test]
fn page_templates() {
    let zeroed = clean(&with_page_template(), only(|o| o.zero_xpgt_margins = true));
    assert_eq!(zeroed.text("OEBPS/p.xpgt"), "<a><b x=\"2\"/></a>");

    let removed = clean(
        &with_page_template(),
        only(|o| {
            o.zero_xpgt_margins = true;
            o.remove_xpgt_files = true;
        }),
    );
    assert_eq!(removed.report.actions.len(), 1);
    assert!(!removed.has("OEBPS/p.xpgt"));
    assert_eq!(removed.text("OEBPS/style.css"), "p{}");
    let one = removed.text("OEBPS/one.xhtml");
    assert!(!one.contains("xpgt") && one.contains("style.css"));
}

#[test]
fn page_maps() {
    let map_type = "application/oebps-page-map+xml";
    let body = "a<div style=\"display:none;\"><a id=\"GBS.1.2\"/></div>b<a id=\"GBS.1.3\"></a>";
    let mut google = Epub::new();
    google
        .item(
            "map",
            "map.xml",
            map_type,
            "<p href=\"one.xhtml#GBS.1.2\"/>",
        )
        .spine_attributes("page-map=\"map\"")
        .file("OEBPS/one.xhtml", page("", body));
    let cleaned = clean(&google, only(|o| o.remove_gp_page_map = true));
    assert!(cleaned.text("OEBPS/one.xhtml").contains("<body>ab</body>"));
    assert!(!cleaned.has("OEBPS/map.xml"));
    assert!(cleaned.opf().contains("<spine toc=\"ncx\">"));

    let mut adobe = Epub::new();
    adobe.item("map", "map.xml", map_type, "<p href=\"one.xhtml\"/>");
    let cleaned = clean(&adobe, only(|o| o.remove_gp_page_map = true));
    assert!(!cleaned.report.changed);
    let cleaned = clean(&adobe, only(|o| o.remove_page_map = true));
    assert!(!cleaned.has("OEBPS/map.xml"));
}

#[test]
fn drm_meta_tags() {
    let mut book = Epub::new();
    book.file(
        "OEBPS/one.xhtml",
        page(
            "<meta name=\"Adept.expected.resource\" content=\"urn:x\"/>\n<meta name=\"adept.resource\" value=\"urn:x\"/>\n<meta name=\"author\" content=\"a\"/>\n",
            "",
        ),
    );
    let cleaned = clean(&book, only(|o| o.remove_drm_meta_tags = true));
    assert_eq!(
        cleaned.text("OEBPS/one.xhtml"),
        page("<meta name=\"author\" content=\"a\"/>\n", "")
    );
}

#[test]
fn legacy_jackets() {
    let old = page("", "<h1 class=\"calibrerescale2\">T</h1>");
    let new = page(
        "<meta name=\"calibre-content\" content=\"jacket\"/>",
        "<h1 class=\"calibrerescale2\">T</h1>",
    );
    let mut book = Epub::new();
    book.page("j1", "jacket.xhtml", old)
        .page("j2", "jacket2.xhtml", new)
        .file("OEBPS/toc.ncx", ncx(&["jacket.xhtml", "one.xhtml"]))
        .file(
            "OEBPS/one.xhtml",
            page("", "<a href=\"jacket.xhtml#x\">About</a>"),
        );
    let cleaned = clean(&book, only(|o| o.remove_legacy_jackets = true));
    assert!(!cleaned.has("OEBPS/jacket.xhtml"));
    assert!(cleaned.has("OEBPS/jacket2.xhtml"));
    assert!(cleaned.text("OEBPS/one.xhtml").contains("<a>About</a>"));
}

#[test]
fn broken_covers() {
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"><image xlink:href=\"no.jpg\"/></svg>";
    let mut book = Epub::new();
    book.page("c1", "c1.xhtml", page("", svg))
        .page("c2", "c2.xhtml", page("", "<img src=\"no.jpg\"/>text"))
        .page(
            "c3",
            "c3.xhtml",
            page("", "<img src=\"no.jpg\"/><img src=\"cover.jpg\"/>"),
        )
        .page(
            "c4",
            "c4.xhtml",
            page("", "<img src=\"data:image/png;base64,xx\"/>"),
        )
        .guide("cover", "c1.xhtml");
    let cleaned = clean(&book, only(|o| o.remove_broken_covers = true));
    assert!(!cleaned.has("OEBPS/c1.xhtml"));
    for kept in ["c2", "c3", "c4"] {
        assert!(cleaned.has(&format!("OEBPS/{kept}.xhtml")), "{kept}");
    }
}

#[test]
fn the_last_page_is_never_removed() {
    let mut book = Epub::new();
    let broken = page("", "<img src=\"no.jpg\"/>");
    book.file("OEBPS/one.xhtml", &broken)
        .file("OEBPS/two.xhtml", &broken);
    let cleaned = clean(&book, CleanUpOptions::default());
    assert!(cleaned.has("OEBPS/one.xhtml"));
    assert_eq!(cleaned.report.warnings.len(), 2);
}

#[test]
fn non_dc_metadata() {
    let mut book = Epub::new();
    book.metadata("<meta name=\"calibre:series\" content=\"S\"/>")
        .metadata("<!-- note -->")
        .metadata("<meta property=\"dcterms:modified\">2020-01-01T00:00:00Z</meta>")
        .metadata("<meta property=\"rendition:layout\">pre-paginated</meta>")
        .metadata("<meta refines=\"#uid\" property=\"identifier-type\">x</meta>");
    let cleaned = clean(&book, CleanUpOptions::default());
    for gone in ["calibre:series", "note", "identifier-type"] {
        assert!(!cleaned.opf().contains(gone), "{gone}");
    }
    for kept in ["dc:title", "dcterms:modified", "rendition:layout", "cover"] {
        assert!(cleaned.opf().contains(kept), "{kept}");
    }
    assert!(cleaned.has("OEBPS/cover.jpg"));
}

#[test]
fn encodings() {
    let mut latin =
        b"<html><head>\n<meta charset=\"windows-1252\"/>\n</head><body>caf\xe9</body></html>"
            .to_vec();
    let mut book = Epub::new();
    book.file("OEBPS/one.xhtml", &latin);
    let cleaned = clean(&book, only(|o| o.encode_html_utf8 = true));
    assert_eq!(
        cleaned.text("OEBPS/one.xhtml"),
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<html><head>\n</head><body>café</body></html>"
    );

    let span = b"<span>x</span>";
    let at = latin.len() - b"</body></html>".len();
    latin.splice(at..at, *span);
    book.file("OEBPS/one.xhtml", &latin);
    let cleaned = clean(&book, only(|o| o.strip_spans = true));
    assert_eq!(
        cleaned.text("OEBPS/one.xhtml"),
        "<html><head>\n<meta charset=\"utf-8\"/>\n</head><body>caféx</body></html>"
    );
}

#[test]
fn unclear_encoding_is_left_alone() {
    let mut book = Epub::new();
    let bytes = b"<html><body><span>\xe9</span></body></html>";
    book.file("OEBPS/one.xhtml", bytes);
    let cleaned = clean(&book, CleanUpOptions::default());
    let file = cleaned.files.iter().find(|(n, _)| n == "OEBPS/one.xhtml");
    assert_eq!(file.unwrap().1, bytes);
    assert!(!cleaned.report.warnings.is_empty());
}

fn encryption(algorithm: &str, file: &str) -> String {
    format!("<encryption xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\" xmlns:enc=\"http://www.w3.org/2001/04/xmlenc#\">\n<enc:EncryptedData><enc:EncryptionMethod Algorithm=\"{algorithm}\"/><enc:CipherData><enc:CipherReference URI=\"{file}\"/></enc:CipherData></enc:EncryptedData>\n</encryption>")
}

#[test]
fn embedded_fonts() {
    let mut book = Epub::new();
    book.item("f1", "f/a%20b.ttf", "application/x-font-ttf", "x")
        .file("OEBPS/f/a%20b.ttf", "x")
        .file("OEBPS/f/a b.ttf", "x")
        .item("f2", "c.woff", "application/font-woff", "x")
        .file(
            "OEBPS/style.css",
            "@font-face { font-family: X; src: url('f/a b.ttf') }\np { font-family: X }",
        )
        .file(
            "OEBPS/one.xhtml",
            page(
                "<style>@font-face{src:url(c.woff)}\nb{}</style>",
                "@font-face{}",
            ),
        )
        .file(
            "META-INF/encryption.xml",
            encryption("http://www.idpf.org/2008/embedding", "OEBPS/f/a%20b.ttf"),
        );
    let cleaned = clean(&book, only(|o| o.remove_embedded_fonts = true));
    assert!(!cleaned.files.iter().any(|(n, _)| n.ends_with("ttf")));
    assert!(!cleaned.has("OEBPS/c.woff"));
    assert!(!cleaned.has("META-INF/encryption.xml"));
    assert_eq!(cleaned.text("OEBPS/style.css"), "p { font-family: X }");
    assert_eq!(
        cleaned.text("OEBPS/one.xhtml"),
        page("<style>b{}</style>", "@font-face{}")
    );
}

#[test]
fn javascript() {
    let head = "<script type=\"text/javascript\">if (a < b) {}</script>\n<script src=\"a.js\"/>\n<script type=\"application/ld+json\">{}</script>\n";
    let mut book = Epub::new();
    book.version3()
        .item("js", "a.js", "text/javascript", "x")
        .entry(
            "s",
            "s.xhtml",
            "media-type=\"application/xhtml+xml\" properties=\"svg scripted\"",
        )
        .file(
            "OEBPS/s.xhtml",
            page("<script>x</script>\n", "<svg/><p>t</p>"),
        )
        .file("OEBPS/one.xhtml", page(head, ""));
    let cleaned = clean(&book, only(|o| o.remove_javascript = true));
    assert_eq!(
        cleaned.text("OEBPS/one.xhtml"),
        page("<script type=\"application/ld+json\">{}</script>\n", "")
    );
    assert!(!cleaned.has("OEBPS/a.js"));
    assert!(cleaned.opf().contains("properties=\"svg\""));
}

#[test]
fn punctuation() {
    let body = "<p title=\"it's\">\"It's <code>'x' -- \"y\"</code>\" -- ok...</p><pre>\"a\"</pre><p dir=\"rtl\">اس نے کہا: \"ہاں\"... 'اچھا' -- خدا حافظ۔</p>";
    let expected = "<p title=\"it's\">“It’s <code>'x' -- \"y\"</code>” — ok…</p><pre>\"a\"</pre><p dir=\"rtl\">اس نے کہا: \"ہاں\"... 'اچھا' -- خدا حافظ۔</p>";
    let mut book = Epub::new();
    book.file("OEBPS/one.xhtml", page("", body));
    let cleaned = clean(&book, only(|o| o.smarten_punctuation = true));
    assert_eq!(cleaned.text("OEBPS/one.xhtml"), page("", expected));
}

#[test]
fn kobo() {
    let head = "<!-- kobo-style -->\n<script type=\"text/javascript\" src=\"../js/kobo.js\"/>\n<style type=\"text/css\" id=\"koboSpanStyle\">.koboSpan{}</style>\n<link rel=\"stylesheet\" href=\"css/kobo.css\"/>\n";
    let body = "<p><span class=\"koboSpan\" id=\"kobo.1.1\">One <span class=\"k\">two</span>.</span><a id=\"x\"></a></p>";
    let mut book = Epub::new();
    book.file("OEBPS/one.xhtml", page(head, body))
        .item("k", "css/kobo.css", "text/css", "x")
        .file("rights.xml", "<r/>");
    let cleaned = clean(&book, only(|o| o.strip_kobo = true));
    assert_eq!(
        cleaned.text("OEBPS/one.xhtml"),
        page(
            "",
            "<p>One <span class=\"k\">two</span>.<a id=\"x\"></a></p>"
        )
    );
    assert!(!cleaned.has("rights.xml") && !cleaned.has("OEBPS/css/kobo.css"));
}

#[test]
fn leftovers_of_other_programs() {
    let mut book = Epub::new();
    book.file("iTunesMetadata.plist", "x")
        .file("iTunesArtwork", "x")
        .file("META-INF/calibre_bookmarks.txt", "x")
        .file("OEBPS/.DS_Store", "x")
        .file("OEBPS/Thumbs.db", "x")
        .file("__MACOSX/OEBPS/._one.xhtml", "x");
    let cleaned = clean(&book, CleanUpOptions::default());
    assert_eq!(cleaned.files.len(), Epub::new().files.len() + 3);
    assert_eq!(
        changed_files(&cleaned, Action::RemoveItunesFiles),
        ["iTunesArtwork", "iTunesMetadata.plist"]
    );
    assert_eq!(changed_files(&cleaned, Action::RemoveOsArtifacts).len(), 3);
}

#[test]
fn unused_images() {
    let mut book = Epub::new();
    let pictures = ["a", "b b", "c", "d", "e", "f", "unused"];
    for (i, name) in pictures.iter().enumerate() {
        let href = format!("i/{}.png", name.replace(' ', "%20"));
        book.entry(&format!("i{i}"), &href, "media-type=\"image/png\"")
            .file(&format!("OEBPS/i/{name}.png"), "x");
    }
    book.file(
        "OEBPS/one.xhtml",
        page(
            "<style>p{background:url(i/c.png)}</style>",
            "<img src=\"i/A.png\"/><a href=\"i/b%20b.png\">b</a><p style=\"background: url('i/d.png')\"/>",
        ),
    )
    .file("OEBPS/style.css", "p { background: url(i/e.png) }")
    .item(
        "s",
        "s.svg",
        "image/svg+xml",
        "<svg xmlns:x=\"x\"><image x:href=\"i/f.png\"/></svg>",
    )
    .file("OEBPS/two.xhtml", page("", "<img src=\"s.svg\"/>"));
    let cleaned = clean(&book, only(|o| o.remove_unused_images = true));
    assert_eq!(
        changed_files(&cleaned, Action::RemoveUnusedImages),
        ["OEBPS/content.opf", "OEBPS/i/unused.png"]
    );
}

#[test]
fn everything_at_once_and_again() {
    let mut book = with_page_template();
    book.file("iTunesArtwork", "x")
        .file("OEBPS/loose.png", "x")
        .item("f", "f.otf", "font/otf", "x")
        .file(
            "OEBPS/two.xhtml",
            page(
                "<script>x</script>",
                "<p><span>\"Hi,\"</span> he said.</p><p>سلام \"دنیا\"</p>",
            ),
        );
    let cleaned = clean(&book, CleanUpOptions::default());
    assert_eq!(cleaned.report.actions.len(), 20);
    assert!(!cleaned.has("OEBPS/loose.png"));

    let mut again = Epub::new();
    again.files.clear();
    for (name, content) in cleaned.files.iter().filter(|(n, _)| n != "mimetype") {
        again.file(name, content);
    }
    let second = clean(&again, CleanUpOptions::default());
    assert!(!second.report.changed, "{:?}", second.report);
}

#[test]
fn drm_is_refused() {
    let mut book = Epub::new();
    let aes = "http://www.w3.org/2001/04/xmlenc#aes128-cbc";
    book.file(
        "META-INF/encryption.xml",
        encryption(aes, "OEBPS/one.xhtml"),
    );
    assert!(matches!(
        clean_up(&book.bytes()),
        Err(EpubError::DrmProtected { .. })
    ));
    book.file("META-INF/encryption.xml", "garbage");
    assert!(matches!(
        clean_up(&book.bytes()),
        Err(EpubError::InvalidEpub { .. })
    ));
}

#[test]
fn bad_files_give_errors_and_no_output() {
    assert!(matches!(clean_up(b"hello"), Err(EpubError::NotAZip { .. })));
    assert!(matches!(clean_up(b""), Err(EpubError::NotAZip { .. })));

    let bytes = Epub::new().bytes();
    assert!(clean_up(&bytes[..bytes.len() / 2]).is_err());

    let empty = zip_files(&[("a.txt".into(), b"x".to_vec())]);
    assert!(matches!(
        clean_up(&empty),
        Err(EpubError::InvalidEpub { .. })
    ));

    let mut unsafe_path = Epub::new();
    unsafe_path.file("../evil", "x");
    assert!(matches!(
        clean_up(&unsafe_path.bytes()),
        Err(EpubError::UnsafePath { .. })
    ));

    let mut damaged = Epub::new();
    damaged.file("OEBPS/z.bin", "unique content that is stored");
    let mut bytes = damaged.bytes();
    let name = b"OEBPS/z.bin";
    let at = bytes.windows(name.len()).position(|w| w == name).unwrap() + name.len() + 3;
    bytes[at] ^= 0xff;
    assert!(matches!(
        clean_up(&bytes),
        Err(EpubError::CorruptFile { .. })
    ));

    let missing = clean_up_book(
        Path::new("/nonexistent/a.epub").into(),
        Path::new("/nonexistent/b.epub").into(),
        CleanUpOptions::default(),
    );
    assert!(matches!(missing, Err(EpubError::Io { .. })));
}
