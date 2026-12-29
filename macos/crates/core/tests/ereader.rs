use kashkol_core::{
    ConnectionPhase, ConnectionState, EReaderListener, EReaderService, Sending, WirelessSettings,
};
use kashkol_library::{KoreaderStars, Library, Progress, ReadingStatus};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Listener(AtomicU32, Mutex<Vec<Sending>>);

impl EReaderListener for Listener {
    fn ereader_changed(&self, state: ConnectionState) {
        if let Some(sending) = state.sending {
            self.1.lock().unwrap().push(sending);
        }
    }
    fn library_changed(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn wait(
    service: &EReaderService,
    what: &str,
    done: impl Fn(&ConnectionState) -> bool,
) -> ConnectionState {
    let start = Instant::now();
    loop {
        let state = service.state();
        if done(&state) {
            return state;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "{what}: {state:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn send_read_and_read_progress() {
    let Some(plugin) = std::env::var_os("KOREADER_CALIBRE_PLUGIN") else {
        eprintln!("skipped, KOREADER_CALIBRE_PLUGIN is not set");
        return;
    };
    let dir = std::env::temp_dir().join(format!("kashkol-core-device-{}", std::process::id()));
    let inbox = dir.join("inbox");
    fs::create_dir_all(&inbox).unwrap();
    let library = Library::create(dir.join("Books")).unwrap();
    let mut ids = Vec::new();
    for name in [
        "گلستان - سعدی.fb2",
        "Second - Writer.fb2",
        "Cannot - Send.azw3",
    ] {
        fs::write(dir.join(name), name).unwrap();
        ids.push(library.add(dir.join(name)).unwrap().book_id);
    }

    let listener = Arc::new(Listener::default());
    let settings = WirelessSettings {
        port: Some(0),
        ..WirelessSettings::default()
    };
    let service = EReaderService::start(library.clone(), settings, listener.clone()).unwrap();
    assert!(
        service.send_books(ids.clone()).is_err(),
        "nothing is connected"
    );
    let port = service.state().port.unwrap();
    let connect = || {
        Command::new("luajit")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../koreader/tests/koreader.lua"))
            .args([&plugin, inbox.as_os_str()])
            .args([&port.to_string(), ""])
            .spawn()
            .unwrap()
    };
    let ready = |s: &ConnectionState| s.phase == ConnectionPhase::Connected;
    let mut client = connect();
    wait(&service, "connect", ready);

    service.send_books(ids.clone()).unwrap();
    let state = wait(&service, "send", |s| ready(s) && s.books.len() == 2);
    assert_eq!(state.books[0].book_id, Some(ids[0]));
    assert!(state.error.unwrap().contains("Cannot"));
    assert_eq!(state.sending, None);
    {
        let seen = listener.1.lock().unwrap();
        let last = seen.last().unwrap();
        assert_eq!(
            (last.finished, last.total, last.sent, last.failed),
            (true, 3, 2, 1)
        );
        assert!(seen.iter().any(|s| s.title == "Second" && s.sent == 1));
        // A book counts only after the e-reader has read it
        assert!(seen.iter().all(|s| s.progress == 0.0 || s.sent < 2));
        assert!(seen.windows(2).all(|w| w[0].sent <= w[1].sent));
    }
    assert!(inbox.join("گلستان - سعدی.fb2").exists());

    service.eject().unwrap();
    assert!(client.wait().unwrap().success());
    wait(&service, "eject", |s| {
        s.phase == ConnectionPhase::Waiting && s.ereader.is_none()
    });
    fs::create_dir(inbox.join("گلستان - سعدی.sdr")).unwrap();
    fs::write(
        inbox.join("گلستان - سعدی.sdr/metadata.fb2.lua"),
        r#"return { ["percent_finished"] = 0.25, ["summary"] = { ["status"] = "reading", ["rating"] = 5, ["modified"] = "2026-12-24" },
        ["annotations"] = { { ["drawer"] = "lighten", ["text"] = "متن", ["pageno"] = 3 } } }"#,
    )
    .unwrap();
    let mut client = connect();
    let state = wait(&service, "sync", |s| {
        ready(s) && s.last_progress_report.is_some()
    });
    let report = state.last_progress_report.unwrap();
    assert_eq!(
        (report.updated.len(), report.without_progress),
        (1, 1),
        "{report:?}"
    );
    assert_eq!(listener.0.load(Ordering::SeqCst), 1);
    let book = library.book(ids[0]).unwrap();
    assert_eq!(book.reading.progress, Some(Progress(25.0)));
    assert_eq!(
        (book.reading.status, book.reading.koreader_stars),
        (ReadingStatus::Reading, Some(KoreaderStars(5)))
    );
    assert_eq!(library.highlights(ids[0]).unwrap()[0].text, "متن");

    let update = kashkol_library::DetailsChange {
        title: Some("Renamed".into()),
        ..Default::default()
    };
    library.update(ids[0], update).unwrap();
    service.send_books(vec![ids[0]]).unwrap();
    service.read_progress().unwrap();
    let state = wait(&service, "second sync", |s| {
        ready(s)
            && s.last_progress_report
                .as_ref()
                .is_some_and(|r| r.unchanged == 1)
    });
    assert_eq!(state.books.len(), 2);
    assert!(!inbox.join("Renamed - سعدی.fb2").exists());

    service
        .delete_books(vec!["Second - Writer.fb2".into()])
        .unwrap();
    wait(&service, "delete", |s| ready(s) && s.books.len() == 1);
    drop(service);
    assert!(client.wait().unwrap().success());
    fs::remove_dir_all(dir).unwrap();
}
