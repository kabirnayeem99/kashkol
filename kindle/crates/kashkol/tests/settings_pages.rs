//! The settings pages for SSH, the dictionaries, the keyboard and USB, driven
//! by taps. `KASHKOL_BLESS=1` rewrites their pictures.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use common::{fonts_folder, golden};
use kashkol::canvas::{Canvas, Rect, WHITE};
use kashkol::cover_cache::CoverCache;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::registry::{self, ScreenName};
use kashkol::screens::{
    Context, Fixed, Screen, ScreenRequest, Shared, Sources, TestPageFacts, WorkerAnswered, panel,
};
use kashkol::text::Fonts;
use kashkol_services::ssh::{Places, Processes, Programs};
use kashkol_services::{Config, Ssh, Workers};
use reading_data::AppSettings;
use ui::quick::Wifi;

struct Frame {
    fonts: Fonts,
    covers: CoverCache,
    facts: TestPageFacts,
    shared: Shared,
    canvas: Canvas,
}

impl Frame {
    fn new(sources: Sources) -> Frame {
        let fonts = fonts_folder();
        let mut shared = Shared::new(Sources {
            fonts: fonts.clone(),
            ..sources
        });
        // The clock stands, for the pictures.
        shared.fixed = Some(Fixed {
            time: 1_800_000_000,
            battery: Some((80, false)),
        });
        Frame {
            fonts: Fonts::open(&fonts).unwrap(),
            covers: CoverCache::empty(),
            facts: TestPageFacts::default(),
            shared,
            canvas: Canvas::new(1072, 1448),
        }
    }

    fn with<T>(&mut self, f: impl FnOnce(&mut Context, &mut Canvas) -> T) -> T {
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: ScreenMetrics::compute(ScreenShape::PW4),
            shared: &mut self.shared,
            book: None,
        };
        f(&mut context, &mut self.canvas)
    }

    fn draw(&mut self, screen: &mut dyn Screen) {
        self.canvas = Canvas::new(1072, 1448);
        self.with(|context, canvas| screen.draw(canvas, context));
    }

    fn tap(&mut self, screen: &mut dyn Screen, (x, y): (i32, i32)) -> ScreenRequest {
        self.with(|context, _| screen.tap(x, y, context))
    }

    fn open(&mut self, name: ScreenName) -> Box<dyn Screen> {
        self.with(|context, _| registry::open(name, context))
            .unwrap()
    }

    /// The page the quick panel's button leads to.
    fn reached_by(&mut self, button: (i32, i32)) -> Box<dyn Screen> {
        let mut screen = self.with(|context, _| panel::open(context));
        self.draw(&mut screen);
        match self.tap(&mut screen, button) {
            ScreenRequest::Replace(page) => page,
            other => panic!("the button led to {other:?}"),
        }
    }
}

const PANEL_USB: (i32, i32) = (536, 166);

#[test]
fn usb_is_reached_from_the_panel_and_the_button_leaves_kashkol() {
    let mut frame = Frame::new(Sources::default());
    let mut page = frame.reached_by(PANEL_USB);
    frame.draw(page.as_mut());
    golden("settings-usb", &frame.canvas);
    assert_eq!(
        frame.tap(page.as_mut(), USB_BUTTON),
        ScreenRequest::Exit,
        "Close book and allow USB"
    );
}

const USB_BUTTON: (i32, i32) = (536, 756);

/// A dictionary of one word.
fn dictionary(folder: &Path, file: &str, name: &str) {
    let ifo = format!(
        "StarDict's dict ifo file\nversion=2.4.2\nbookname={name}\nwordcount=1\n\
         idxfilesize=12\nsametypesequence=h\n"
    );
    let path = |extension: &str| folder.join(file).with_extension(extension);
    fs::write(path("ifo"), ifo).unwrap();
    fs::write(path("idx"), b"run\0\0\0\0\0\0\0\0\x03").unwrap();
    fs::write(path("dict"), b"ran").unwrap();
}

fn workers(root: &Path) -> (Workers, mpsc::Receiver<()>) {
    let (wake, woken) = mpsc::channel();
    let workers = Workers::new(Config {
        dictionaries: root.join("dict"),
        statistics: root.join("statistics.sqlite3"),
        statistics_settings: Default::default(),
        data: root.join("data"),
        app_version: "0".into(),
        subject_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(move || {
            let _ = wake.send(());
        }),
    });
    (workers, woken)
}

const SETTINGS_DICTIONARIES: (i32, i32) = (400, 795);
/// The switches of the first two rows and of Wikipedia.
const FIRST: (i32, i32) = (500, 360);
const SECOND: (i32, i32) = (500, 470);
const WIKIPEDIA: (i32, i32) = (500, 862);

#[test]
fn the_dictionaries_found_are_listed_and_their_switches_are_saved() {
    let folder = tempfile::tempdir().unwrap();
    let dictionaries = folder.path().join("dict");
    fs::create_dir_all(&dictionaries).unwrap();
    dictionary(&dictionaries, "a", "Urdu-English");
    dictionary(&dictionaries, "b", "Medical terms");
    dictionary(&dictionaries, "c", "English");
    let file = folder.path().join("settings");
    let mut frame = Frame::new(Sources {
        settings: Some(file.clone()),
        ..Sources::default()
    });
    let (workers, woken) = workers(folder.path());
    frame.shared.workers = Some(workers);
    let mut settings = frame.open(ScreenName::Settings);
    frame.draw(settings.as_mut());
    frame.tap(settings.as_mut(), SETTINGS_DICTIONARIES);
    frame.draw(settings.as_mut());
    woken.recv_timeout(Duration::from_secs(5)).unwrap();
    frame.with(|context, _| settings.event(&WorkerAnswered, context));
    frame.draw(settings.as_mut());
    // English, the Urdu one, the other one.
    for switch in [SECOND, WIKIPEDIA] {
        frame.tap(settings.as_mut(), switch);
        frame.draw(settings.as_mut());
    }
    golden("settings-dictionaries", &frame.canvas);
    frame.tap(settings.as_mut(), FIRST);
    drop(frame);
    let kept = AppSettings::load(&file).unwrap().0;
    assert_eq!(kept.dictionaries_off, ["Urdu-English", "English"]);
    assert_eq!(
        (
            kept.dictionary_english,
            kept.dictionary_urdu,
            kept.wikipedia
        ),
        (false, false, false)
    );
}

const STATUS_LINE: Rect = Rect::new(0, 0, 1072, 80);
const SETTINGS_KEYBOARD: (i32, i32) = (400, 1015);

/// The switches of English, বাংলা and اردو.
const ENGLISH: (i32, i32) = (500, 360);
const BANGLA: (i32, i32) = (500, 470);
const URDU: (i32, i32) = (500, 580);

#[test]
fn a_language_turned_off_is_saved_and_no_field_starts_with_it() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("settings");
    let mut frame = Frame::new(Sources {
        settings: Some(file.clone()),
        ..Sources::default()
    });
    let mut settings = frame.open(ScreenName::Settings);
    frame.draw(settings.as_mut());
    frame.tap(settings.as_mut(), SETTINGS_KEYBOARD);
    frame.draw(settings.as_mut());
    for switch in [ENGLISH, URDU, BANGLA] {
        frame.tap(settings.as_mut(), switch);
        frame.draw(settings.as_mut());
    }
    golden("settings-keyboard", &frame.canvas);
    let mut search = frame.open(ScreenName::Search);
    frame.draw(search.as_mut());
    // The clock of the search screen runs.
    frame.canvas.fill(STATUS_LINE, WHITE);
    golden("settings-keyboard-search", &frame.canvas);
    // Waits for the writer.
    drop(frame);
    let kept = AppSettings::load(&file).unwrap().0;
    assert_eq!(
        (
            kept.keyboard_english,
            kept.keyboard_bangla,
            kept.keyboard_urdu
        ),
        (false, true, false)
    );
}

/// Notes that it listens, and waits.
const DROPBEAR: &str = r#"#!/bin/sh
while [ $# -gt 0 ]; do [ "$1" != -P ] || pid="$2"; shift; done
echo $$ >"$pid"
exec sleep 30
"#;

fn script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// SSH with stand-ins for dropbear, iptables and ps. `ps` reads the pid file
/// and lists that process as the server while it runs.
fn ssh(root: &Path) -> (Ssh, mpsc::Receiver<()>) {
    let koreader = root.join("koreader");
    fs::create_dir_all(&koreader).unwrap();
    script(&koreader.join("dropbear"), DROPBEAR);
    script(&root.join("iptables"), "#!/bin/sh\n[ \"$1\" != -D ]\n");
    let run = root.join("run");
    let pid_file = run.join("dropbear.pid").display().to_string();
    script(
        &root.join("ps"),
        &format!(
            "#!/bin/sh\n[ -f {pid_file} ] || exit 0\npid=$(cat {pid_file})\n\
             kill -0 $pid 2>/dev/null && echo \"$pid 1 S /x/dropbear -P {pid_file}\"\nexit 0\n"
        ),
    );
    let places = Places {
        koreader: Some(koreader),
        own: root.join("ssh"),
        run,
    };
    let programs = Programs {
        iptables: root.join("iptables"),
        processes: Processes::Ps(root.join("ps")),
        address: || Some([192, 0, 2, 10].into()),
        ..Programs::default()
    };
    let (wake, woken) = mpsc::channel();
    let ssh = Ssh::new(
        places,
        programs,
        Arc::new(move || {
            let _ = wake.send(());
        }),
    );
    (ssh, woken)
}

/// Lets the page take what the server's thread says.
fn answered(frame: &mut Frame, screen: &mut dyn Screen, woken: &mpsc::Receiver<()>) {
    woken.recv_timeout(Duration::from_secs(10)).unwrap();
    frame.with(|context, _| screen.event(&WorkerAnswered, context));
    frame.draw(screen);
}

const SETTINGS_SSH: (i32, i32) = (400, 355);
const PANEL_SSH: (i32, i32) = (454, 166);
const SSH_SWITCH: (i32, i32) = (960, 210);

#[test]
fn ssh_stays_off_until_it_is_tapped_and_says_what_it_lacks() {
    let root = tempfile::tempdir().unwrap();
    let mut frame = Frame::new(Sources::default());
    let (server, woken) = ssh(root.path());
    frame.shared.ssh = Some(server);
    frame.shared.wifi = true;
    let mut page = frame.open(ScreenName::Settings);
    frame.draw(page.as_mut());
    frame.tap(page.as_mut(), SETTINGS_SSH);
    frame.draw(page.as_mut());
    answered(&mut frame, page.as_mut(), &woken);
    golden("settings-ssh-no-keys", &frame.canvas);
    frame.tap(page.as_mut(), SSH_SWITCH);
    assert!(!frame.shared.ssh.as_ref().unwrap().view().busy);
    assert!(!root.path().join("run").exists());

    let keys = root.path().join("ssh/authorized_keys");
    fs::write(keys, "ssh-ed25519 AAAA reader@example\n").unwrap();
    frame.shared.ssh.as_ref().unwrap().refresh();
    answered(&mut frame, page.as_mut(), &woken);
    frame.tap(page.as_mut(), SSH_SWITCH);
    frame.draw(page.as_mut());
    answered(&mut frame, page.as_mut(), &woken);
    golden("settings-ssh", &frame.canvas);
    assert!(root.path().join("run/rule").exists());

    // The quick panel's switch turns it off and on.
    let mut panel = frame.with(|context, _| panel::open(context));
    frame.draw(&mut panel);
    golden("settings-ssh-panel", &frame.canvas);
    for on in [false, true] {
        frame.tap(&mut panel, PANEL_SSH);
        frame.shared.ssh.as_ref().unwrap().wait();
        let status = frame.shared.ssh.as_ref().unwrap().view().status.unwrap();
        assert_eq!(status.running, on);
        frame.with(|context, _| panel.event(&WorkerAnswered, context));
        frame.draw(&mut panel);
    }
    // Wi-Fi off ends it.
    frame.shared.wifi_chosen(false, Wifi::Connecting);
    frame.shared.ssh.as_ref().unwrap().wait();
    let status = frame.shared.ssh.as_ref().unwrap().view().status.unwrap();
    assert!(!status.running);
    assert!(!root.path().join("run/rule").exists());
}
