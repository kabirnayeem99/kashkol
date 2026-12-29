use kashkol_library::{DetailsChange, Library};
use kashkol_web::{Error, Settings, WebServer};
use md5::{Digest, Md5};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;

const PASSWORD: &str = "پاس word";
const BASIC: &str = "Authorization: Basic a2FzaGtvbDrZvtin2LMgd29yZA==";

fn epub(path: &Path, title: &str, author: &str, rtl: bool, encrypted: bool) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let direction = if rtl {
        " page-progression-direction=\"rtl\""
    } else {
        ""
    };
    let opf = format!(
        "<?xml version=\"1.0\"?><package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\">\
         <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{title}</dc:title>\
         <dc:creator>{author}</dc:creator><dc:language>ur</dc:language></metadata><manifest>\
         <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\
         <item id=\"a\" href=\"Text/%D8%A8%D8%A7%D8%A8.xhtml\" media-type=\"application/xhtml+xml\"/>\
         <item id=\"b\" href=\"Text/two.xhtml\" media-type=\"application/xhtml+xml\"/>\
         <item id=\"js\" href=\"a.js\" media-type=\"application/javascript\"/>\
         </manifest><spine{direction}><itemref idref=\"a\"/><itemref idref=\"b\"/></spine></package>"
    );
    let container = "<?xml version=\"1.0\"?><container version=\"1.0\" \
        xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles>\
        <rootfile full-path=\"OPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\
        </rootfiles></container>";
    let page = |body: &str| {
        format!(
            "<?xml version=\"1.0\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>x</title></head><body>{body}</body></html>"
        )
    };
    let nav = page(
        "<nav xmlns:epub=\"http://www.idpf.org/2007/ops\" epub:type=\"toc\"><ol>\
         <li><a href=\"Text/%D8%A8%D8%A7%D8%A8.xhtml\">پہلا &amp; باب</a><ol><li>\
         <a href=\"Text/two.xhtml#s\">دوسرا</a></li></ol></li></ol></nav>",
    );
    let mut files = vec![
        ("mimetype", "application/epub+zip".to_owned()),
        ("META-INF/container.xml", container.to_owned()),
        ("OPS/content.opf", opf),
        ("OPS/nav.xhtml", nav),
        ("OPS/Text/باب.xhtml", page("<p>متن</p>")),
        ("OPS/Text/two.xhtml", page("<p id=\"s\">two</p>")),
        ("OPS/a.js", "alert(1)".to_owned()),
    ];
    if encrypted {
        files.push((
            "META-INF/encryption.xml",
            "<encryption xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><EncryptedData>\
             <EncryptionMethod Algorithm=\"http://www.w3.org/2001/04/xmlenc#aes128-cbc\"/>\
             </EncryptedData></encryption>"
                .to_owned(),
        ));
    }
    for (i, (name, content)) in files.into_iter().enumerate() {
        let method = if i == 0 {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method);
        zip.start_file(name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(width, height, image::Rgb([90, 40, 20]));
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

struct Fixture {
    server: WebServer,
    library: Library,
    urdu: i64,
    pdf: i64,
    _dir: TempDir,
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            let (n, v) = l.split_once(": ")?;
            n.eq_ignore_ascii_case(name).then_some(v)
        })
    }

    fn text(&self) -> &str {
        std::str::from_utf8(&self.body).unwrap()
    }
}

fn start(library: &Library) -> WebServer {
    let settings = Settings {
        address: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        password: PASSWORD.into(),
        ..Settings::default()
    };
    WebServer::start(library.clone(), settings).unwrap()
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| -> PathBuf { dir.path().join(name) };
        let library = Library::create(file("library")).unwrap();
        epub(&file("u.epub"), "انتخابِ غالبؔ", "مرزا غالب", true, false);
        let urdu = library.add(file("u.epub")).unwrap().book_id;
        library
            .update(
                urdu,
                DetailsChange {
                    tags: Some(vec!["شاعری & غزل/نظم".into()]),
                    series: Some("دیوان \"بڑا\"".into()),
                    series_index: Some(2.0),
                    description: Some("<p onclick=\"x\">نیا<script>bad()</script></p>".into()),
                    ..DetailsChange::default()
                },
            )
            .unwrap();
        library.set_cover(urdu, Some(jpeg(900, 1350))).unwrap();
        fs::write(
            file("Plain <&> Paper.pdf"),
            format!("%PDF-1.4\n{}", "x".repeat(91)),
        )
        .unwrap();
        let pdf = library.add(file("Plain <&> Paper.pdf")).unwrap().book_id;
        epub(&file("d.epub"), "Locked", "Someone", false, true);
        library.add(file("d.epub")).unwrap();
        Self {
            server: start(&library),
            library,
            urdu,
            pdf,
            _dir: dir,
        }
    }

    fn raw(&self, data: &[u8]) -> Option<Reply> {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.server.port())).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let _ = stream.write_all(data);
        let mut all = Vec::new();
        let _ = stream.read_to_end(&mut all);
        let split = all.windows(4).position(|w| w == b"\r\n\r\n")?;
        let head = String::from_utf8_lossy(&all[..split]).into_owned();
        Some(Reply {
            status: head.split(' ').nth(1)?.parse().ok()?,
            head,
            body: all[split + 4..].to_vec(),
        })
    }

    fn request(&self, method: &str, target: &str, headers: &[&str]) -> Reply {
        let mut text = format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
        for header in headers {
            text += header;
            text += "\r\n";
        }
        self.raw((text + "\r\n").as_bytes()).unwrap()
    }

    fn get(&self, target: &str) -> Reply {
        self.request("GET", target, &[BASIC])
    }

    fn page(&self, target: &str) -> String {
        let reply = self.get(target);
        assert_eq!(reply.status, 200, "{target}");
        reply.text().to_owned()
    }

    fn file_id(&self, book: i64) -> i64 {
        self.library.book(book).unwrap().files[0].id
    }
}

fn md5(text: &str) -> String {
    Md5::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn digest(challenge: &str, password: &str, method: &str, uri: &str) -> String {
    let nonce = challenge
        .split("nonce=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let ha1 = md5(&format!("kashkol:Kashkol:{password}"));
    let response = md5(&format!(
        "{ha1}:{nonce}:00000001:abc:auth:{}",
        md5(&format!("{method}:{uri}"))
    ));
    format!(
        "Authorization: Digest username=\"kashkol\", realm=\"Kashkol\", nonce=\"{nonce}\", uri=\"{uri}\", \
         qop=auth, nc=00000001, cnonce=\"abc\", response=\"{response}\""
    )
}

#[test]
fn passwords() {
    let f = Fixture::new();
    let refused = f.request("GET", "/", &[]);
    assert_eq!(refused.status, 401);
    let challenge = refused.header("WWW-Authenticate").unwrap().to_owned();
    assert!(challenge.starts_with("Digest "), "{challenge}");
    assert!(refused.head.contains("WWW-Authenticate: Basic"));
    assert!(!refused.text().contains("غالب"));

    let right = digest(&challenge, PASSWORD, "GET", "/opds?x=1");
    assert_eq!(f.request("GET", "/opds?x=1", &[&right]).status, 200);
    // Signed for another address
    assert_eq!(f.request("GET", "/", &[&right]).status, 401);
    let old = digest("nonce=\"1.abc\"", PASSWORD, "GET", "/");
    let stale = f.request("GET", "/", &[&old]);
    assert!(stale
        .header("WWW-Authenticate")
        .unwrap()
        .contains("stale=true"));
    assert_eq!(f.get("/").status, 200);

    let began = Instant::now();
    for _ in 0..10 {
        let wrong = digest(&challenge, "guess", "GET", "/");
        assert_eq!(f.request("GET", "/", &[&wrong]).status, 401);
    }
    assert!(began.elapsed() > Duration::from_secs(4), "no pause");
    let locked = f.get("/");
    assert_eq!(locked.status, 429);
    assert!(locked.header("Retry-After").is_some());
}

#[test]
fn what_cannot_be_asked() {
    let f = Fixture::new();
    for method in ["POST", "PUT", "DELETE", "OPTIONS", "PROPFIND"] {
        let reply = f.request(method, "/", &[BASIC]);
        assert_eq!(reply.status, 405, "{method}");
        assert_eq!(reply.header("Allow"), Some("GET, HEAD"));
    }
    let big = format!("Content-Length: {}", 1 << 20);
    let mut post = format!("POST / HTTP/1.1\r\n{big}\r\n\r\n").into_bytes();
    post.resize(post.len() + (100 << 10), b'x');
    assert_eq!(f.raw(&post).unwrap().status, 405);

    let long = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(20_000));
    assert!(matches!(f.raw(long.as_bytes()).unwrap().status, 414 | 431));
    let many = format!("GET / HTTP/1.1\r\n{}\r\n", "A: b\r\n".repeat(200));
    assert_eq!(f.raw(many.as_bytes()).unwrap().status, 431);
    let huge = format!("GET / HTTP/1.1\r\nA: {}\r\n\r\n", "b".repeat(40_000));
    assert_eq!(f.raw(huge.as_bytes()).unwrap().status, 431);
    for bad in [
        "nonsense\r\n\r\n",
        "GET /\r\n\r\n",
        "GET http://x/ HTTP/1.1\r\n\r\n",
        "GET / HTTP/1.1\r\nno colon\r\n\r\n",
        "GET / HTTP/1.1\r\nHost: a.local\r\nHost: b.local\r\n\r\n",
    ] {
        assert_eq!(f.raw(bad.as_bytes()).unwrap().status, 400, "{bad:?}");
    }
    assert_eq!(f.raw(b"GET / HTTP/2.0\r\n\r\n").unwrap().status, 505);
    assert!(f.raw(b"\xff\xfe\r\n\r\n").is_some());
    // Hangs up in the middle
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, f.server.port())).unwrap();
    (&stream).write_all(b"GET / HT").unwrap();
    stream.shutdown(Shutdown::Both).unwrap();
    assert_eq!(f.get("/").status, 200, "still answering");

    let other =
        f.raw(format!("GET / HTTP/1.1\r\nHost: evil.example.com\r\n{BASIC}\r\n\r\n").as_bytes());
    assert_eq!(other.unwrap().status, 421);
}

#[test]
fn the_scripts_come_without_their_types() {
    let f = Fixture::new();
    for (name, holds) in [("app", "requestSubmit"), ("reader", "localStorage")] {
        let answer = f.get(&format!("/static/{name}.js"));
        assert_eq!(answer.status, 200);
        let text = String::from_utf8_lossy(&answer.body);
        assert!(text.contains(holds), "{name}");
        for typed in ["interface ", "readonly ", ": string", ": unknown"] {
            assert!(!text.contains(typed), "{name}: {typed}");
        }
        assert_eq!(f.get(&format!("/static/{name}.ts")).status, 404);
    }
}

#[test]
fn no_way_to_other_files() {
    let f = Fixture::new();
    let (book, file) = (f.urdu, f.file_id(f.urdu));
    let pdf = f.file_id(f.pdf);
    for target in [
        "/../../etc/passwd".to_owned(),
        "/static/../Cargo.toml".to_owned(),
        "/static/%2e%2e%2fCargo.toml".to_owned(),
        "/.library/library.db".to_owned(),
        format!("/get/{book}/{pdf}/x"),
        format!("/get/{book}/999/x"),
        format!("/get/999/{file}/x"),
        format!("/view/{book}/{file}/x"),
        "/cover/999".to_owned(),
        format!("/cover/{}", f.pdf),
        format!("/content/{book}/{file}/../../../etc/passwd"),
        format!("/content/{book}/{file}/%2e%2e%2f%2e%2e%2fetc%2fpasswd"),
        format!("/content/{book}/{file}//etc/passwd"),
        format!("/content/{book}/{file}/OPS/a.js"),
        format!("/content/{book}/{file}/OPS/content.opf"),
        format!("/content/{book}/{file}/META-INF/container.xml"),
        format!("/content/{}/{pdf}/x.html", f.pdf),
        "/book/abc".to_owned(),
        "/by/nothing?v=x".to_owned(),
    ] {
        assert_eq!(f.get(&target).status, 404, "{target}");
    }
}

#[test]
fn pages_and_reading() {
    let f = Fixture::new();
    let id = f.urdu;
    let home = f.get("/");
    assert!(home.text().contains("dir=\"auto\">انتخابِ غالبؔ"));
    assert!(home.text().contains("Plain &lt;&amp;&gt; Paper"));
    assert_eq!(home.header("X-Frame-Options"), Some("DENY"));
    assert_eq!(home.header("X-Content-Type-Options"), Some("nosniff"));
    assert!(home
        .header("Content-Security-Policy")
        .unwrap()
        .contains("default-src 'none'"));
    assert!(home.header("Access-Control-Allow-Origin").is_none());

    assert!(f
        .page("/?q=%D8%BA%D8%A7%D9%84%D8%A8&sort=added")
        .contains("1 book<"));
    assert!(f.page("/?q=nothing+here").contains("0 books"));
    assert!(f.page("/authors").contains("مرزا غالب"));
    assert!(f.page("/languages").contains(">Urdu<"));
    let tags = f.page("/tags");
    let link = tags.split("href=\"/by/tag?v=").nth(1).unwrap();
    let link = format!("/by/tag?v={}", link.split('"').next().unwrap());
    assert!(f.page(&link).contains(&format!("/book/{id}\"")), "{link}");

    let book = f.page(&format!("/book/{id}"));
    assert!(book.contains("<p>نیا</p>") && !book.contains("bad()") && !book.contains("onclick"));
    assert!(book.contains(&format!("/read/{id}/")));
    assert!(book.contains("Download EPUB"));

    let file = f.file_id(id);
    let reader = f.page(&format!("/read/{id}/{file}"));
    assert!(reader.contains("sandbox=\"allow-same-origin\""));
    assert!(reader.contains("\"rtl\":true"));
    assert!(
        reader.contains("[\"پہلا & باب\",\"OPS/Text/باب.xhtml\",null,0]"),
        "{reader}"
    );
    assert!(reader.contains("[\"دوسرا\",\"OPS/Text/two.xhtml\",\"s\",1]"));
    let page = f.get(&format!(
        "/content/{id}/{file}/OPS/Text/%D8%A8%D8%A7%D8%A8.xhtml"
    ));
    assert_eq!(page.header("Content-Type"), Some("application/xhtml+xml"));
    let policy = page.header("Content-Security-Policy").unwrap();
    assert!(policy.contains("script-src 'none'") && policy.contains("sandbox allow-same-origin"));
    assert!(!policy.contains("allow-scripts"));
    assert_eq!(page.header("X-Frame-Options"), Some("SAMEORIGIN"));
    assert!(page.text().contains("متن"));

    let locked = f
        .library
        .book_by_title("Locked", &["Someone".into()])
        .unwrap()
        .unwrap();
    let file = locked.files[0].id;
    assert!(f
        .page(&format!("/read/{}/{file}", locked.id))
        .contains("protected by DRM"));
    assert_eq!(
        f.get(&format!("/content/{}/{file}/OPS/Text/two.xhtml", locked.id))
            .status,
        404
    );
}

/// The sorting a list page shows as chosen
fn shown_sort(reply: &Reply) -> &str {
    let (before, _) = reply.text().split_once("\" selected>").unwrap();
    before.rsplit('"').next().unwrap()
}

/// The `name=value` a browser would send back
fn kept_cookie(reply: &Reply) -> Option<&str> {
    reply.header("Set-Cookie")?.split(';').next()
}

#[test]
fn sorting_is_remembered() {
    let f = Fixture::new();
    let with = |target: &str, cookies: &str| {
        f.request("GET", target, &[BASIC, &format!("Cookie: {cookies}")])
    };
    let first = f.get("/");
    assert_eq!(shown_sort(&first), "title");
    assert_eq!(first.header("Set-Cookie"), None);
    assert_eq!(first.header("Cache-Control"), Some("private, no-store"));

    let chosen = f.get("/?sort=added");
    assert_eq!(
        chosen.header("Set-Cookie"),
        Some("kashkol_sort=added; Path=/; Max-Age=31536000; SameSite=Lax; HttpOnly")
    );
    let cookie = kept_cookie(&chosen).unwrap().to_owned();
    // Each request is a connection of its own
    for target in ["/", "/?q=", "/?page=1", "/by/language?v=ur"] {
        let reply = with(target, &cookie);
        assert_eq!(shown_sort(&reply), "added", "{target}");
        assert_eq!(reply.header("Set-Cookie"), None, "{target}");
    }
    assert_eq!(
        shown_sort(&with("/", &format!("a=1; {cookie}; b=2"))),
        "added"
    );

    // The address goes before the cookie, and is remembered in turn
    let other = with("/?sort=author", &cookie);
    assert_eq!(shown_sort(&other), "author");
    assert_eq!(kept_cookie(&other), Some("kashkol_sort=author"));
}

#[test]
fn broken_sorting_is_ignored() {
    let f = Fixture::new();
    let long = format!("a={}; kashkol_sort=added", "b".repeat(9000));
    for cookies in [
        "kashkol_sort=",
        "kashkol_sort=nothing",
        "kashkol_sort=Added",
        "kashkol_sort=\"added\"",
        "kashkol_sort =added",
        "xkashkol_sort=added",
        "kashkol_sort",
        "kashkol_series_sort=added",
        "=;;;=",
        &long,
    ] {
        let reply = f.request("GET", "/", &[BASIC, &format!("Cookie: {cookies}")]);
        assert_eq!(
            (reply.status, shown_sort(&reply)),
            (200, "title"),
            "{cookies}"
        );
        assert!(!reply.text().contains("nothing"), "{cookies}");
    }
    for target in ["/?sort=", "/?sort=%3Cx%3E", "/?sort=title%3B+Path%3D%2Fx"] {
        let reply = f.request("GET", target, &[BASIC, "Cookie: kashkol_sort=rating"]);
        assert_eq!(shown_sort(&reply), "rating", "{target}");
        assert_eq!(reply.header("Set-Cookie"), None, "{target}");
    }
}

#[test]
fn series_keep_a_sorting_of_their_own() {
    let f = Fixture::new();
    let series = "/by/series?v=%D8%AF%DB%8C%D9%88%D8%A7%D9%86+%22%D8%A8%DA%91%D8%A7%22";
    let with = |target: &str, cookies: &str| {
        f.request("GET", target, &[BASIC, &format!("Cookie: {cookies}")])
    };
    assert_eq!(shown_sort(&with(series, "kashkol_sort=added")), "series");
    let chosen = f.get(&format!("{series}&sort=rating"));
    assert_eq!(kept_cookie(&chosen), Some("kashkol_series_sort=rating"));
    let both = "kashkol_sort=added; kashkol_series_sort=rating";
    assert_eq!(shown_sort(&with(series, both)), "rating");
    assert_eq!(shown_sort(&with("/", both)), "added");
    assert_eq!(
        shown_sort(&with("/", "kashkol_series_sort=rating")),
        "title"
    );
}

#[test]
fn downloads() {
    let f = Fixture::new();
    let (id, file) = (f.pdf, f.file_id(f.pdf));
    let whole = f.get(&format!("/get/{id}/{file}/x.pdf"));
    assert_eq!(whole.status, 200);
    assert_eq!(whole.body.len(), 100);
    assert_eq!(whole.header("Content-Type"), Some("application/pdf"));
    assert!(whole
        .header("Content-Disposition")
        .unwrap()
        .starts_with("attachment; filename=\"Plain <&> Paper.pdf\""));
    let urdu = f.get(&format!("/get/{}/{}/x", f.urdu, f.file_id(f.urdu)));
    assert!(urdu
        .header("Content-Disposition")
        .unwrap()
        .contains("filename*=UTF-8''%D8%A7%D9%86"));

    let view = format!("/view/{id}/{file}/x.pdf");
    let head = f.request("HEAD", &view, &[BASIC]);
    assert_eq!((head.status, head.body.len()), (200, 0));
    assert_eq!(head.header("Content-Length"), Some("100"));
    assert_eq!(head.header("Accept-Ranges"), Some("bytes"));
    assert!(head
        .header("Content-Disposition")
        .unwrap()
        .starts_with("inline"));

    let part = f.request("GET", &view, &[BASIC, "Range: bytes=0-7"]);
    assert_eq!((part.status, part.text()), (206, "%PDF-1.4"));
    assert_eq!(part.header("Content-Range"), Some("bytes 0-7/100"));
    let end = f.request("GET", &view, &[BASIC, "Range: bytes=-2"]);
    assert_eq!((end.status, end.text()), (206, "xx"));
    assert_eq!(
        f.request("GET", &view, &[BASIC, "Range: bytes=200-"])
            .status,
        416
    );
    let changed = f.request(
        "GET",
        &view,
        &[BASIC, "Range: bytes=0-7", "If-Range: \"old\""],
    );
    assert_eq!(changed.status, 200);

    let book = f.library.book(id).unwrap();
    fs::remove_file(&book.files[0].path).unwrap();
    assert_eq!(f.get(&view).status, 404);
    assert!(!f.page("/opds/titles").contains(&format!("/get/{id}/")));
}

#[test]
fn covers() {
    let f = Fixture::new();
    let small = f.get(&format!("/thumb/{}", f.urdu));
    assert_eq!(small.header("Content-Type"), Some("image/jpeg"));
    let picture = image::load_from_memory(&small.body).unwrap();
    assert_eq!((picture.width(), picture.height()), (300, 450));
    assert!(small
        .header("Cache-Control")
        .unwrap()
        .starts_with("private"));
    let tag = format!("If-None-Match: {}", small.header("ETag").unwrap());
    let again = f.request("GET", &format!("/thumb/{}", f.urdu), &[BASIC, &tag]);
    assert_eq!((again.status, again.body.len()), (304, 0));
    let full = f.get(&format!("/cover/{}", f.urdu));
    assert_eq!(image::load_from_memory(&full.body).unwrap().width(), 900);
    let covers = fs::read_dir(f.library.folder().join(".library/covers")).unwrap();
    assert_eq!(covers.count(), 1, "nothing written into the library");
}

#[test]
fn catalogue_is_well_formed() {
    let f = Fixture::new();
    let mut seen = vec![
        "/opds".to_owned(),
        "/opds/search?q=%D8%BA%D8%A7%D9%84%D8%A8+%26".into(),
    ];
    let mut i = 0;
    let mut acquisitions = 0;
    while i < seen.len() {
        let reply = f.get(&seen[i]);
        assert_eq!(reply.status, 200, "{}", seen[i]);
        assert!(reply.header("Content-Type").unwrap().contains("xml"));
        let xml = roxmltree::Document::parse(reply.text())
            .unwrap_or_else(|e| panic!("{}: {e}\n{}", seen[i], reply.text()));
        for link in xml
            .descendants()
            .filter(|n| n.has_tag_name(("http://www.w3.org/2005/Atom", "link")))
        {
            let href = link.attribute("href").unwrap();
            let rel = link.attribute("rel").unwrap();
            if rel.ends_with("acquisition") {
                acquisitions += 1;
                assert_eq!(f.request("HEAD", href, &[BASIC]).status, 200, "{href}");
            } else if !href.contains('{')
                && !seen.iter().any(|s| s == href)
                && !rel.contains("image")
            {
                seen.push(href.to_owned());
            }
        }
        i += 1;
    }
    assert!(seen.len() > 12, "{seen:?}");
    assert!(acquisitions > 3);
    let titles = f.page("/opds/titles");
    assert!(titles.contains("<title>انتخابِ غالبؔ</title>"));
    assert!(titles.contains("type=\"application/epub+zip\""));
    assert!(titles.contains("urn:uuid:"));
    assert!(titles.contains("Series: دیوان"));
}

#[test]
fn long_lists_come_in_pages() {
    let f = Fixture::new();
    for i in 0..60 {
        let path = f._dir.path().join(format!("Book {i:02} - A.pdf"));
        fs::write(&path, format!("%PDF {i}")).unwrap();
        f.library.add(path).unwrap();
    }
    let first = f.page("/opds/titles?page=1");
    assert!(first.contains("rel=\"next\" href=\"/opds/titles?page=2\""));
    assert!(!first.contains("rel=\"previous\""));
    let second = f.page("/opds/titles?page=2");
    assert!(second.contains("rel=\"previous\" href=\"/opds/titles?page=1\""));
    assert_eq!(second.matches("<entry>").count(), 13);
    assert!(f.page("/").contains("Page 1 of 2"));
}

#[test]
fn starting_and_stopping() {
    let f = Fixture::new();
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let settings = |port, password: &str| Settings {
        address: Ipv4Addr::LOCALHOST.into(),
        port,
        password: password.into(),
        ..Settings::default()
    };
    let refused = WebServer::start(f.library.clone(), settings(port, "x"))
        .err()
        .unwrap();
    assert!(
        matches!(refused, Error::PortInUse(p) if p == port),
        "{refused}"
    );
    let refused = WebServer::start(f.library.clone(), settings(f.server.port(), "x"));
    assert!(matches!(refused, Err(Error::PortInUse(_))));
    assert!(matches!(
        WebServer::start(f.library.clone(), settings(0, "")),
        Err(Error::NoPassword)
    ));

    let server = start(&f.library);
    let port = server.port();
    // One connection that says nothing must not hold up stopping
    let _idle = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let began = Instant::now();
    drop(server);
    assert!(began.elapsed() < Duration::from_secs(2));
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    WebServer::start(f.library.clone(), settings(port, "x")).unwrap();
}
