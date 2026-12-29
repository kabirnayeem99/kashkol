//! The page and the joining with made-up networks and tools that only write
//! files.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use ui::keyboard::Press;
use ui::quick::Wifi;

use super::*;
use crate::cover_cache::CoverCache;
use crate::device::events::Event;
use crate::device::events::Post;
use crate::device::hardware::Tools;
use crate::device::wifi::{self, Joined, Radio, Security};
use crate::layout::{ScreenMetrics, ScreenShape as Device};
use crate::screens::{Shared, Sources, TestPageFacts, panel};
use crate::text::Fonts;
use crate::wifi_page::UNFIT;
use ui::data::{Data, Value};

/// With `gives-up`, the state is read as trying once and then as given up.
const GET: &str = r#"cat "$D/prop_$2" 2>/dev/null
if [ "$2" = cmState ] && [ -e "$D/gives-up" ]; then
  rm "$D/gives-up"; echo READY > "$D/prop_cmState"
fi"#;

/// What the Kindle would do, as far as files say it. `fate` says how joining
/// ends.
const SET: &str = r#"echo "set $*" >> "$D/log"
[ "$1" = -i ] && shift
case "$2" in
  enable) echo "$3" > "$D/prop_enable" ;;
  deleteProfile) grep -vF "essid = \"$3\"" "$D/profileData" > "$D/kept"; mv "$D/kept" "$D/profileData"; rm -f "$D/currentEssid"; echo READY > "$D/prop_cmState" ;;
  ensureConnection)
    name="${3#wifi:}"
    rm -f "$D/currentEssid" "$D/routes"
    case "$(cat "$D/fate" 2>/dev/null)" in
      wrong|far) echo PENDING > "$D/prop_cmState"; : > "$D/gives-up" ;;
      slow) echo PENDING > "$D/prop_cmState" ;;
      noaddress) echo PENDING > "$D/prop_cmState" ;;
      deaf) exit 1 ;;
      *) echo CONNECTED > "$D/prop_cmState"
        echo "{essid = \"$name\"}" > "$D/currentEssid"
        printf 'wlan0\t0\n' > "$D/routes" ;;
    esac ;;
esac"#;

const HASH: &str = r#"echo "hash $*" >> "$D/log"
if [ "$1" = -n ]; then
  [ "$3" = scanList ] && [ -e "$D/hang" ] && { echo $$ > "$D/pid"; exec sleep 30; }
  # One failure of the list, when asked for.
  [ "$3" = profileData ] && [ -e "$D/list-fails" ] && { rm "$D/list-fails"; exit 1; }
  cat "$D/$3" 2>/dev/null
elif [ "$2" = createProfile ]; then
  if [ -e "$D/renames" ]; then
    sed 's/essid = "/essid = "other /' >> "$D/profileData"
    [ -e "$D/two" ] && echo '{essid = "a second new one"}' >> "$D/profileData"
  else
    cat >> "$D/profileData"
  fi
  [ -e "$D/fails-after" ] && : > "$D/list-fails"
fi
true"#;

struct Kindle {
    folder: tempfile::TempDir,
    radio: Radio,
}

impl Kindle {
    fn new() -> Kindle {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let tool = |name: &str, body: &str| {
            let path = at.join(name);
            let text = format!("#!/bin/sh\nD='{}'\n{body}\n", at.display());
            fs::write(&path, text).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let radio = Radio {
            get: tool("get", GET),
            set: tool("set", SET),
            hash: tool("hash", HASH),
            routes: at.join("routes"),
            check: None,
            patience: Duration::from_secs(5),
            scanning: Duration::from_secs(5),
            joining: Duration::from_secs(2),
        };
        let kindle = Kindle { folder, radio };
        kindle.put("prop_enable", "1");
        kindle.put("prop_scanState", "idle");
        kindle.put("prop_cmState", "READY");
        kindle.put("prop_signalStrength", "2/5");
        kindle
    }

    fn at(&self) -> &Path {
        self.folder.path()
    }

    fn put(&self, name: &str, text: &str) {
        fs::write(self.at().join(name), text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.at().join(name)).unwrap_or_default()
    }
}

fn heard(name: &str, signal: u32, managed: &str) -> String {
    let mut out = String::from("{essid = \"");
    out.push_str(&name.replace('\\', "\\\\").replace('"', "\\\""));
    let secured = if managed.is_empty() { "no" } else { "yes" };
    out.push_str(&format!(
        "\", signal = ({signal}), signal_max = (5), secured = \"{secured}\", key_mgmt = \"{managed}\"}}\n"
    ));
    out
}

fn network(name: &str, security: Security) -> Network {
    Network {
        name: name.into(),
        bars: 3,
        security,
    }
}

const ODD: [&str; 5] = [
    "নদীর ঘাট",
    "دریا کنارہ",
    "Say \"hi\"",
    "back\\slash $(reboot)",
    "two\nlines",
];

#[test]
fn sixty_networks_with_odd_names_are_heard() {
    let kindle = Kindle::new();
    let mut list: String = ODD.iter().map(|n| heard(n, 4, "WPA2-PSK")).collect();
    for i in 0..55 {
        list.push_str(&heard(&format!("made up {i}"), i % 6, ""));
    }
    kindle.put("scanList", &list);
    let found = kindle.radio.scan(&AtomicBool::new(false)).unwrap();
    assert_eq!(found.len(), 60);
    for name in ODD {
        assert!(found.iter().any(|n| n.name == name), "{name:?}");
    }
    // A name that cannot be handed on as it is stays with the Kindle.
    let joined = kindle.radio.join(
        &network(ODD[4], Security::Key),
        Some("a password"),
        &AtomicBool::new(false),
        &|| {},
    );
    assert_eq!(joined, Joined::InSettings);
    assert!(!kindle.read("log").contains("createProfile"));
}

#[test]
fn every_way_joining_can_end() {
    let going = AtomicBool::new(false);
    for (fate, expected) in [
        ("ok", Joined::Connected),
        ("wrong", Joined::WrongPassword),
        ("far", Joined::OutOfRange),
        ("noaddress", Joined::NoAddress),
        ("slow", Joined::NoAddress),
        ("deaf", Joined::Failed),
    ] {
        let kindle = Kindle::new();
        kindle.put("fate", fate);
        if fate != "far" {
            kindle.put("scanList", &heard(ODD[2], 3, "WPA2-PSK"));
        }
        if fate == "slow" {
            kindle.put("routes", "wlan0\t0\n");
        }
        let mut radio = kindle.radio.clone();
        if fate == "slow" {
            radio.routes = kindle.at().join("routes-that-stay");
            fs::write(&radio.routes, "wlan0\t0\n").unwrap();
        }
        let joined = radio.join(
            &network(ODD[2], Security::Key),
            Some("pass word $1"),
            &going,
            &|| {},
        );
        let expected = if fate == "slow" {
            Joined::TimedOut
        } else {
            expected
        };
        assert_eq!(joined, expected, "{fate}");
        // The password is in no argument and in no file; its key is.
        let log = kindle.read("log");
        assert!(!log.contains("pass word"), "{log}");
        let profiles = kindle.read("profileData");
        assert!(!profiles.contains("pass word"));
        assert!(profiles.contains("psk = \""));
    }
    let kindle = Kindle::new();
    let other = kindle
        .radio
        .join(&network("company", Security::Other), None, &going, &|| {});
    assert_eq!(other, Joined::InSettings);
    assert_eq!(kindle.read("log"), "");
}

#[test]
fn a_cancelled_scan_leaves_no_program_running() {
    let kindle = Kindle::new();
    kindle.put("hang", "");
    let cancel = Arc::new(AtomicBool::new(false));
    let (radio, stop) = (kindle.radio.clone(), cancel.clone());
    let scan = std::thread::spawn(move || radio.scan(&stop));
    let started = Instant::now();
    while kindle.read("pid").is_empty() {
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }
    let asked = Instant::now();
    cancel.store(true, Ordering::Relaxed);
    assert_eq!(scan.join().unwrap(), None);
    assert!(asked.elapsed() < Duration::from_secs(1));
    let pid = kindle.read("pid");
    let alive = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(!alive.success());
}

const OWNED: &str = "{essid = \"Owner one\", secured = \"yes\", psk = \"theirs1\"}\n\
{essid = \"Owner two\", secured = \"yes\", psk = \"theirs2\"}\n";

/// The made-up owner's networks are as they were.
fn all_still_there(kindle: &Kindle) {
    let profiles = kindle.read("profileData");
    for line in OWNED.lines() {
        assert!(profiles.contains(line), "{line} is gone: {profiles}");
    }
}

#[test]
fn a_list_that_cannot_be_read_or_a_changed_name_costs_the_owner_nothing() {
    let going = AtomicBool::new(false);
    let home = network("Home network", Security::Key);
    let join = |kindle: &Kindle| {
        kindle
            .radio
            .join(&home, Some("made up one"), &going, &|| {})
    };
    for (flags, result) in [
        // Not read before: nothing is made.
        (&["list-fails"][..], Joined::Failed),
        // Not read after: nothing is removed.
        (&["fails-after"], Joined::InSettings),
        (&["list-fails", "renames"], Joined::Failed),
        (&["fails-after", "renames"], Joined::InSettings),
        // The one new entry goes; of two none does.
        (&["renames"], Joined::InSettings),
        (&["renames", "two"], Joined::InSettings),
    ] {
        let kindle = Kindle::new();
        kindle.put("profileData", OWNED);
        for flag in flags {
            kindle.put(flag, "");
        }
        assert_eq!(join(&kindle), result, "{flags:?}");
        all_still_there(&kindle);
        let deleted = kindle.read("log").matches("deleteProfile").count();
        assert_eq!(deleted, usize::from(flags == ["renames"]), "{flags:?}");
        if flags.contains(&"list-fails") {
            assert!(!kindle.read("log").contains("createProfile"), "{flags:?}");
        }
    }
    // Words that are no list are not an empty one.
    let kindle = Kindle::new();
    kindle.put("profileData", "lipc: no such source\n");
    assert_eq!(join(&kindle), Joined::Failed);
    assert!(!kindle.read("log").contains("createProfile"));
}

#[test]
fn a_page_that_does_not_know_a_saved_network_leaves_it_as_it_is() {
    for fate in ["wrong", "ok"] {
        let kindle = Kindle::new();
        kindle.put("scanList", &heard("Owner one", 4, "WPA2-PSK"));
        let mut desk = Desk::new(&kindle);
        let mut screen = desk.page();
        desk.settle(&mut screen, |s| still(s) && s.view.seen.found.is_some());
        // Saved in the Kindle's settings after the page looked.
        kindle.put("profileData", OWNED);
        kindle.put("fate", fate);
        desk.row(&mut screen, "Owner one");
        for c in "abcdefgh".chars() {
            desk.tap(&mut screen, |a| a == Act::Key(Press::Char(c)));
        }
        desk.tap(&mut screen, |a| matches!(a, Act::Do(Action::Entered(_))));
        let said = if fate == "ok" {
            Joined::Connected
        } else {
            Joined::SavedFailed
        };
        desk.settle(&mut screen, |s| s.view.note == said.words());
        desk.settle(&mut screen, |s| s.view.seen.state.saved.is_some());
        all_still_there(&kindle);
        let log = kindle.read("log");
        assert!(!log.contains("createProfile"), "{log}");
        assert!(!log.contains("deleteProfile"), "{log}");
        assert!(wifi::added(&kindle.at().join("data")).is_empty());
    }
}

#[test]
fn a_note_of_a_network_no_longer_saved_is_dropped() {
    let kindle = Kindle::new();
    let data = kindle.at().join("data");
    kindle.put("profileData", OWNED);
    let mut desk = Desk::new(&kindle);
    wifi::set_added(&data, "Gone network", true);
    let mut screen = desk.page();
    desk.settle(&mut screen, |s| still(s) && s.view.seen.found.is_some());
    assert!(wifi::added(&data).is_empty());
    all_still_there(&kindle);
}

struct Desk {
    fonts: Fonts,
    covers: CoverCache,
    stats: TestPageFacts,
    metrics: ScreenMetrics,
    canvas: Canvas,
    shared: Shared,
    events: Receiver<Event>,
}

impl Desk {
    fn new(kindle: &Kindle) -> Desk {
        let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let books = kindle.at().join("books");
        let data = kindle.at().join("data");
        fs::create_dir_all(&books).unwrap();
        fs::create_dir_all(&data).unwrap();
        let mut shared = Shared::new(Sources {
            fonts: fonts.clone(),
            data: Some(data),
            ..Sources::default()
        });
        let (sender, events) = channel();
        shared.post = Post::new(sender);
        shared.radio = kindle.radio.clone();
        shared.wifi = true;
        Desk {
            fonts: Fonts::open(&fonts).unwrap(),
            covers: CoverCache::open(&books, None),
            stats: TestPageFacts::default(),
            metrics: ScreenMetrics::compute(Device::PW4),
            canvas: Canvas::new(Device::PW4.width, Device::PW4.height),
            shared,
            events,
        }
    }

    fn context(&mut self) -> (&mut Canvas, Context<'_>) {
        let context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.stats,
            metrics: self.metrics,
            shared: &mut self.shared,
            book: None,
        };
        (&mut self.canvas, context)
    }

    fn page(&mut self) -> WifiScreen {
        let (canvas, mut context) = self.context();
        let mut screen = create(&mut context);
        screen.draw(canvas, &mut context);
        screen
    }

    /// Takes answers until `done`, drawing as the app does.
    fn settle(&mut self, screen: &mut WifiScreen, done: impl Fn(&WifiScreen) -> bool) -> usize {
        let started = Instant::now();
        let mut changes = 0;
        while !done(screen) {
            assert!(started.elapsed() < Duration::from_secs(20), "no answer");
            let Ok(Event::Message(message)) = self.events.recv_timeout(Duration::from_millis(100))
            else {
                continue;
            };
            let (canvas, mut context) = self.context();
            if screen.event(message.0.as_ref(), &mut context) != ScreenRequest::Nothing {
                changes += usize::from(!screen.update(canvas, &mut context).is_empty());
            }
        }
        changes
    }

    fn tap(&mut self, screen: &mut WifiScreen, wanted: impl Fn(Act) -> bool) -> ScreenRequest {
        let area = screen
            .ui
            .nodes()
            .iter()
            .rev()
            .find(|n| n.act.is_some_and(&wanted))
            .map(|n| n.area)
            .unwrap_or_else(|| {
                let acts: Vec<_> = screen.ui.nodes().iter().filter_map(|n| n.act).collect();
                panic!("nothing to tap on {:?}: {acts:?}", screen.ui.page())
            });
        let (canvas, mut context) = self.context();
        let request = screen.tap(area.x + area.w / 2, area.y + area.h / 2, &mut context);
        if matches!(request, ScreenRequest::Update(_)) {
            screen.update(canvas, &mut context);
        }
        request
    }

    fn row(&mut self, screen: &mut WifiScreen, name: &str) {
        let i = screen.view.rows.iter().position(|r| r.network.name == name);
        let i = i.expect("not listed");
        self.tap(screen, |a| a == Act::Do(Action::OpenNetwork(i)));
    }

    fn picture(&self, name: &str) {
        let Some(folder) = std::env::var_os("KASHKOL_PICTURES") else {
            return;
        };
        let path = Path::new(&folder).join(format!("wifi-{name}.png"));
        let file = std::io::BufWriter::new(fs::File::create(path).unwrap());
        let (width, height) = (self.canvas.width as u32, self.canvas.height as u32);
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&self.canvas.pixels).unwrap();
    }
}

fn still(screen: &WifiScreen) -> bool {
    !screen.view.scanning
}

#[test]
fn a_network_is_joined_and_forgotten_on_the_page() {
    let kindle = Kindle::new();
    let mut list = heard("Home network", 5, "WPA2-PSK");
    list.push_str(&heard("Library room", 3, "WPA2-PSK"));
    list.push_str(&heard("Cafe guest", 1, ""));
    list.push_str(&heard("Office", 2, "WPA2-EAP"));
    kindle.put("scanList", &list);
    kindle.put(
        "profileData",
        "{essid = \"Library room\", secured = \"yes\"}\n",
    );
    let mut desk = Desk::new(&kindle);
    let mut screen = desk.page();
    // What is known, then what was found: two changes at most.
    let changes = desk.settle(&mut screen, |s| still(s) && s.view.seen.found.is_some());
    assert!(changes <= 2, "{changes}");
    let names: Vec<_> = screen.view.rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        names,
        ["Library room", "Home network", "Office", "Cafe guest"]
    );
    desk.picture("list");

    desk.row(&mut screen, "Office");
    assert_eq!(screen.view.note, Joined::InSettings.words());

    desk.row(&mut screen, "Home network");
    assert_eq!(
        screen.ui.page(),
        Some(ScreenId::TextEntry(Purpose::Password))
    );
    for c in "abcd".chars() {
        desk.tap(&mut screen, |a| a == Act::Key(Press::Char(c)));
    }
    desk.tap(&mut screen, |a| matches!(a, Act::Do(Action::Entered(_))));
    assert_eq!(screen.view.get(Key::EntryNote), Value::Text(UNFIT));
    assert_eq!(screen.view.name, "Home network");
    desk.picture("short");
    for c in "efgh".chars() {
        desk.tap(&mut screen, |a| a == Act::Key(Press::Char(c)));
    }
    desk.picture("password");
    desk.tap(&mut screen, |a| matches!(a, Act::Do(Action::Entered(_))));
    assert_eq!(screen.ui.page(), Some(ScreenId::Wifi));
    assert!(screen.view.password.is_empty());
    desk.settle(&mut screen, |s| {
        s.view.note == Joined::Connected.words() && s.view.rows.first().is_some_and(|r| r.connected)
    });
    assert_eq!(screen.view.rows[0].title, "Home network");
    assert_eq!(wifi::added(&kindle.at().join("data")), ["Home network"]);
    assert_eq!(desk.shared.bars(), 2);
    assert!(!kindle.read("log").contains("abcdefgh"));
    desk.picture("connected");

    // Only what was added here is forgotten here.
    let library = screen
        .view
        .rows
        .iter()
        .position(|r| r.title == "Library room");
    assert!(!screen.ask_to_forget(library.unwrap()));
    desk.row(&mut screen, "Home network");
    assert_eq!(screen.ui.page(), Some(ScreenId::ForgetNetwork));
    let (canvas, mut context) = desk.context();
    screen.update(canvas, &mut context);
    desk.picture("forget");
    desk.tap(&mut screen, |a| a == Act::Finish(Action::ForgetNetwork));
    desk.settle(&mut screen, |s| {
        s.view.seen.state.saved.as_deref() == Some(&["Library room".to_owned()][..])
    });
    assert!(wifi::added(&kindle.at().join("data")).is_empty());

    // A wrong password leaves nothing saved behind.
    kindle.put("fate", "wrong");
    desk.row(&mut screen, "Home network");
    for c in "abcdefgh".chars() {
        desk.tap(&mut screen, |a| a == Act::Key(Press::Char(c)));
    }
    desk.tap(&mut screen, |a| matches!(a, Act::Do(Action::Entered(_))));
    desk.settle(&mut screen, |s| {
        s.view.note == Joined::WrongPassword.words()
    });
    desk.settle(&mut screen, |s| {
        s.view.seen.state.saved.as_deref() == Some(&["Library room".to_owned()][..])
    });
    assert!(wifi::added(&kindle.at().join("data")).is_empty());
    desk.picture("wrong");
}

#[test]
fn a_radio_that_is_off_is_switched_on_and_leaving_stops_it() {
    let kindle = Kindle::new();
    kindle.put("prop_enable", "0");
    kindle.put("scanList", &heard("Cafe guest", 1, ""));
    let mut desk = Desk::new(&kindle);
    desk.shared.wifi = false;
    let mut screen = desk.page();
    desk.settle(&mut screen, still);
    assert!(screen.view.rows.is_empty());
    assert!(!kindle.read("log").contains("scan"));
    desk.picture("off");
    desk.tap(&mut screen, |a| a == Act::Toggle(Key::WifiOn));
    // Switched on from off: to be switched off again when unused.
    let minute = Duration::from_secs(60);
    assert!(desk.shared.wifi_off_at(minute).is_some());
    let start = Instant::now();
    assert!(screen.stays_awake(start, minute).is_some());
    desk.settle(&mut screen, |s| still(s) && s.view.rows.len() == 1);
    assert_eq!(kindle.read("prop_enable").trim(), "1");
    assert!(screen.stays_awake(start, minute).is_none());

    // The report of switching it off shows on the page too.
    let (_, mut context) = desk.context();
    screen.event(&Report::done(Wifi::Off), &mut context);
    assert!(!screen.view.seen.state.on && screen.view.rows.is_empty());
    screen.view.seen.state.on = true;

    kindle.put("hang", "");
    desk.tap(&mut screen, |a| a == Act::Do(Action::ScanNetworks));
    let cancel = screen.jobs.cancel.clone();
    screen.save_now();
    assert!(cancel.load(Ordering::Relaxed));
    assert!(!screen.view.scanning);
}

#[test]
fn wifi_that_was_on_already_is_never_switched_off() {
    let kindle = Kindle::new();
    kindle.put("scanList", &heard("Cafe guest", 1, ""));
    let mut desk = Desk::new(&kindle);
    let minute = Duration::from_secs(60);
    let mut screen = desk.page();
    desk.settle(&mut screen, |s| still(s) && s.view.seen.found.is_some());
    // Joining on it claims nothing.
    desk.row(&mut screen, "Cafe guest");
    assert!(screen.stays_awake(Instant::now(), minute).is_some());
    desk.settle(&mut screen, |s| s.view.note == Joined::Connected.words());
    assert!(desk.shared.wifi_off_at(minute).is_none());
    // Nor does a switch tapped before the Kindle has said how it stands.
    let mut unknown = Desk::new(&kindle);
    unknown.shared.wifi = false;
    let mut screen = unknown.page();
    unknown.tap(&mut screen, |a| a == Act::Toggle(Key::WifiOn));
    assert!(unknown.shared.wifi_off_at(minute).is_none());
}

#[test]
fn a_held_finger_on_the_panel_opens_the_page() {
    let kindle = Kindle::new();
    let mut desk = Desk::new(&kindle);
    let tools = Tools {
        get: kindle.radio.get.clone(),
        set: kindle.radio.set.clone(),
        link: kindle.at().join("link"),
        backlight: kindle.at().join("brightness"),
        ..Tools::default()
    };
    let (canvas, mut context) = desk.context();
    let mut screen = panel::open_with(&mut context, tools);
    screen.draw(canvas, &mut context);
    let opened = (0..Device::PW4.height)
        .step_by(40)
        .flat_map(|y| (0..Device::PW4.width).step_by(80).map(move |x| (x, y)))
        .any(|(x, y)| matches!(screen.hold(x, y, &mut context), ScreenRequest::Replace(_)));
    assert!(opened);
}
