//! With made-up data.

use kashkol_services::reading_data::PageNumber;
use kashkol_services::{Config, TransferEvent, Workers, calibre, stats};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Covers = Arc<Mutex<Vec<(PathBuf, u32, u32)>>>;

fn workers(dir: &Path) -> (Workers, Arc<AtomicUsize>, Covers) {
    let woken = Arc::new(AtomicUsize::new(0));
    let covers = Covers::default();
    let (count, seen) = (Arc::clone(&woken), Arc::clone(&covers));
    let workers = Workers::new(Config {
        dictionaries: dir.join("dict"),
        statistics: dir.join("statistics.sqlite3"),
        statistics_settings: stats::Settings::default(),
        data: dir.join("data"),
        app_version: "1".to_owned(),
        subject_overrides: Vec::new(),
        covers: Arc::new(move |book, width, height, _| {
            seen.lock().unwrap().push((book.to_owned(), width, height));
        }),
        wake: Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }),
    });
    (workers, woken, covers)
}

fn made_up_book() -> stats::Book {
    stats::Book {
        title: "A Made-up Book".to_owned(),
        authors: None,
        md5: "0123456789abcdef0123456789abcdef".to_owned(),
        series: None,
        series_index: None,
        language: None,
        paged: false,
    }
}

fn entries(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().count()
}

#[test]
fn creating_releasing_and_closing_unused_services_touch_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (workers, _, _) = workers(dir.path());
    assert!(workers.release().is_empty());
    assert!(workers.close().is_empty());
    assert_eq!(entries(dir.path()), 0);
}

#[test]
fn a_cancelled_job_that_has_not_started_never_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (workers, woken, _) = workers(dir.path());
    let (go, held) = channel::<()>();
    let first = workers.subjects.run(move |_, ()| held.recv().is_ok());
    let ran = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&ran);
    let second = workers.subjects.run(move |_, ()| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    second.cancel();
    assert!(first.try_take().is_none());
    go.send(()).unwrap();
    assert_eq!(first.wait(), Some(true));
    assert_eq!(second.wait(), None);
    assert_eq!(ran.load(Ordering::SeqCst), 0);
    workers.close();
    assert!(woken.load(Ordering::SeqCst) >= 2);
}

#[test]
fn release_stops_lookups_and_empties_the_subject_index() {
    let dir = tempfile::tempdir().unwrap();
    let (workers, _, _) = workers(dir.path());
    let lookup = workers.dictionary.run(|_, cancel| {
        while !cancel.is_cancelled() {
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    workers
        .subjects
        .run(|index, ()| {
            index.subjects.set_book(1, b"Poetry");
            index.filled = true;
        })
        .wait()
        .unwrap();
    assert!(workers.release().is_empty());
    // Ended by the release, or never started
    let _ = lookup.wait();
    let filled = workers.subjects.run(|index, ()| index.filled);
    assert_eq!(filled.wait(), Some(false));
}

#[test]
fn dictionaries_and_wikipedia_answer_without_a_network() {
    let dir = tempfile::tempdir().unwrap();
    let (workers, _, _) = workers(dir.path());
    let names = workers.dictionary.run(|d, _| d.names());
    assert_eq!(names.wait(), Some(Vec::new()));
    // An empty word is found nowhere, and nothing is asked
    let search = workers
        .wikipedia
        .run(|w, cancel| w.search("", "en", cancel).is_err());
    assert_eq!(search.wait(), Some(true));
}

/// What a second set of services finds written
fn books_recorded(dir: &Path) -> bool {
    let (workers, _, _) = workers(dir);
    workers
        .statistics
        .run(|recording, ()| {
            let book = recording.statistics.books().unwrap();
            !book.is_empty()
        })
        .wait()
        .unwrap()
}

#[test]
fn reading_time_is_written_on_release_and_at_exit() {
    for release in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (workers, _, _) = workers(dir.path());
        let now = 1_700_000_000;
        workers
            .statistics
            .run(move |recording, ()| {
                recording.enter(made_up_book(), 100, now).unwrap();
                recording.turn(PageNumber(1), now).unwrap();
                recording.turn(PageNumber(2), now + 30).unwrap();
                recording.turn(PageNumber(3), now + 60).unwrap();
            })
            .wait()
            .unwrap();
        if release {
            assert!(workers.release().is_empty());
            // The book is still open
            let open = workers
                .statistics
                .run(|recording, ()| recording.session().is_some());
            assert_eq!(open.wait(), Some(true));
            assert!(books_recorded(dir.path()));
        }
        drop(workers);
        assert!(books_recorded(dir.path()));
        assert_eq!(entries(dir.path()), 1, "no journal is left");
    }
}

#[test]
fn reading_data_is_saved_at_exit() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("a.epub");
    fs::write(&book, "made up").unwrap();
    let path = book.to_str().unwrap().to_owned();
    let (workers, _, _) = workers(dir.path());
    workers
        .records
        .run(move |reading, ()| {
            let book = reading.record(&path).unwrap();
            book.set_status(
                kashkol_services::reading_data::ReadingStatus::Finished,
                "2026-01-02",
            );
            assert!(book.has_unsaved_changes());
        })
        .wait()
        .unwrap();
    assert!(!dir.path().join("a.sdr").exists());
    assert!(workers.close().is_empty());
    let own = kashkol_services::reading_data::RecordFolders::own(&dir.path().join("data"));
    let book = dir.path().join("a.epub");
    let folder = own.own_folder(book.to_str().unwrap()).unwrap();
    let written = fs::read_to_string(folder.join("metadata.epub.lua")).unwrap();
    assert!(written.contains("complete"));
}

fn send(stream: &mut TcpStream, message: &str) {
    write!(stream, "{}{message}", message.len()).unwrap();
}

/// Reads one `length[...]` message
fn receive(stream: &mut TcpStream) -> String {
    let mut byte = [0];
    let mut length = 0;
    loop {
        stream.read_exact(&mut byte).unwrap();
        if byte[0] == b'[' {
            break;
        }
        length = length * 10 + usize::from(byte[0] - b'0');
    }
    let mut rest = vec![0; length - 1];
    stream.read_exact(&mut rest).unwrap();
    format!("[{}", String::from_utf8(rest).unwrap())
}

#[derive(Clone, Copy)]
enum User {
    Allows,
    Refuses,
    Ignores,
    Leaves,
}

#[test]
fn calibre_tells_little_and_deletes_only_with_a_yes() {
    for user in [User::Allows, User::Refuses, User::Ignores, User::Leaves] {
        calibre_session(user);
    }
}

fn calibre_session(user: User) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("books");
    let (workers, _, covers) = workers(dir.path());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let calibre = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        // The opcodes of the greeting, a book, deletion and ejecting
        send(&mut stream, r#"[9,{}]"#);
        receive(&mut stream);
        send(&mut stream, r#"[3,{}]"#);
        receive(&mut stream);
        send(
            &mut stream,
            r#"[8,{"lpath":"a.epub","length":20000,"wantsSendOkToSendbook":true,
                "metadata":{"title":"Made Up","thumbnail":[2,3,"/9j/AA=="]}}]"#,
        );
        receive(&mut stream);
        stream.write_all(&[b'x'; 20000]).unwrap();
        send(&mut stream, r#"[13,{"lpaths":["a.epub"]}]"#);
        if matches!(user, User::Leaves) {
            // Until the device hangs up
            let _ = stream.read_to_end(&mut Vec::new());
            return;
        }
        receive(&mut stream);
        receive(&mut stream);
        send(&mut stream, r#"[12,{"ejecting":true}]"#);
        receive(&mut stream);
    });

    let config = calibre::Config {
        folder: folder.clone(),
        password: None,
        device_model: "Test".to_owned(),
        app_version: "1".to_owned(),
        cover_height: 240,
        extensions: vec!["epub".to_owned()],
        may_delete: None,
    };
    let server = calibre::Server::At {
        host: "127.0.0.1".to_owned(),
        port,
    };
    let connection = workers.calibre.connect(config.clone(), server.clone());
    let connection = connection.unwrap();
    assert!(workers.calibre.connect(config, server).is_none());

    let (mut progress, mut deleted, mut done) = (0, 0, false);
    while let Some(notice) = connection.wait() {
        match notice {
            TransferEvent::Progress { .. } => progress += 1,
            TransferEvent::ConfirmDelete(request) => {
                assert_eq!(request.titles, ["Made Up"]);
                assert!(folder.join("a.epub").exists());
                match user {
                    User::Allows => request.answer(true),
                    User::Refuses => request.answer(false),
                    User::Ignores => drop(request),
                    User::Leaves => connection.disconnect(),
                }
            }
            TransferEvent::Deleted { .. } => deleted += 1,
            TransferEvent::Done(result) => {
                result.unwrap();
                done = true;
            }
            _ => {}
        }
    }
    calibre.join().unwrap();
    let allowed = matches!(user, User::Allows);
    assert_eq!(folder.join("a.epub").exists(), !allowed);
    assert_eq!(deleted, usize::from(allowed));
    assert_eq!(progress, 1, "several packets, within a second");
    assert!(done);
    assert_eq!(*covers.lock().unwrap(), [(folder.join("a.epub"), 2, 3)]);
}
