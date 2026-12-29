//! Against dropbear, the SSH server that KOReader has. DROPBEAR is the folder
//! with `dropbear` and `dropbearkey`.

use kashkol_core::{
    make_ssh_key, ConnectionPhase, ConnectionState, EReaderListener, EReaderService, SshConfig,
};
use kashkol_library::{Library, Progress, ReadingStatus};
use std::fs;
use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Listener(Mutex<Vec<ConnectionState>>);

impl EReaderListener for Listener {
    fn ereader_changed(&self, state: ConnectionState) {
        self.0.lock().unwrap().push(state);
    }
    fn library_changed(&self) {}
}

/// A folder that stands for `/mnt/us`, and the server in front of it
struct Kindle {
    dir: PathBuf,
    port: u16,
    server: Option<Child>,
}

impl Kindle {
    fn new(name: &str) -> Option<Self> {
        let Some(tools) = std::env::var_os("DROPBEAR").map(PathBuf::from) else {
            eprintln!("skipped, DROPBEAR is not set");
            return None;
        };
        let dir = std::env::temp_dir().join(format!("kashkol-ssh-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for folder in ["us/koreader", "us/books/Urdu", "keys", "bin"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        fs::write(
            dir.join("us/koreader/settings.reader.lua"),
            "return { [\"home_dir\"] = \"/mnt/us/books\", [\"SSH_autostart\"] = true }",
        )
        .unwrap();
        // As the `stat` of the e-reader's Linux. The other tests have none, as
        // the one of macOS does not know `-c`.
        if name == "all" {
            script(
                &dir.join("bin/stat"),
                "#!/bin/sh\nshift 2\nexec /usr/bin/stat -f '%z %N' \"$@\"\n",
            );
        }
        script(
            &dir.join("shell"),
            &format!(
                "#!/bin/sh\nPATH=\"{0}/bin:/usr/bin:/bin\"; export PATH\n[ -e '{0}/slow' ] && [ \"${{SSH_ORIGINAL_COMMAND#*mkdir}}\" != \"$SSH_ORIGINAL_COMMAND\" ] && sleep 30\n\
                 c=$(printf %s \"$SSH_ORIGINAL_COMMAND\" | sed 's#/mnt/us#{0}/us#g')\ncd /\n\
                 case \"$c\" in while*) sed 's#/mnt/us#{0}/us#g' | sh -c \"$c\";; *) sh -c \"$c\" | sed 's#{0}/us#/mnt/us#g';; esac\n",
                dir.display()
            ),
        );
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut kindle = Self {
            dir,
            port,
            server: None,
        };
        kindle.new_identity(&tools);
        kindle.start();
        Some(kindle)
    }

    fn new_identity(&self, tools: &Path) {
        let key = self.dir.join("host");
        let _ = fs::remove_file(&key);
        let made = Command::new(tools.join("dropbearkey"))
            .args(["-t", "ed25519", "-f"])
            .arg(&key)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(made.success());
    }

    fn start(&mut self) {
        let tools = PathBuf::from(std::env::var_os("DROPBEAR").unwrap());
        self.server = Some(
            Command::new(tools.join("dropbear"))
                .args(["-F", "-E", "-s", "-p", &format!("127.0.0.1:{}", self.port)])
                .arg("-r")
                .arg(self.dir.join("host"))
                .arg("-D")
                .arg(self.dir.join("keys"))
                .arg("-P")
                .arg(self.dir.join("pid"))
                .arg("-c")
                .arg(self.dir.join("shell"))
                .stderr(fs::File::create(self.dir.join("log")).unwrap())
                .spawn()
                .unwrap(),
        );
        while std::net::TcpStream::connect(("127.0.0.1", self.port)).is_err() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// As when it falls asleep: the server and all its connections are gone
    fn stop(&mut self) {
        if let Some(mut server) = self.server.take() {
            let _ = Command::new("pkill")
                .args(["-P", &server.id().to_string()])
                .status();
            let _ = server.kill();
            let _ = server.wait();
        }
    }

    fn allow(&self, key: &str) {
        let path = self.dir.join("keys/authorized_keys");
        fs::write(&path, format!("{key}\n")).unwrap();
        private(&path, 0o600);
        private(&self.dir.join("keys"), 0o700);
    }

    fn config(&self) -> SshConfig {
        SshConfig {
            host: "127.0.0.1".into(),
            port: self.port,
            user: std::env::var("USER").unwrap(),
            key: self.dir.join("mine/key"),
            known_hosts: self.dir.join("mine/known hosts"),
            folder: None,
        }
    }

    fn backups(&self) -> PathBuf {
        self.dir.join("mine/backups")
    }

    fn books(&self) -> PathBuf {
        self.dir.join("us/books")
    }
}

impl Drop for Kindle {
    fn drop(&mut self) {
        self.stop();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn private(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn script(path: &Path, text: &str) {
    fs::File::create(path)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    private(path, 0o755);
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
            start.elapsed() < Duration::from_secs(40),
            "{what}: {state:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn connected(service: &EReaderService) -> ConnectionState {
    wait(service, "connecting", |s| {
        s.phase == ConnectionPhase::Connected
    })
}

fn library(dir: &Path, names: &[&str]) -> (Library, Vec<i64>) {
    let library = Library::create(dir.join("Library")).unwrap();
    let ids = names
        .iter()
        .map(|name| {
            fs::write(dir.join(name), name.repeat(3000)).unwrap();
            library.add(dir.join(name)).unwrap().book_id
        })
        .collect();
    (library, ids)
}

#[test]
fn send_read_and_remove() {
    let Some(kindle) = Kindle::new("all") else {
        return;
    };
    let names = [
        "گلستان - سعدی.fb2",
        "ঠাকুরমার ঝুলি - দক্ষিণারঞ্জন.fb2",
        "It's $HOME - \"A\" B.fb2",
    ];
    let (library, ids) = library(&kindle.dir, &names[..2]);
    let odd = kindle.books().join(names[2]);
    fs::write(&odd, "x").unwrap();
    fs::write(kindle.books().join("Urdu/.hidden.epub"), "x").unwrap();
    fs::write(kindle.books().join(".kashkol-old.part"), "x").unwrap();
    let settings = fs::read(kindle.dir.join("us/koreader/settings.reader.lua")).unwrap();

    let key = make_ssh_key(&kindle.config().key).unwrap();
    assert!(key.starts_with("ecdsa-sha2-nistp256 ") && !key.contains('\n'));
    assert_eq!(make_ssh_key(&kindle.config().key).unwrap(), key);
    kindle.allow(&key);

    let listener = Arc::new(Listener::default());
    let service = EReaderService::start_ssh(
        library.clone(),
        kindle.config(),
        kindle.backups(),
        listener.clone(),
    );
    let state = connected(&service);
    assert!(state.over_ssh && state.error.is_none());
    assert_eq!(state.ereader.unwrap().name, "Kindle");
    assert!(state.free_space.unwrap() > 0);
    assert_eq!(state.books.len(), 1, "{:?}", state.books);
    assert_eq!(
        (state.books[0].path.as_str(), state.books[0].size),
        (names[2], Some(1))
    );
    assert!(!kindle.books().join(".kashkol-old.part").exists());

    service.send_books(ids.clone()).unwrap();
    let state = wait(&service, "sending", |s| {
        s.phase == ConnectionPhase::Connected && s.books.len() == 3
    });
    assert_eq!(state.error, None);
    for id in &ids {
        let file = library.book(*id).unwrap().files.remove(0);
        let there = fs::read(kindle.books().join(&file.name)).unwrap();
        assert!(there == fs::read(&file.path).unwrap(), "{}", file.name);
        assert!(state.books.iter().any(|b| b.book_id == Some(*id)));
    }
    let boats = listener.0.lock().unwrap().clone();
    assert!(boats.iter().any(|s| s
        .sending
        .as_ref()
        .is_some_and(|b| b.finished && b.sent == 2)));

    // One is read, with the progress beside the book, and one with it in
    // KOReader's own folder
    let sidecar = |progress: f64| {
        format!("return {{ [\"percent_finished\"] = {progress}, [\"summary\"] = {{ [\"status\"] = \"reading\" }}, [\"annotations\"] = {{ [1] = {{ [\"text\"] = \"ایک\", [\"drawer\"] = \"lighten\", [\"pos0\"] = \"/a.0\", [\"pos1\"] = \"/a.3\" }} }} }}")
    };
    let central = format!("us/koreader/docsettings{}", kindle.books().display());
    for (i, folder) in ["us/books", &central].iter().enumerate() {
        let name = library.book(ids[i]).unwrap().files.remove(0).name;
        let folder = kindle.dir.join(folder).join(name.replace(".fb2", ".sdr"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("metadata.fb2.lua"),
            sidecar(0.25 * (i + 1) as f64),
        )
        .unwrap();
    }
    service.read_progress().unwrap();
    let state = wait(&service, "syncing", |s| {
        s.phase == ConnectionPhase::Connected
            && s.last_progress_report
                .as_ref()
                .is_some_and(|r| !r.updated.is_empty())
    });
    let report = state.last_progress_report.unwrap();
    assert_eq!(
        (report.updated.len(), report.problems.len()),
        (2, 0),
        "{report:?}"
    );
    for (id, progress) in ids.iter().zip([25.0, 50.0]) {
        let book = library.book(*id).unwrap();
        assert_eq!(book.reading.progress, Some(Progress(progress)));
        assert_eq!(book.reading.status, ReadingStatus::Reading);
        assert_eq!(library.highlights(*id).unwrap().len(), 1);
    }

    let name = library.book(ids[0]).unwrap().files.remove(0).name;
    service
        .delete_books(vec![name.clone(), names[2].into()])
        .unwrap();
    wait(&service, "removing", |s| {
        s.phase == ConnectionPhase::Connected && s.books.len() == 1
    });
    assert!(!kindle.books().join(&name).exists() && !odd.exists());
    let progress = kindle.books().join(name.replace(".fb2", ".sdr"));
    assert!(progress.join("metadata.fb2.lua").exists(), "only read");
    assert_eq!(
        fs::read(kindle.dir.join("us/koreader/settings.reader.lua")).unwrap(),
        settings
    );
    service
        .delete_books(vec!["../koreader/settings.reader.lua".into()])
        .unwrap();
    wait(&service, "refusing", |s| {
        s.phase == ConnectionPhase::Connected && s.error.is_some()
    });
    service.eject().unwrap();
    wait(&service, "ending", |s| s.phase == ConnectionPhase::Off);
    assert!(kindle.dir.join("us/koreader/settings.reader.lua").exists());
}

#[test]
fn an_ereader_that_falls_asleep() {
    let Some(mut kindle) = Kindle::new("sleep") else {
        return;
    };
    let (library, ids) = library(&kindle.dir, &["One - A.fb2", "Two - B.fb2"]);
    kindle.allow(&make_ssh_key(&kindle.config().key).unwrap());
    let service = EReaderService::start_ssh(
        library.clone(),
        kindle.config(),
        kindle.backups(),
        Arc::new(Listener::default()),
    );
    connected(&service);
    fs::write(kindle.dir.join("slow"), "").unwrap();
    service.send_books(ids).unwrap();
    wait(&service, "the first book", |s| s.sending.is_some());
    std::thread::sleep(Duration::from_millis(700));
    kindle.stop();
    wait(&service, "noticing", |s| s.activity.starts_with("Waiting"));
    fs::remove_file(kindle.dir.join("slow")).unwrap();
    kindle.start();
    let state = wait(&service, "going on", |s| {
        s.phase == ConnectionPhase::Connected && s.books.len() == 2
    });
    assert_eq!(state.error, None);
    assert!(
        state.books.iter().all(|b| b.size == Some(33_000)),
        "{state:?}"
    );
    let left: Vec<_> = fs::read_dir(kindle.books())
        .unwrap()
        .map(|f| f.unwrap().file_name())
        .filter(|n| n.to_string_lossy().starts_with(".kashkol"))
        .collect();
    assert!(left.is_empty(), "{left:?}");

    // Gone and back while nothing was going on
    let gone = library.book(1).unwrap().files.remove(0).name;
    kindle.stop();
    kindle.start();
    service.delete_books(vec![gone.clone()]).unwrap();
    wait(&service, "removing after a break", |s| {
        s.phase == ConnectionPhase::Connected && s.books.len() == 1
    });
    assert!(!kindle.books().join(gone).exists());

    let since = Instant::now();
    drop(service);
    assert!(since.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_wrong_key_and_another_ereader() {
    let Some(mut kindle) = Kindle::new("keys") else {
        return;
    };
    let (library, _) = library(&kindle.dir, &[]);
    let key = make_ssh_key(&kindle.config().key).unwrap();
    kindle.allow(&make_ssh_key(&kindle.dir.join("other/key")).unwrap());
    let backups = kindle.backups();
    let start = |config| {
        let listener = Arc::new(Listener::default());
        EReaderService::start_ssh(library.clone(), config, backups.clone(), listener)
    };
    let refused = |config, words: &str| {
        let service = start(config);
        let state = wait(&service, "an error", |s| s.error.is_some());
        let error = state.error.unwrap();
        assert!(error.contains(words), "{error}");
        assert_eq!(state.phase, ConnectionPhase::Waiting);
    };
    refused(kindle.config(), "does not accept the key");
    kindle.allow(&key);
    connected(&start(kindle.config()));

    refused(
        SshConfig {
            folder: Some("/mnt/us/nothing".into()),
            ..kindle.config()
        },
        "no folder /mnt/us/nothing",
    );
    refused(
        SshConfig {
            port: 1,
            ..kindle.config()
        },
        "cannot be reached",
    );

    kindle.stop();
    kindle.new_identity(&PathBuf::from(std::env::var_os("DROPBEAR").unwrap()));
    kindle.start();
    std::thread::sleep(Duration::from_millis(200));
    refused(kindle.config(), "not the e-reader that Kashkol knows");
    fs::remove_file(kindle.config().known_hosts).unwrap();
    connected(&start(kindle.config()));
}

#[test]
fn backups() {
    let Some(kindle) = Kindle::new("backup") else {
        return;
    };
    let koreader = kindle.dir.join("us/koreader");
    let put = |place: &str, contents: &[u8]| {
        let path = kindle.dir.join("us").join(place);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    };
    // Bytes that are not text, and no line end at the end
    let odd: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
    let kept = [
        "koreader/settings/It's $HOME.lua",
        "koreader/settings/SSH/authorized_keys",
        "koreader/docsettings/mnt/us/books/a.sdr/metadata.epub.lua",
        "koreader/hashdocsettings/ab/abcd.sdr/metadata.pdf.lua",
        "koreader/history.lua",
        "books/Urdu/گلستان.sdr/metadata.epub.lua",
        "books/Urdu/گلستان.sdr/custom_metadata.lua",
        "documents/b.sdr/metadata.pdf.lua",
    ];
    for place in kept {
        // The server's shell takes `/mnt/us` for the folder it stands for
        let there = format!("docsettings{}/us", kindle.dir.display());
        put(&place.replace("docsettings/mnt/us", &there), &odd);
    }
    put("koreader/settings/empty.lua", b"");
    for place in [
        "koreader/settings/bookinfo_cache.sqlite3",
        "koreader/cache/x",
        "koreader/reader.lua",
        "books/a.epub",
        "documents/b.sdr/amazon.yjr",
    ] {
        put(place, b"x");
    }
    let database = koreader.join("settings/statistics.sqlite3");
    let made = Command::new("/usr/bin/sqlite3")
        .arg(&database)
        .arg("CREATE TABLE book(title); INSERT INTO book VALUES('one');")
        .status()
        .unwrap();
    assert!(made.success());

    let (library, _) = library(&kindle.dir, &[]);
    kindle.allow(&make_ssh_key(&kindle.config().key).unwrap());
    let start = || {
        EReaderService::start_ssh(
            library.clone(),
            kindle.config(),
            kindle.backups(),
            Arc::new(Listener::default()),
        )
    };
    // What a backup left that was cut off
    fs::create_dir_all(kindle.backups().join("Kindle/.unfinished-x")).unwrap();
    let service = start();
    let state = connected(&service);
    assert_eq!(state.error, None);
    let first = state.last_backup.expect("made at the first connection");
    assert!(first.problems.is_empty(), "{:?}", first.problems);
    let files = first.folder.join("Files");
    for place in kept {
        assert!(fs::read(files.join(place)).unwrap() == odd, "{place}");
    }
    let mut found = Vec::new();
    let mut folders = vec![files.clone()];
    while let Some(folder) = folders.pop() {
        for file in fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()) {
            if file.is_dir() {
                folders.push(file);
            } else {
                found.push(file);
            }
        }
    }
    assert_eq!(found.len(), kept.len() + 3, "{found:#?}");
    let count = Command::new("/usr/bin/sqlite3")
        .arg(files.join("koreader/settings/statistics.sqlite3"))
        .arg("SELECT title FROM book")
        .output()
        .unwrap();
    assert_eq!(count.stdout, b"one\n");
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&first.folder), mode(&found[0])), (0o700, 0o600));
    }
    drop(service);
    let all = || {
        fs::read_dir(kindle.backups().join("Kindle"))
            .unwrap()
            .count()
    };
    assert_eq!(all(), 1);

    // Not a second time on the same day, unless asked
    let service = start();
    assert_eq!(
        connected(&service).last_backup.unwrap().folder,
        first.folder
    );
    assert_eq!(all(), 1);
    std::thread::sleep(Duration::from_millis(1100));
    private(&koreader.join("history.lua"), 0o000);
    fs::write(&database, [b"SQLite format 3\0".as_slice(), &odd].concat()).unwrap();
    service.back_up().unwrap();
    let state = wait(&service, "a second backup", |s| {
        s.phase == ConnectionPhase::Connected
            && s.last_backup
                .as_ref()
                .is_some_and(|b| b.folder != first.folder)
    });
    let second = state.last_backup.unwrap();
    assert_eq!(second.problems.len(), 2, "{:?}", second.problems);
    assert!(second.problems[0].starts_with("koreader/history.lua"));
    assert!(second.problems[1].starts_with("koreader/settings/statistics.sqlite3"));
    assert!(first.folder.exists() && all() == 2);

    // One that cannot be written leaves the connection as it is
    private(&kindle.backups().join("Kindle"), 0o500);
    service.back_up().unwrap();
    let state = wait(&service, "failing", |s| {
        s.phase == ConnectionPhase::Connected && s.error.is_some()
    });
    private(&kindle.backups().join("Kindle"), 0o700);
    assert!(state
        .error
        .unwrap()
        .starts_with("KOReader was not backed up"));
    assert_eq!(state.last_backup, Some(second));
}

#[test]
fn kashkol_data_is_read_too() {
    let Some(kindle) = Kindle::new("kashkol") else {
        return;
    };
    // As the `stat` of the e-reader's Linux, for the times
    script(
        &kindle.dir.join("bin/stat"),
        "#!/bin/sh\n[ \"$2\" = %Y ] && exec /usr/bin/stat -f %m \"$3\"\nexit 1\n",
    );
    let us = kindle.dir.join("us");
    let put = |place: String, contents: &str| {
        let path = us.join(place);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    };
    let store = "kashkol/data/store";
    // The server's shell takes `/mnt/us` for the folder it stands for
    let noted = format!("{store}/docsettings{}/books", us.display());
    let at = |n: u32| {
        format!(r#"return {{ ["last_xpointer"] = "/body/p[{n}]", ["percent_finished"] = 0.{n} }}"#)
    };
    put("books/A - X.epub".into(), "x");
    put("books/B - Y.epub".into(), "y");
    put("books/A - X.sdr/metadata.epub.lua".into(), &at(2));
    put(format!("{noted}/A - X.sdr/metadata.epub.lua"), &at(7));
    put(format!("{noted}/B - Y.sdr/metadata.epub.lua"), &at(4));
    put(format!("{store}/done"), "version 1\n");

    let (library, ids) = library(&kindle.dir, &["A - X.epub", "B - Y.epub"]);
    kindle.allow(&make_ssh_key(&kindle.config().key).unwrap());
    let service = EReaderService::start_ssh(
        library.clone(),
        kindle.config(),
        kindle.backups(),
        Arc::new(Listener::default()),
    );
    let state = connected(&service);
    assert_eq!(state.error, None);
    assert_eq!(state.last_progress_report.unwrap().updated.len(), 2);
    for (id, progress) in ids.iter().zip([70.0, 40.0]) {
        assert_eq!(
            library.book(*id).unwrap().reading.progress,
            Some(Progress(progress))
        );
    }
    let files = state.last_backup.unwrap().folder.join("Files");
    assert_eq!(
        fs::read_to_string(files.join(store).join("done")).unwrap(),
        "version 1\n"
    );
}

/// Makes a file on the e-reader, last changed `age` seconds ago
fn put_aged(us: &Path, place: &str, contents: &str, age: u64) {
    let path = us.join(place);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, contents).unwrap();
    let then = std::time::SystemTime::now() - Duration::from_secs(age);
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(then).unwrap();
}

fn progress_sidecar(progress: u32) -> String {
    format!(r#"return {{ ["percent_finished"] = 0.{progress} }}"#)
}

#[test]
fn the_record_that_koreader_would_open_is_read() {
    let Some(kindle) = Kindle::new("records") else {
        return;
    };
    let us = kindle.dir.join("us");
    let names = ["A - X.epub", "B - Y.epub", "C - Z.epub"];
    let (library, ids) = library(&kindle.dir, &names);
    put_aged(&us, "books/A - X.epub", "x", 0);
    put_aged(&us, "books/B - Y.epub", "y", 0);
    put_aged(&us, "books/C - Z.epub", "z", 0);
    let central = format!("koreader/docsettings{}/books", us.display());
    // The newer one, though not beside the book
    let beside = "books/A - X.sdr/metadata.epub.lua";
    put_aged(&us, beside, &progress_sidecar(20), 1000);
    let elsewhere = format!("{central}/A - X.sdr/metadata.epub.lua");
    put_aged(&us, &elsewhere, &progress_sidecar(70), 10);
    // Only by the file's hash, which is the MD5 of "y"
    let by_hash = "koreader/hashdocsettings/41/415290769594460e2e485922904f345d.sdr";
    put_aged(
        &us,
        &format!("{by_hash}/metadata.epub.lua"),
        &progress_sidecar(40),
        10,
    );
    // An empty one is passed over, for the copy kept of an earlier one
    let empty = "books/C - Z.sdr/metadata.epub.lua";
    put_aged(&us, empty, "return {}", 10);
    put_aged(&us, &format!("{empty}.old"), &progress_sidecar(30), 1000);

    kindle.allow(&make_ssh_key(&kindle.config().key).unwrap());
    let service = EReaderService::start_ssh(
        library.clone(),
        kindle.config(),
        kindle.backups(),
        Arc::new(Listener::default()),
    );
    let state = connected(&service);
    assert_eq!(state.error, None);
    let read: Vec<Option<f64>> = ids
        .iter()
        .map(|id| library.book(*id).unwrap().reading.progress.map(|p| p.0))
        .collect();
    assert_eq!(read, [Some(70.0), Some(40.0), Some(30.0)]);
}

/// Sends one book and waits until it has gone and the list is read anew
fn send(service: &EReaderService, listener: &Listener, id: i64) {
    let gone = || {
        let states = listener.0.lock().unwrap();
        let finished = states
            .iter()
            .filter(|s| s.sending.as_ref().is_some_and(|b| b.finished));
        finished.count()
    };
    let before = gone();
    service.send_books(vec![id]).unwrap();
    wait(service, "sending", |s| {
        s.phase == ConnectionPhase::Connected && gone() > before
    });
}

fn files_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn retitle(library: &Library, id: i64, title: &str) -> String {
    let update = kashkol_library::DetailsChange {
        title: Some(title.into()),
        ..Default::default()
    };
    library.update(id, update).unwrap().files.remove(0).name
}

#[test]
fn a_book_sent_again_replaces_the_copy_sent_before() {
    let Some(kindle) = Kindle::new("resend") else {
        return;
    };
    // Of two folders there is only the one for books
    fs::remove_dir(kindle.books().join("Urdu")).unwrap();
    let (library, ids) = library(&kindle.dir, &["First - Writer.fb2"]);
    kindle.allow(&make_ssh_key(&kindle.config().key).unwrap());
    let listener = Arc::new(Listener::default());
    let service = EReaderService::start_ssh(
        library.clone(),
        kindle.config(),
        kindle.backups(),
        listener.clone(),
    );
    connected(&service);
    send(&service, &listener, ids[0]);

    retitle(&library, ids[0], "Second");
    send(&service, &listener, ids[0]);
    assert_eq!(files_in(&kindle.books()), ["First - Writer.fb2"]);
    let state = service.state();
    assert_eq!(state.error, None);
    assert_eq!(state.books[0].book_id, Some(ids[0]));

    // Something else is under that name now, which was not sent from here
    let theirs = kindle.books().join("First - Writer.fb2");
    fs::write(&theirs, "a file of the reader's own").unwrap();
    let name = retitle(&library, ids[0], "Third");
    send(&service, &listener, ids[0]);
    assert_eq!(
        fs::read_to_string(&theirs).unwrap(),
        "a file of the reader's own"
    );
    assert_eq!(
        files_in(&kindle.books()),
        ["First - Writer.fb2", name.as_str()]
    );
}
