//! Against a pretend Hardcover on the loopback address, with made-up books.

use kashkol_hardcover::{Config, Error, Hardcover, TokenStore, Tokens};
use kashkol_library::{HardcoverId, Library, Progress, ReadingStatus, ReadingSummary};
use percent_encoding::percent_decode_str;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Entry {
    status: i64,
    read: i64,
    pages: i64,
    finished: Value,
}

#[derive(Default)]
struct Pretend {
    /// Each request: the operation and what was sent with it
    asked: Vec<(String, Value)>,
    /// By ISBN: book and edition
    isbns: BTreeMap<String, (i64, i64)>,
    books: BTreeMap<i64, Entry>,
    /// Answers every GraphQL request with this status instead
    fail: Option<u16>,
    /// The access token that is accepted, and the refresh token
    access: String,
    refresh: String,
}

type Server = Arc<Mutex<Pretend>>;

fn graphql(server: &mut Pretend, query: &str, v: &Value) -> Value {
    let name = [
        "insert_user_book(",
        "update_user_book_read(",
        "update_user_book(",
        "user_books(",
        "editions(",
        "search(",
        "books(",
        "me ",
    ]
    .iter()
    .find(|name| query.contains(*name))
    .map_or("?", |name| name.trim_end_matches(['(', ' ']));
    server.asked.push((name.into(), v.clone()));
    let int = |key: &str| v[key].as_i64().unwrap_or_default();
    match name {
        "me" => json!({"me": [{"id": 7}]}),
        "editions" => {
            if let Some(isbn) = v["isbn"].as_str() {
                let found = server.isbns.get(isbn);
                json!({"editions": found.map(|(book, id)| json!({"id": id, "book_id": book})).into_iter().collect::<Vec<_>>()})
            } else {
                json!({"editions": [{"id": int("id"), "pages": 200, "book_id": 1}]})
            }
        }
        "search" => json!({"search": {"ids": [31, 32]}}),
        "books" => json!({"books": [
            {"id": 32, "title": "Second", "release_year": 1990, "contributions": []},
            {"id": 31, "title": "First", "release_year": null,
             "contributions": [{"author": {"name": "A. Writer"}}]},
        ]}),
        "user_books" => {
            let book = int("book");
            let found = server.books.get(&book).map(|e| {
                json!({"id": book * 10, "status_id": e.status, "edition_id": null,
                    "user_book_reads": [{"id": e.read, "finished_at": e.finished,
                        "progress_pages": e.pages, "edition": {"pages": 200}}]})
            });
            json!({"user_books": found.into_iter().collect::<Vec<_>>()})
        }
        "insert_user_book" => {
            let book = v["object"]["book_id"].as_i64().unwrap_or_default();
            let status = v["object"]["status_id"].as_i64().unwrap_or_default();
            let entry = server.books.entry(book).or_default();
            (entry.status, entry.read) = (status, book * 100);
            json!({"insert_user_book": {"error": null, "user_book": {"id": book * 10}}})
        }
        "update_user_book" => {
            if let Some(entry) = server.books.get_mut(&(int("id") / 10)) {
                entry.status = int("status");
            }
            json!({"update_user_book": {"error": null, "user_book": {"id": int("id")}}})
        }
        "update_user_book_read" => {
            if let Some(entry) = server.books.values_mut().find(|e| e.read == int("id")) {
                if v.get("pages").is_some() {
                    entry.pages = int("pages");
                } else {
                    entry.finished = v["finished"].clone();
                }
            }
            json!({"update_user_book_read": {"error": null, "user_book_read": {"id": int("id")}}})
        }
        _ => Value::Null,
    }
}

fn form(body: &str) -> BTreeMap<String, String> {
    body.split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.into(), percent_decode_str(v).decode_utf8_lossy().into()))
        .collect()
}

fn serve(server: &Server, mut stream: TcpStream) {
    let mut reader = BufReader::new(&stream);
    let (mut head, mut length, mut bearer, mut agent) = (String::new(), 0, String::new(), false);
    reader.read_line(&mut head).unwrap();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let lower = line.to_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        if lower.starts_with("authorization:") {
            bearer = line.rsplit(' ').next().unwrap().trim().into();
        }
        agent |= lower.trim() == "user-agent: kashkol";
        if line.trim().is_empty() {
            break;
        }
    }
    assert!(agent, "no user agent");
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let body = String::from_utf8(body).unwrap();
    let mut server = server.lock().unwrap();
    let (status, answer) = if head.contains("/oauth2/token") {
        let form = form(&body);
        server.asked.push((form["grant_type"].clone(), json!(form)));
        if form["grant_type"] == "refresh_token" && form["refresh_token"] != server.refresh {
            (400, json!({"error": "invalid_grant"}))
        } else {
            server.access.push('a');
            server.refresh.push('r');
            (
                200,
                json!({"access_token": server.access, "refresh_token": server.refresh, "expires_in": 604800}),
            )
        }
    } else if head.contains("/oauth2/revoke") {
        server.asked.push(("revoke".into(), json!(form(&body))));
        (200, json!({}))
    } else if let Some(status) = server.fail {
        server.asked.push(("failed".into(), Value::Null));
        (status, json!({"errors": ["no"]}))
    } else if bearer != server.access {
        server.asked.push(("refused".into(), Value::Null));
        (401, json!({"error": "invalid_token"}))
    } else {
        let body: Value = serde_json::from_str(&body).unwrap();
        let query = body["query"].as_str().unwrap();
        (
            200,
            json!({"data": graphql(&mut server, query, &body["variables"])}),
        )
    };
    let answer = answer.to_string();
    let _ = write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{answer}",
        answer.len()
    );
}

fn pretend() -> (Server, Config) {
    let server: Server = Arc::default();
    {
        let mut s = server.lock().unwrap();
        (s.access, s.refresh) = ("hc_at_".into(), "hc_rt_".into());
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let shared = server.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            serve(&shared, stream.unwrap());
        }
    });
    let config = Config {
        client_id: "made-up".into(),
        authorize: format!("{base}/oauth2/authorize"),
        token: format!("{base}/oauth2/token"),
        revoke: format!("{base}/oauth2/revoke"),
        graphql: format!("{base}/v1/graphql"),
        issuer: base,
    };
    (server, config)
}

#[derive(Default, Clone)]
struct Keychain {
    tokens: Arc<Mutex<Option<Tokens>>>,
    used: Arc<Mutex<u32>>,
}

impl TokenStore for Keychain {
    fn load(&self) -> Option<Tokens> {
        *self.used.lock().unwrap() += 1;
        self.tokens.lock().unwrap().clone()
    }
    fn save(&self, tokens: &Tokens) {
        *self.used.lock().unwrap() += 1;
        *self.tokens.lock().unwrap() = Some(tokens.clone());
    }
    fn delete(&self) {
        *self.used.lock().unwrap() += 1;
        *self.tokens.lock().unwrap() = None;
    }
}

fn signed_in(server: &Server) -> Keychain {
    let keychain = Keychain::default();
    let s = server.lock().unwrap();
    *keychain.tokens.lock().unwrap() = Some(Tokens {
        access: s.access.clone(),
        refresh: s.refresh.clone(),
        expires_at: i64::MAX,
    });
    keychain
}

struct TestLibrary {
    folder: tempfile::TempDir,
    library: Library,
}

impl TestLibrary {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let library = Library::create(folder.path().join("library")).unwrap();
        Self { folder, library }
    }

    fn book(&self, title: &str, isbn: Option<&str>) -> i64 {
        let path = self.folder.path().join(format!("{title}.pdf"));
        std::fs::write(&path, title).unwrap();
        let id = self.library.add(path).unwrap().book_id;
        if let Some(isbn) = isbn {
            let update = kashkol_library::DetailsChange {
                identifiers: Some([("isbn".into(), isbn.into())].into()),
                ..Default::default()
            };
            self.library.update(id, update).unwrap();
        }
        id
    }

    /// The book was read today, or on the given day
    fn read(&self, book: i64, status: ReadingStatus, percent: f64, day: Option<&str>) {
        let today = self.library.hardcover_since().unwrap();
        let state = ReadingSummary {
            status,
            progress: Some(Progress(percent)),
            last_read: day.map(str::to_owned).or(today),
            ..ReadingSummary::default()
        };
        self.library.set_reading_summary(book, state).unwrap();
    }
}

fn operations(server: &Server) -> Vec<String> {
    let asked = &server.lock().unwrap().asked;
    asked.iter().map(|a| a.0.clone()).collect()
}

use ReadingStatus::{Finished, Reading};

/// A library with sending switched on, signed in
fn ready() -> (Server, TestLibrary, Hardcover<Keychain>, Keychain) {
    let (server, config) = pretend();
    let fixture = TestLibrary::new();
    let keychain = signed_in(&server);
    let hardcover = Hardcover::new(config, fixture.library.clone(), keychain.clone());
    hardcover.set_on(true).unwrap();
    (server, fixture, hardcover, keychain)
}

fn entry(server: &Server, book: i64) -> (i64, i64, Value) {
    let server = server.lock().unwrap();
    let e = &server.books[&book];
    (e.status, e.pages, e.finished.clone())
}

#[test]
fn off_costs_nothing() {
    let (server, config) = pretend();
    let fixture = TestLibrary::new();
    let book = fixture.book("made up", Some("9780000000002"));
    let keychain = signed_in(&server);
    let hardcover = Hardcover::new(config.clone(), fixture.library.clone(), keychain.clone());
    fixture.read(book, Reading, 50.0, Some("2030-01-01"));
    assert_eq!(hardcover.send().unwrap().books, 0);
    assert!(!hardcover.status().unwrap().on);
    // Without a client id it cannot even be switched on
    let none = Config {
        client_id: String::new(),
        ..config
    };
    let hardcover = Hardcover::new(none, fixture.library.clone(), keychain.clone());
    hardcover.set_on(true).unwrap();
    hardcover.send().unwrap();
    hardcover.sign_in(&|_| panic!("no browser")).unwrap();
    assert!(!hardcover.is_signed_in());
    assert_eq!(fixture.library.hardcover_since().unwrap(), None);
    assert!(operations(&server).is_empty());
    assert_eq!(*keychain.used.lock().unwrap(), 0);
}

#[test]
fn sends_what_changed_since_switching_on() {
    let (server, config) = pretend();
    let fixture = TestLibrary::new();
    let old = fixture.book("old", Some("9780000000019"));
    let open = fixture.book("open", Some("9780000000026"));
    fixture.read(old, Finished, 100.0, Some("2001-02-03"));
    fixture.read(open, Reading, 10.0, Some("2001-02-03"));
    {
        let mut s = server.lock().unwrap();
        s.isbns.insert("9780000000019".into(), (1, 11));
        s.isbns.insert("9780000000026".into(), (2, 12));
    }
    let hardcover = Hardcover::new(config, fixture.library.clone(), signed_in(&server));
    hardcover.set_on(true).unwrap();
    assert_eq!(hardcover.send().unwrap().books, 0);
    assert!(
        operations(&server).is_empty(),
        "the old library is not sent"
    );

    fixture.read(open, Reading, 25.0, None);
    assert_eq!(hardcover.status().unwrap().waiting, 1);
    assert_eq!(hardcover.send().unwrap().books, 1);
    assert_eq!(entry(&server, 2), (2, 50, Value::Null));
    let status = hardcover.status().unwrap();
    assert_eq!(
        (status.linked, status.waiting, status.finished_before),
        (1, 0, 1)
    );
    let asked = operations(&server);
    assert_eq!(
        asked,
        [
            "editions",
            "me",
            "user_books",
            "insert_user_book",
            "user_books",
            "update_user_book_read"
        ]
    );
    // Nothing of the person's privacy, rating or review is touched
    let inserted = server.lock().unwrap().asked[3].1.clone();
    assert_eq!(
        inserted["object"],
        json!({"book_id": 2, "status_id": 2, "edition_id": 12})
    );

    // Nothing new, nothing asked
    server.lock().unwrap().asked.clear();
    hardcover.send().unwrap();
    assert!(operations(&server).is_empty());

    fixture.read(open, Finished, 100.0, None);
    hardcover.send().unwrap();
    let today = fixture.library.hardcover_since().unwrap().unwrap();
    assert_eq!(entry(&server, 2), (3, 50, json!(today)));

    // Read there stays Read
    fixture.read(open, Reading, 5.0, None);
    server.lock().unwrap().asked.clear();
    hardcover.send().unwrap();
    assert_eq!(operations(&server), ["me", "user_books"]);
    assert_eq!(entry(&server, 2).0, 3);

    // The finished ones of before, only when asked for
    hardcover.send_finished_too().unwrap();
    hardcover.send().unwrap();
    assert_eq!(entry(&server, 1), (3, 0, json!("2001-02-03")));
    assert_eq!(hardcover.status().unwrap().finished_before, 0);
}

#[test]
fn never_goes_back() {
    let (server, fixture, hardcover, _) = ready();
    let book = fixture.book("made up", Some("9780000000002"));
    {
        let mut s = server.lock().unwrap();
        s.isbns.insert("9780000000002".into(), (1, 11));
        s.books.insert(
            1,
            Entry {
                status: 2,
                read: 100,
                pages: 150,
                finished: Value::Null,
            },
        );
    }
    fixture.read(book, Reading, 25.0, None);
    assert_eq!(hardcover.send().unwrap().books, 1);
    assert_eq!(entry(&server, 1), (2, 150, Value::Null));
    assert!(!operations(&server)
        .iter()
        .any(|o| o.starts_with("update") || o.starts_with("insert")));
}

#[test]
fn an_unclear_book_waits_for_the_user() {
    let (server, fixture, hardcover, _) = ready();
    let book = fixture.book("made up", None);
    fixture.read(book, Reading, 50.0, None);
    let sent = hardcover.send().unwrap();
    assert_eq!((sent.books, sent.unclear), (0, 1));
    assert_eq!(operations(&server), ["search", "books"]);
    let unclear = hardcover.books_to_choose().unwrap();
    assert_eq!(unclear[0].candidates[0].title, "First");
    assert_eq!(unclear[0].candidates[0].authors, ["A. Writer"]);
    assert_eq!(hardcover.status().unwrap().unclear, 1);
    // Not asked twice
    server.lock().unwrap().asked.clear();
    hardcover.send().unwrap();
    assert!(operations(&server).is_empty());

    hardcover
        .choose(book, Some((HardcoverId(31), None)))
        .unwrap();
    assert!(hardcover.books_to_choose().unwrap().is_empty());
    assert_eq!(hardcover.send().unwrap().books, 1);
    assert_eq!(entry(&server, 31).0, 2);

    let other = fixture.book("another", None);
    fixture.read(other, Reading, 50.0, None);
    hardcover.send().unwrap();
    hardcover.choose(other, None).unwrap();
    assert_eq!(hardcover.status().unwrap().unclear, 0);
    server.lock().unwrap().asked.clear();
    assert_eq!(hardcover.send().unwrap().unclear, 0);
    assert!(operations(&server).is_empty());
    hardcover.leave_out(other).unwrap();
    assert_eq!(hardcover.status().unwrap().waiting, 0);
}

#[test]
fn failures_leave_everything_for_later() {
    for status in [401, 403, 429, 500, 200] {
        let (server, fixture, hardcover, _) = ready();
        let book = fixture.book("made up", Some("9780000000002"));
        fixture.read(book, Reading, 50.0, None);
        // 200: half an answer
        server.lock().unwrap().fail = Some(status);
        let error = hardcover.send().unwrap_err();
        match status {
            401 => assert!(matches!(error, Error::SignInAgain)),
            _ => assert!(matches!(error, Error::Later)),
        }
        assert_eq!(hardcover.status().unwrap().waiting, 1);
        if status == 401 {
            continue;
        }
        // And it is not tried again at once
        server.lock().unwrap().asked.clear();
        hardcover.send().unwrap();
        assert!(operations(&server).is_empty());
    }
}

#[test]
fn an_old_token_is_renewed_and_a_revoked_one_forgotten() {
    let (server, fixture, hardcover, keychain) = ready();
    let book = fixture.book("made up", Some("9780000000002"));
    fixture.read(book, Reading, 50.0, None);
    server.lock().unwrap().access = "changed".into();
    hardcover.send().unwrap();
    let kept = keychain.tokens.lock().unwrap().clone().unwrap();
    assert_eq!(
        (kept.access.as_str(), kept.refresh.as_str()),
        ("changeda", "hc_rt_r")
    );

    fixture.read(book, Reading, 60.0, None);
    keychain.tokens.lock().unwrap().as_mut().unwrap().expires_at = 0;
    server.lock().unwrap().refresh = "revoked".into();
    assert!(matches!(hardcover.send(), Err(Error::SignInAgain)));
    assert!(!hardcover.is_signed_in());
}

#[test]
fn signs_in_through_the_browser_and_out_again() {
    let (server, config) = pretend();
    let fixture = TestLibrary::new();
    let keychain = Keychain::default();
    let hardcover = Hardcover::new(config.clone(), fixture.library.clone(), keychain.clone());
    let issuer = config.issuer.clone();
    let browser = |url: &str| {
        assert!(url.starts_with(&config.authorize));
        let query = form(url.split_once('?').unwrap().1);
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["scope"], kashkol_hardcover::SCOPES);
        let address = query["redirect_uri"].strip_prefix("http://").unwrap();
        let address = address.strip_suffix("/callback").unwrap().to_owned();
        assert!(address.starts_with("127.0.0.1:"));
        let (state, issuer) = (query["state"].clone(), issuer.clone());
        std::thread::spawn(move || {
            // Someone else's answer is passed over, then the right one comes
            for (state, code) in [("wrong", "bad"), (state.as_str(), "good")] {
                let mut stream = TcpStream::connect(&address).unwrap();
                write!(
                    stream,
                    "GET /callback?code={code}&state={state}&iss={issuer} HTTP/1.1\r\n\r\n"
                )
                .unwrap();
                let _ = stream.read_to_end(&mut Vec::new());
            }
        });
    };
    hardcover.sign_in(&browser).unwrap();
    assert!(hardcover.is_signed_in());
    let sent = server.lock().unwrap().asked[0].1.clone();
    assert_eq!(sent["code"], "good");
    assert!(sent["code_verifier"].as_str().unwrap().len() >= 43);

    hardcover.sign_out();
    assert!(!hardcover.is_signed_in());
    assert_eq!(operations(&server).last().unwrap(), "revoke");
}

#[test]
fn an_answer_from_elsewhere_is_refused() {
    let (server, config) = pretend();
    let fixture = TestLibrary::new();
    let hardcover = Hardcover::new(config, fixture.library.clone(), Keychain::default());
    let browser = |url: &str| {
        let query = form(url.split_once('?').unwrap().1);
        let address = query["redirect_uri"]["http://".len()..].replace("/callback", "");
        let state = query["state"].clone();
        std::thread::spawn(move || {
            let mut stream = TcpStream::connect(&address).unwrap();
            write!(
                stream,
                "GET /callback?code=c&state={state}&iss=https://elsewhere HTTP/1.1\r\n\r\n"
            )
            .unwrap();
            let _ = stream.read_to_end(&mut Vec::new());
        });
    };
    assert!(matches!(hardcover.sign_in(&browser), Err(Error::SignIn(_))));
    assert!(operations(&server).is_empty());
}
