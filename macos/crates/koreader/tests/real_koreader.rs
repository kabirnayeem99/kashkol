//! Tests against KOReader's own client code. They need luajit, and the files of
//! its calibre plugin, which are not included as they have another license:
//!
//! KOREADER_CALIBRE_PLUGIN=/path/to/calibre.koplugin cargo test -p kashkol-koreader

use kashkol_koreader::{
    BookToSend, Error, KoreaderStatus, ServerConfig, WirelessDevice, WirelessServer,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

struct Setup {
    dir: PathBuf,
    plugin: PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn setup(name: &str) -> Option<Setup> {
    let Some(plugin) = std::env::var_os("KOREADER_CALIBRE_PLUGIN") else {
        eprintln!("skipped, KOREADER_CALIBRE_PLUGIN is not set");
        return None;
    };
    let dir = std::env::temp_dir().join(format!("kashkol-{name}-{}", std::process::id()));
    fs::create_dir_all(dir.join("inbox")).unwrap();
    Some(Setup {
        dir,
        plugin: plugin.into(),
    })
}

impl Setup {
    fn inbox(&self) -> PathBuf {
        self.dir.join("inbox")
    }

    fn server(&self, password: &str) -> WirelessServer {
        let server = WirelessServer::start(ServerConfig {
            port: Some(0),
            password: password.into(),
            library_name: "Kashkol کشکول".into(),
            library_uuid: "lib".into(),
            discoverable: false,
        })
        .unwrap();
        let stopper = server.stopper();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(20));
            stopper.stop();
        });
        server
    }

    fn koreader(&self, server: &WirelessServer, password: &str, free: u64) -> Child {
        Command::new("luajit")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/koreader.lua"))
            .args([&self.plugin, &self.inbox()])
            .arg(server.port().to_string())
            .arg(password)
            .env("FREE_SPACE", free.to_string())
            .spawn()
            .unwrap()
    }

    fn book(&self, name: &str, size: usize) -> (BookToSend, Vec<u8>) {
        let contents: Vec<u8> = (0..size).map(|i| (i * 7 % 251) as u8).collect();
        let file = self.dir.join("source");
        fs::write(&file, &contents).unwrap();
        let book = BookToSend {
            file,
            path_on_ereader: name.into(),
            uuid: format!("uuid-{name}"),
            title: name.into(),
            authors: vec!["سعدی".into()],
            ..BookToSend::default()
        };
        (book, contents)
    }
}

fn send(device: &mut WirelessDevice, book: &BookToSend) -> Result<(), Error> {
    device.send_book(book, &mut |_, _| {})
}

#[test]
fn whole_session() {
    let Some(s) = setup("session") else { return };
    let server = s.server("");
    let mut client = s.koreader(&server, "", 5_000_000_000);
    let mut device = server.accept().unwrap();
    assert_eq!(device.info().model, "KindlePaperWhite4");
    assert!(device.info().accepted_extensions.contains(&"epub".into()));
    device.ensure_uuid().unwrap();
    let uuid = device.info().uuid.clone();
    assert!(uuid.is_some());
    assert!(device.books().unwrap().is_empty());

    let (urdu, contents) = s.book("گلستان - سعدی.epub", 300_001);
    send(&mut device, &urdu).unwrap();
    assert_eq!(
        fs::read(s.inbox().join(&urdu.path_on_ereader)).unwrap(),
        contents
    );
    let (nested, _) = s.book("folder/b.pdf", 1);
    send(&mut device, &nested).unwrap();
    let (again, contents) = s.book("گلستان - سعدی.epub", 5000);
    send(&mut device, &again).unwrap();
    assert_eq!(
        fs::read(s.inbox().join(&again.path_on_ereader)).unwrap(),
        contents
    );

    let books = device.books().unwrap();
    assert_eq!(books.len(), 2);
    assert_eq!(books[0].path, urdu.path_on_ereader);
    assert_eq!(books[0].uuid.as_deref(), Some(urdu.uuid.as_str()));
    assert_eq!(books[0].authors, ["سعدی"]);
    assert_eq!(books[0].size, Some(5000));

    assert_eq!(device.sidecar(&urdu.path_on_ereader).unwrap(), None);
    let sdr = s.inbox().join("گلستان - سعدی.sdr");
    fs::create_dir(&sdr).unwrap();
    let padding = "x".repeat(20_000);
    fs::write(
        sdr.join("metadata.epub.lua"),
        format!("return {{ [\"percent_finished\"] = 0.5, [\"summary\"] = {{ [\"status\"] = \"reading\" }}, [\"p\"] = \"{padding}\" }}"),
    )
    .unwrap();
    let state = device.sidecar(&urdu.path_on_ereader).unwrap().unwrap();
    assert_eq!(
        (state.progress, state.status),
        (Some(50.0), Some(KoreaderStatus::Reading))
    );

    device
        .delete_books(&[nested.path_on_ereader.clone(), "not there.epub".into()])
        .unwrap();
    assert!(!s.inbox().join("folder/b.pdf").exists());
    device.keep_alive().unwrap();
    assert_eq!(device.books().unwrap().len(), 1);
    device.eject().unwrap();
    assert!(client.wait().unwrap().success());

    let mut client = s.koreader(&server, "", 1_000_000);
    let mut device = server.accept().unwrap();
    assert_eq!(device.info().uuid, uuid);
    assert_eq!(device.books().unwrap().len(), 1);
    let (large, _) = s.book("large.epub", 2_000_000);
    assert!(matches!(
        send(&mut device, &large),
        Err(Error::NoSpace { .. })
    ));
    device.eject().unwrap();
    assert!(client.wait().unwrap().success());
}

#[test]
fn passwords() {
    let Some(s) = setup("password") else { return };
    let server = s.server("راز");
    let mut client = s.koreader(&server, "wrong", 1);
    assert!(matches!(server.accept(), Err(Error::WrongPassword)));
    assert_eq!(client.wait().unwrap().code(), Some(4));
    let mut client = s.koreader(&server, "راز", 1);
    server.accept().unwrap().eject().unwrap();
    assert!(client.wait().unwrap().success());
}
