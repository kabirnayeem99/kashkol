//! Against a fake Wikipedia on this machine, over real TLS.

use super::*;
use flate2::{write::GzEncoder, Compression};
use rcgen::{CertificateParams, KeyPair};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{Read, Write};
use std::net::TcpListener;

struct Server {
    port: u16,
    root: rustls::pki_types::CertificateDer<'static>,
    requests: Arc<Mutex<Vec<String>>>,
}

/// Answers each request with what `reply` makes of it; `None` never answers
fn server_dated(
    from_year: i32,
    to_year: i32,
    reply: impl Fn(&str) -> Option<Vec<u8>> + Send + 'static,
) -> Server {
    let key = KeyPair::generate().unwrap();
    let names = ["en", "bn", "ur"].map(|l| format!("{l}.wikipedia.org"));
    let mut params = CertificateParams::new(names.to_vec()).unwrap();
    params.not_before = rcgen::date_time_ymd(from_year, 1, 1);
    params.not_after = rcgen::date_time_ymd(to_year, 1, 1);
    let root = params.self_signed(&key).unwrap().der().clone();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
    let config = ServerConfig::builder_with_provider(Arc::new(super::provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![root.clone()], key)
        .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    std::thread::spawn(move || {
        let mut unanswered = Vec::new();
        for stream in listener.incoming() {
            let session = ServerConnection::new(config.clone()).unwrap();
            let mut tls = StreamOwned::new(session, stream.unwrap());
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") && tls.read(&mut byte).is_ok_and(|n| n == 1) {
                request.push(byte[0]);
            }
            if request.is_empty() {
                continue;
            }
            let request = String::from_utf8(request).unwrap();
            seen.lock().unwrap().push(request.clone());
            match reply(&request) {
                Some(bytes) => {
                    let _ = tls.write_all(&bytes);
                    tls.conn.send_close_notify();
                    let _ = tls.flush();
                }
                None => unanswered.push(tls),
            }
        }
    });
    Server {
        port,
        root,
        requests,
    }
}

fn server(reply: impl Fn(&str) -> Option<Vec<u8>> + Send + 'static) -> Server {
    server_dated(2025, 2100, reply)
}

impl Server {
    fn client(&self) -> Wikipedia {
        let mut roots = RootCertStore::empty();
        roots.add(self.root.clone()).unwrap();
        Wikipedia {
            tls: tls(roots),
            test_server: Some(self.port),
            timeout: Duration::from_secs(5),
            online: || true,
            ..Wikipedia::new("1.0")
        }
    }

    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

fn ok(body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn chunked_gzip(body: &str) -> Vec<u8> {
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(body.as_bytes()).unwrap();
    let gzip = gzip.finish().unwrap();
    let mut out =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Encoding: gzip\r\n\r\n".to_vec();
    for chunk in gzip.chunks(7) {
        out.extend(format!("{:x}\r\n", chunk.len()).bytes());
        out.extend(chunk);
        out.extend(b"\r\n");
    }
    out.extend(b"0\r\n\r\n");
    out
}

const FOUND: &str = r#"{"query":{"pages":[{"title":"Second","index":2},
    {"title":"জানালা","index":1,"description":"ঘরের অংশ"}]}}"#;

fn error_of(reply: &'static [u8]) -> Error {
    let server = server(move |_| Some(reply.to_vec()));
    server
        .client()
        .search("word", "en", &Cancel::default())
        .unwrap_err()
}

#[test]
fn search_sends_only_what_it_must_and_is_remembered() {
    let server = server(|_| Some(chunked_gzip(FOUND)));
    let client = server.client();
    let found = client
        .search("“জানালা।”", "bn-BD", &Cancel::default())
        .unwrap();
    assert_eq!(found.language, "bn");
    assert_eq!(found.matches[0].title, "জানালা");
    assert_eq!(found.matches[0].description, "ঘরের অংশ");
    assert_eq!(found.matches[1].title, "Second");
    assert_eq!(
        server.requests.lock().unwrap()[0],
        "GET /w/api.php?format=json&formatversion=2&action=query&generator=search&gsrnamespace=0\
         &gsrlimit=5&prop=description&gsrsearch=%E0%A6%9C%E0%A6%BE%E0%A6%A8%E0%A6%BE%E0%A6%B2%E0%A6%BE \
         HTTP/1.1\r\nHost: bn.wikipedia.org\r\nUser-Agent: Kashkol-Reader/1.0\r\n\
         Accept-Encoding: gzip\r\nConnection: close\r\n\r\n"
    );
    // Again: from memory, even without a connection
    let offline = Wikipedia {
        online: || false,
        ..client
    };
    assert_eq!(
        offline.search("জানালা", "bn", &Cancel::default()).unwrap(),
        found
    );
    assert_eq!(server.count(), 1);
    offline.clear_cache();
    assert_eq!(
        offline.search("জানালা", "bn", &Cancel::default()),
        Err(Error::NoInternet)
    );
    assert_eq!(server.count(), 1);
}

#[test]
fn english_is_asked_after_the_books_language() {
    let server = server(|request| {
        Some(if request.contains("Host: ur.") {
            ok(r#"{"batchcomplete":true}"#)
        } else {
            ok(FOUND)
        })
    });
    let found = server
        .client()
        .search("چڑیا", "ur", &Cancel::default())
        .unwrap();
    assert_eq!((found.language.as_str(), server.count()), ("en", 2));
}

#[test]
fn summary_and_article() {
    let server = server(|request| {
        Some(if request.contains("action=parse") {
            ok(r#"{"parse":{"title":"T","text":"<p>One</p><ul><li>two</li></ul>"}}"#)
        } else {
            ok(r#"{"query":{"pages":[{"title":"T","extract":"Short.\n"}]}}"#)
        })
    });
    let client = server.client();
    let summary = client.summary("en", "t", &Cancel::default()).unwrap();
    assert_eq!(
        (summary.title.as_str(), summary.text.as_str()),
        ("T", "Short.")
    );
    let article = client.article("en", "t", &Cancel::default()).unwrap();
    assert_eq!(article.blocks.len(), 2);
    assert_eq!(
        client.article("en", "t", &Cancel::default()).unwrap(),
        article
    );
    assert_eq!(server.count(), 2);
}

#[test]
fn error_kinds() {
    assert_eq!(error_of(b"HTTP/1.1 503 Busy\r\n\r\n"), Error::Server(503));
    assert_eq!(error_of(b"HTTP/1.1 429 Slow\r\n\r\n"), Error::Server(429));
    assert_eq!(error_of(b"HTTP/1.1 404 No\r\n\r\n"), Error::NotFound);
    assert_eq!(error_of(b"nonsense\r\n"), Error::BadAnswer);
    assert_eq!(error_of(b"HTTP/1.1 200 OK\r\n\r\n<html>"), Error::BadAnswer);
    assert_eq!(
        error_of(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n{}"),
        Error::BadAnswer
    );
    assert_eq!(
        error_of(b"HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\n\r\n"),
        Error::TooLarge
    );
    assert_eq!(
        error_of(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffff\r\n"),
        Error::TooLarge
    );
    assert_eq!(
        error_of(b"HTTP/1.1 200 OK\r\n\r\n{\"error\":{\"code\":\"internal\"}}"),
        Error::Server(200)
    );
    assert_eq!(
        error_of(b"HTTP/1.1 200 OK\r\n\r\n{\"batchcomplete\":true}"),
        Error::NotFound
    );
}

#[test]
fn an_answer_that_unpacks_too_large_is_refused() {
    let big = "x".repeat(MAX_SEARCH_BYTES + 1);
    let server = server(move |_| Some(chunked_gzip(&big)));
    assert_eq!(
        server.client().search("a", "en", &Cancel::default()),
        Err(Error::TooLarge)
    );
}

#[test]
fn cancel_and_time_limit() {
    let server = server(|_| None);
    let client = server.client();
    let cancel = Cancel::default();
    let other = cancel.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        other.cancel();
    });
    let start = Instant::now();
    assert_eq!(client.search("a", "en", &cancel), Err(Error::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(2));
    stopper.join().unwrap();

    let client = Wikipedia {
        timeout: Duration::from_millis(400),
        ..server.client()
    };
    assert_eq!(
        client.search("a", "en", &Cancel::default()),
        Err(Error::Timeout)
    );
}

#[test]
fn certificates_are_checked_and_a_wrong_clock_is_told_apart() {
    let search = |client: Wikipedia| client.search("a", "en", &Cancel::default()).unwrap_err();
    for (from, to) in [(2000, 2001), (2099, 2100)] {
        let server = server_dated(from, to, |_| Some(ok(FOUND)));
        assert_eq!(search(server.client()), Error::WrongClock);
        assert_eq!(server.count(), 0);
    }
    // A certificate that the built-in authorities did not sign
    let server = server(|_| Some(ok(FOUND)));
    let client = Wikipedia {
        tls: Wikipedia::new("1").tls,
        ..server.client()
    };
    assert_eq!(search(client), Error::Insecure);
    let client = Wikipedia {
        now: || UNIX_EPOCH,
        ..server.client()
    };
    assert_eq!(search(client), Error::WrongClock);
    assert_eq!(server.count(), 0);
}

#[test]
fn nothing_listening_and_words() {
    let free = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let client = Wikipedia {
        test_server: Some(free),
        online: || true,
        ..Wikipedia::new("1")
    };
    assert_eq!(
        client.search("a", "en", &Cancel::default()),
        Err(Error::Unreachable)
    );
    assert_eq!(
        client.search(" “…” ", "en", &Cancel::default()),
        Err(Error::NotFound)
    );
    assert_eq!(clean_word("  ‘چڑیا’۔ "), "چڑیا");
    assert_eq!(clean_word(&"ক".repeat(500)).len(), 198);
    assert_eq!(language_code("evil.example/"), None);
    assert_eq!(language_code("EN_us").as_deref(), Some("en"));
    assert_eq!(
        Wikipedia::new("1.2\r\nCookie: x").user_agent,
        "Kashkol-Reader/1.2Cookiex"
    );
}
