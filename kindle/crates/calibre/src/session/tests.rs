//! Against a small calibre written from the protocol, on this machine.

use super::*;
use std::net::TcpListener;
use std::path::Path;
use std::thread::JoinHandle;

struct Calibre {
    stream: BufReader<TcpStream>,
}

impl Calibre {
    fn send(&mut self, opcode: u64, argument: Value) {
        proto::write(self.stream.get_mut(), opcode, &argument).unwrap();
    }

    fn receive(&mut self) -> (u64, Value) {
        proto::read(&mut self.stream).unwrap()
    }

    fn call(&mut self, opcode: u64, argument: Value) -> Value {
        self.send(opcode, argument);
        let (opcode, answer) = self.receive();
        assert_eq!(opcode, op::OK, "{answer}");
        answer
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.stream.get_mut().write_all(bytes).unwrap();
    }

    fn take(&mut self, size: u64) -> Vec<u8> {
        let mut bytes = vec![0; usize::try_from(size).unwrap()];
        self.stream.read_exact(&mut bytes).unwrap();
        bytes
    }

    fn greet(&mut self) -> Value {
        let init = self.call(
            op::GET_INITIALIZATION_INFO,
            json!({ "passwordChallenge": "bc", "calibre_version": [9, 0, 0] }),
        );
        self.call(op::GET_DEVICE_INFORMATION, json!({}));
        init
    }

    fn offer(&mut self, lpath: &str, uuid: &str, size: u64) -> (u64, Value) {
        self.send(
            op::SEND_BOOK,
            json!({
                "lpath": lpath, "length": size, "thisBook": 0, "totalBooks": 1,
                "wantsSendOkToSendbook": true,
                "metadata": { "uuid": uuid, "title": "বই", "authors": ["مصنف"],
                    "tags": ["t"], "thumbnail": [2, 3, "/9j/AA=="], "comments": "long" },
            }),
        );
        self.receive()
    }

    fn book(&mut self, lpath: &str, uuid: &str, content: &[u8]) -> String {
        let (opcode, answer) = self.offer(lpath, uuid, content.len() as u64);
        assert_eq!(opcode, op::OK, "{answer}");
        self.raw(content);
        // Answered only once the book is taken in
        self.call(op::NOOP, json!({}));
        answer["lpath"].as_str().unwrap_or(lpath).to_owned()
    }

    fn eject(&mut self) {
        self.call(op::NOOP, json!({ "ejecting": true }));
    }
}

fn config(folder: &Path) -> Config {
    Config {
        folder: folder.to_owned(),
        password: Some("a".to_owned()),
        device_model: "Test".to_owned(),
        app_version: "1".to_owned(),
        cover_height: 240,
        extensions: crate::EXTENSIONS.iter().map(|e| (*e).to_owned()).collect(),
        may_delete: Some(Arc::new(|_| true)),
    }
}

/// Runs `script` as calibre against a connection to `folder`
fn session(
    folder: &Path,
    cancel: &Cancel,
    script: impl FnOnce(&mut Calibre) + Send + 'static,
) -> (Result<End>, Vec<String>) {
    session_with(&config(folder), cancel, script)
}

fn session_with(
    config: &Config,
    cancel: &Cancel,
    script: impl FnOnce(&mut Calibre) + Send + 'static,
) -> (Result<End>, Vec<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let calibre: JoinHandle<()> = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        script(&mut Calibre {
            stream: BufReader::new(stream),
        });
    });
    let server = Server::At {
        host: "127.0.0.1".to_owned(),
        port,
    };
    let mut events = Vec::new();
    let result = connect(config, &server, cancel, &mut |event| {
        let line = match event {
            Event::Connecting(_) | Event::Receiving { .. } | Event::Sending { .. } => return,
            other => format!("{other:?}"),
        };
        events.push(line);
    });
    calibre.join().unwrap();
    (result, events)
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_whole_session() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_owned();
    let (result, events) = session(&folder, &Cancel::default(), |calibre| {
        let init = calibre.greet();
        // sha1("a" + "bc")
        assert_eq!(
            init["passwordHash"],
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(init["versionOK"], true);
        calibre.call(
            op::SET_CALIBRE_DEVICE_INFO,
            json!({ "device_store_uuid": "u-1", "device_name": "calibre's", "extra": [1] }),
        );
        assert!(calibre.call(op::FREE_SPACE, json!({}))["free_space_on_device"].as_u64() > Some(0));
        calibre.call(op::SET_LIBRARY_INFO, json!({ "libraryName": "L" }));

        assert_eq!(
            calibre.book("مصنف/کتاب.epub", "1", b"first book"),
            "مصنف/کتاب.epub"
        );
        calibre.book("b.epub", "2", b"second");

        let count = calibre.call(op::GET_BOOK_COUNT, json!({ "canStream": true }));
        assert_eq!(count["count"], 2);
        let ids: Vec<Value> = (0..2).map(|_| calibre.receive().1).collect();
        assert_eq!(ids[0]["lpath"], "مصنف/کتاب.epub");
        calibre.send(op::NOOP, json!({ "count": 1 }));
        let record = calibre.call(op::NOOP, json!({ "priKey": ids[1]["priKey"] }));
        assert_eq!(
            (record["title"].as_str(), record["size"].as_u64()),
            (Some("বই"), Some(6))
        );
        assert_eq!(record.get("thumbnail"), None);

        calibre.send(
            op::SEND_BOOK_METADATA,
            json!({ "index": 0, "count": 1, "data": { "lpath": "b.epub", "title": "নতুন", "series": "S" } }),
        );
        let back = calibre.call(op::GET_BOOK_FILE_SEGMENT, json!({ "lpath": "b.epub" }));
        assert_eq!(
            calibre.take(back["fileLength"].as_u64().unwrap()),
            b"second"
        );

        calibre.send(
            op::DELETE_BOOK,
            json!({ "lpaths": ["b.epub", "gone.epub"] }),
        );
        assert_eq!(calibre.receive().0, op::OK);
        assert_eq!(calibre.receive().1["uuid"], "2");
        assert_eq!(calibre.receive().1["uuid"], "none");
        calibre.eject();
    });
    assert_eq!(result.unwrap(), End::Ejected);
    assert_eq!(
        names(&folder),
        [".driveinfo.calibre", ".metadata.calibre", "مصنف"]
    );
    let books = CalibreList::open(&folder).unwrap();
    let listed: Vec<_> = books.books().collect();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].authors, ["مصنف"]);
    assert_eq!(books.drive_info().unwrap()["extra"], json!([1]));
    assert!(events
        .iter()
        .any(|e| e.starts_with("Cover") && e.contains("255, 216")));
    assert!(events
        .iter()
        .any(|e| e.starts_with("Deleted") && e.contains("b.epub")));
}

#[test]
fn only_listed_books_and_their_reading_data_are_read_or_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("books");
    fs::create_dir_all(folder.join("a.sdr")).unwrap();
    fs::write(dir.path().join("secret.epub"), "secret").unwrap();
    fs::write(folder.join("own.epub"), "not listed").unwrap();
    fs::write(folder.join("a.epub"), "a").unwrap();
    fs::write(folder.join("a.sdr/metadata.epub.lua"), "return {}").unwrap();
    std::os::unix::fs::symlink(dir.path(), folder.join("link")).unwrap();
    let list = r#"[{"lpath":"a.epub","uuid":"1"},{"lpath":"../secret.epub","uuid":"2"},
        {"lpath":"link/secret.epub","uuid":"3"},{"lpath":"/etc/hosts","uuid":"4"}]"#;
    fs::write(folder.join(".metadata.calibre"), list).unwrap();

    let (result, _) = session(&folder, &Cancel::default(), |calibre| {
        calibre.greet();
        for bad in [
            "own.epub",
            "../secret.epub",
            "link/secret.epub",
            "/etc/hosts",
            ".metadata.calibre",
        ] {
            calibre.send(op::GET_BOOK_FILE_SEGMENT, json!({ "lpath": bad }));
            assert_eq!(calibre.receive().0, op::NOOP, "{bad}");
        }
        let sidecar = calibre.call(
            op::GET_BOOK_FILE_SEGMENT,
            json!({ "lpath": "a.sdr/metadata.epub.lua" }),
        );
        calibre.take(sidecar["fileLength"].as_u64().unwrap());

        let all = ["own.epub", "../secret.epub", "link/secret.epub", "a.epub"];
        calibre.send(op::DELETE_BOOK, json!({ "lpaths": all }));
        calibre.receive();
        for uuid in ["none", "none", "none", "1"] {
            assert_eq!(calibre.receive().1["uuid"], uuid);
        }
        calibre.eject();
    });
    result.unwrap();
    assert!(dir.path().join("secret.epub").exists());
    assert!(folder.join("own.epub").exists());
    assert!(!folder.join("a.epub").exists());
    assert!(folder.join("a.sdr/metadata.epub.lua").exists());
}

#[test]
fn books_are_deleted_only_if_the_user_says_so() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    let no: MayDelete = Arc::new(move |books: &[ListedBook]| {
        let paths: Vec<String> = books.iter().map(|b| b.lpath.clone()).collect();
        seen.lock().unwrap().push(paths);
        false
    });
    // Nobody to ask, then a user who says no
    for may_delete in [None, Some(no)] {
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            may_delete,
            ..config(dir.path())
        };
        let (result, events) = session_with(&config, &Cancel::default(), |calibre| {
            calibre.greet();
            calibre.book("a.epub", "1", b"a");
            calibre.book("b.epub", "2", b"b");
            let all = ["a.epub", "gone.epub", "b.epub"];
            calibre.send(op::DELETE_BOOK, json!({ "lpaths": all }));
            assert_eq!(calibre.receive().0, op::OK);
            for _ in all {
                assert_eq!(calibre.receive().1["uuid"], "none");
            }
            // Nothing listed, nothing to ask
            calibre.send(op::DELETE_BOOK, json!({ "lpaths": ["gone.epub"] }));
            calibre.receive();
            calibre.receive();
            let count = calibre.call(op::GET_BOOK_COUNT, json!({}));
            assert_eq!(count["count"], 2);
            calibre.receive();
            calibre.receive();
            calibre.eject();
        });
        result.unwrap();
        assert!(!events.iter().any(|e| e.starts_with("Deleted")));
        assert_eq!(names(dir.path()), [".metadata.calibre", "a.epub", "b.epub"]);
        assert_eq!(CalibreList::open(dir.path()).unwrap().len(), 2);
    }
    assert_eq!(*asked.lock().unwrap(), [["a.epub", "b.epub"]]);
}

#[test]
fn hostile_names_and_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("books");
    let long = format!("{}.epub", "ক".repeat(150));
    let other = format!("{}খ.epub", "ক".repeat(150));
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("own.epub"), "not from calibre").unwrap();
    let (result, events) = session(&folder, &Cancel::default(), move |calibre| {
        calibre.greet();
        for bad in ["../x.epub", "/x.epub", "x.exe", ".metadata.calibre"] {
            assert_eq!(calibre.offer(bad, "1", 1).0, op::ERROR, "{bad}");
        }
        let (opcode, answer) = calibre.offer("big.epub", "1", 1 << 50);
        assert_eq!(opcode, op::ERROR);
        assert!(answer["message"].as_str().unwrap().contains("too large"));

        let first = calibre.book(&long, "1", b"one");
        let second = calibre.book(&other, "2", b"two!");
        assert!(
            first.len() <= 240 && second.ends_with(" (2).epub"),
            "{second}"
        );
        // The same book again replaces itself, also in other capitals
        assert_eq!(calibre.book(&long, "1", b"new"), first);
        assert_eq!(calibre.book("Name.epub", "3", b"x"), "Name.epub");
        assert_eq!(calibre.book("name.EPUB", "3", b"y"), "Name.epub");
        assert_eq!(calibre.book("own.epub", "4", b"z"), "own (2).epub");
        calibre.eject();
    });
    result.unwrap();
    assert_eq!(names(&folder).len(), 6);
    assert_eq!(CalibreList::open(&folder).unwrap().len(), 4);
    assert_eq!(
        fs::read(folder.join("own.epub")).unwrap(),
        b"not from calibre"
    );
    assert_eq!(names(dir.path()), ["books"]);
    assert_eq!(
        events.iter().filter(|e| e.starts_with("Refused")).count(),
        5
    );
}

#[test]
fn a_cut_off_transfer_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.epub"), "old").unwrap();
    let (result, _) = session(dir.path(), &Cancel::default(), |calibre| {
        calibre.greet();
        calibre.offer("a.epub", "1", 1000);
        calibre.raw(b"half");
    });
    assert!(matches!(result, Err(Error::Disconnected)));
    assert_eq!(names(dir.path()), ["a.epub"]);
    assert_eq!(fs::read(dir.path().join("a.epub")).unwrap(), b"old");
}

#[test]
fn cancel_ends_it_and_keeps_what_arrived() {
    let dir = tempfile::tempdir().unwrap();
    let cancel = Cancel::default();
    let other = cancel.clone();
    let (result, _) = session(dir.path(), &cancel, move |calibre| {
        calibre.greet();
        calibre.book("a.epub", "1", b"a");
        calibre.offer("b.epub", "2", 1000);
        other.cancel();
    });
    assert_eq!(result.unwrap(), End::Cancelled);
    assert_eq!(names(dir.path()), [".metadata.calibre", "a.epub"]);
}

#[test]
fn a_wrong_password_and_nonsense() {
    let dir = tempfile::tempdir().unwrap();
    let (result, events) = session(dir.path(), &Cancel::default(), |calibre| {
        calibre.call(
            op::GET_INITIALIZATION_INFO,
            json!({ "passwordChallenge": "x" }),
        );
        calibre.send(op::DISPLAY_MESSAGE, json!({ "messageKind": 1 }));
    });
    assert!(matches!(result, Err(Error::WrongPassword)));
    assert!(!events.contains(&"Connected".to_owned()));

    for nonsense in [
        &b"hello"[..],
        b"999999999999[",
        b"5[1,2,",
        b"9[\"a\",{}]",
        b"0[",
        b"6[13,{}]",
        b"100[0,",
    ] {
        let (result, _) = session(dir.path(), &Cancel::default(), move |calibre| {
            calibre.raw(nonsense);
        });
        assert!(result.is_err(), "{nonsense:?}");
    }
    let (result, _) = session(dir.path(), &Cancel::default(), |calibre| {
        calibre.greet();
        calibre.send(op::SEND_BOOK, json!({ "lpath": 3 }));
    });
    assert!(matches!(result, Err(Error::Protocol)));
}

#[test]
fn discovery() {
    assert_eq!(
        reply_port(b"calibre wireless device client (on a (b););8080,9090"),
        Some(9090)
    );
    for bad in [
        &b""[..],
        b"calibre wireless device client (on x);1,0",
        b"9090",
        b"\xff",
    ] {
        assert_eq!(reply_port(bad), None);
    }
    let server = UdpSocket::bind("127.0.0.1:0").unwrap();
    let target = server.local_addr().unwrap();
    let answering = std::thread::spawn(move || {
        let mut buffer = [0; 16];
        let (_, from) = server.recv_from(&mut buffer).unwrap();
        server
            .send_to(b"calibre wireless device client (on host);0,1234", from)
            .unwrap();
    });
    let found = find_at(&[target], &Cancel::default()).unwrap();
    assert_eq!(found.port(), 1234);
    answering.join().unwrap();
    let cancel = Cancel::default();
    cancel.cancel();
    assert!(matches!(find_at(&[target], &cancel), Err(Error::Cancelled)));
}
