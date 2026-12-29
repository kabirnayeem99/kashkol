//! The Kindle's side of calibre's connection against the Mac's, which takes the
//! place of calibre: books are sent, listed and deleted.

use kashkol_calibre::{connect, Cancel, Config, End, Event, Server};
use kashkol_koreader::{BookToSend, ServerConfig, WirelessDevice, WirelessServer};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;

const PASSWORD: &str = "کتاب";

fn server() -> WirelessServer {
    WirelessServer::start(ServerConfig {
        port: Some(0),
        password: PASSWORD.into(),
        library_name: "Books".into(),
        library_uuid: "1".into(),
        discoverable: false,
    })
    .unwrap()
}

fn config(folder: &Path, password: &str) -> Config {
    Config {
        folder: folder.into(),
        password: Some(password.into()),
        device_model: "Kindle Paperwhite 4".into(),
        app_version: "0.1.0".into(),
        cover_height: 300,
        extensions: kashkol_calibre::EXTENSIONS
            .iter()
            .map(|e| (*e).to_owned())
            .collect(),
        may_delete: Some(Arc::new(|_| true)),
    }
}

fn book(folder: &Path, name: &str, size: usize) -> BookToSend {
    let file = folder.join("from the mac");
    let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    fs::write(&file, bytes).unwrap();
    BookToSend {
        file,
        path_on_ereader: name.into(),
        uuid: name.into(),
        title: name.into(),
        authors: vec!["سعدی".into()],
        ..BookToSend::default()
    }
}

fn paths(mac: &mut WirelessDevice) -> Vec<String> {
    let mut paths: Vec<String> = mac.books().unwrap().into_iter().map(|b| b.path).collect();
    paths.sort();
    paths
}

/// Runs the Kindle's side while `work` plays the Mac's
fn connected(folder: &Path, work: impl FnOnce(&mut WirelessDevice)) -> End {
    let mac = server();
    let at = Server::At {
        host: "127.0.0.1".into(),
        port: mac.port(),
    };
    let config = config(folder, PASSWORD);
    thread::scope(|scope| {
        let kindle = scope.spawn(|| connect(&config, &at, &Cancel::default(), &mut |_: Event| {}));
        let mut ereader = mac.accept().unwrap();
        work(&mut ereader);
        ereader.eject().unwrap();
        kindle.join().unwrap().unwrap()
    })
}

#[test]
fn books_are_sent_listed_and_deleted() {
    let kindle = tempfile::tempdir().unwrap();
    let mac = tempfile::tempdir().unwrap();
    let end = connected(kindle.path(), |ereader| {
        assert_eq!(ereader.info().model, "Kindle Paperwhite 4");
        ereader.ensure_uuid().unwrap();
        assert!(ereader.free_space().unwrap() > 0);
        assert_eq!(paths(ereader), [""; 0]);
        for (name, size) in [("کتاب/گلستان.epub", 100_000), ("b.pdf", 1)] {
            let sent = book(mac.path(), name, size);
            ereader.send_book(&sent, &mut |_, _| {}).unwrap();
            assert_eq!(
                fs::read(kindle.path().join(name)).unwrap(),
                fs::read(&sent.file).unwrap()
            );
        }
        assert_eq!(paths(ereader), ["b.pdf", "کتاب/گلستان.epub"]);
        ereader.delete_books(&["b.pdf".into()]).unwrap();
        assert!(!kindle.path().join("b.pdf").exists());
        assert_eq!(paths(ereader), ["کتاب/گلستان.epub"]);
    });
    assert_eq!(end, End::Ejected);
    // And what was received is still listed the next time
    connected(kindle.path(), |ereader| {
        assert_eq!(paths(ereader), ["کتاب/گلستان.epub"]);
    });
}

#[test]
fn a_wrong_password_is_refused_on_both_sides() {
    let folder = tempfile::tempdir().unwrap();
    let mac = server();
    let at = Server::At {
        host: "127.0.0.1".into(),
        port: mac.port(),
    };
    let config = config(folder.path(), "wrong");
    thread::scope(|scope| {
        let kindle = scope.spawn(|| connect(&config, &at, &Cancel::default(), &mut |_| {}));
        assert!(matches!(
            mac.accept(),
            Err(kashkol_koreader::Error::WrongPassword)
        ));
        assert!(matches!(
            kindle.join().unwrap(),
            Err(kashkol_calibre::Error::WrongPassword)
        ));
    });
}
