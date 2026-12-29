//! Sleep after a time without a touch: the frame with a made-up screen and a
//! short minute, and the power button with programs standing for lipc.

mod common;

use std::cell::Cell;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant, UNIX_EPOCH};

use common::fonts_folder;
use kashkol::app::{App, Limits};
use kashkol::canvas::{Canvas, Rect};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::events::Post;
use kashkol::device::hardware::Tools;
use kashkol::device::light::Light;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::{Context, Screen, ScreenRequest, Shared, TestPageFacts};
use kashkol::text::Fonts;
use ui::quick::Wifi;

const MINUTE: Duration = Duration::from_millis(100);

/// A screen that wants the Kindle awake for so many minutes after the last
/// touch.
struct Page {
    wanted: Option<u32>,
}

impl Screen for Page {
    fn draw(&mut self, _: &mut Canvas, _: &mut Context) {}

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    fn stays_awake(&self, touched: Instant, minute: Duration) -> Option<Instant> {
        self.wanted.map(|wanted| touched + minute * wanted)
    }
}

/// What the Kindle was asked for, and when.
#[derive(Default)]
struct Kindle {
    start: Option<Instant>,
    slept: Vec<Duration>,
    reset: Vec<Duration>,
    /// Where going to sleep is told, as powerd does.
    events: Option<Sender<Event>>,
    charging: bool,
    system_sleeps: bool,
    /// The parts shown alone: top and height, and when.
    parts: Vec<(i32, i32, Duration)>,
}

impl Kindle {
    fn since(&self) -> Duration {
        self.start.map_or(Duration::ZERO, |s| s.elapsed())
    }
}

impl Device for Kindle {
    fn show(&mut self, _: &Canvas, _: Refresh) -> io::Result<()> {
        Ok(())
    }

    fn show_area(&mut self, _: &Canvas, area: Rect, _: Refresh) -> io::Result<()> {
        self.parts.push((area.y, area.h, self.since()));
        Ok(())
    }

    fn system_sleeps(&self) -> bool {
        self.system_sleeps
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn user_active(&mut self) {
        self.reset.push(self.since());
    }

    fn charging(&self) -> bool {
        self.charging
    }

    fn go_to_sleep(&mut self) {
        self.slept.push(self.since());
        if let Some(events) = &self.events {
            let _ = events.send(Event::Sleep);
        }
    }
}

/// Runs the app with a touch or a power event at each of the minutes given,
/// until the last.
fn run(after: u32, wanted: Option<u32>, events: Vec<(u32, Event)>) -> Kindle {
    run_on(after, wanted, false, events)
}

fn run_on(after: u32, wanted: Option<u32>, charging: bool, events: Vec<(u32, Event)>) -> Kindle {
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    );
    app.minute = MINUTE;
    app.shared.settings.sleep_after_minutes = after;
    app.start_with(Box::new(Page { wanted }));
    let (sender, received) = mpsc::channel();
    let mut device = Kindle {
        start: Some(Instant::now()),
        events: Some(sender.clone()),
        charging,
        ..Kindle::default()
    };
    let started = Instant::now();
    let player = std::thread::spawn(move || {
        for (minute, event) in events {
            std::thread::sleep((MINUTE * minute).saturating_sub(started.elapsed()));
            sender.send(event).unwrap();
        }
    });
    app.run(&mut device, &received, Limits::default(), started, None)
        .unwrap();
    player.join().unwrap();
    device
}

fn tap() -> Event {
    Event::Touch(Gesture::Tap { x: 500, y: 700 })
}

fn minutes(at: &[Duration]) -> Vec<u128> {
    at.iter()
        .map(|t| t.as_millis() / MINUTE.as_millis())
        .collect()
}

#[test]
fn the_kindle_is_put_to_sleep_once_after_the_last_touch() {
    let kindle = run(5, None, vec![(3, tap()), (20, Event::Quit)]);
    assert_eq!(minutes(&kindle.slept), [8]);
}

#[test]
fn a_long_time_resets_the_kindles_timer_without_a_touch() {
    let kindle = run(15, None, vec![(20, Event::Quit)]);
    assert_eq!(minutes(&kindle.slept), [15]);
    assert_eq!(minutes(&kindle.reset), [4, 8]);
}

#[test]
fn something_under_way_puts_sleep_off() {
    let kindle = run(5, Some(1000), vec![(18, Event::Quit)]);
    assert_eq!(kindle.slept, []);
    // And the Kindle's own timer is held back meanwhile.
    assert!(kindle.reset.len() >= 2, "{:?}", kindle.reset);
}

#[test]
fn something_that_hangs_puts_sleep_off_only_so_long() {
    for after in [5, 30] {
        let kindle = run(after, Some(1000), vec![(70, Event::Quit)]);
        assert_eq!(minutes(&kindle.slept), [60], "{after}");
        assert!(kindle.reset.len() <= 15, "{:?}", kindle.reset);
        assert!(minutes(&kindle.reset).iter().all(|&m| m < 60));
    }
}

#[test]
fn something_forgotten_is_left_after_its_own_time() {
    for after in [5, 30] {
        let kindle = run(after, Some(30), vec![(40, Event::Quit)]);
        assert_eq!(minutes(&kindle.slept), [30], "{after}");
        assert!(minutes(&kindle.reset).iter().all(|&m| m < 30));
    }
}

#[test]
fn reading_while_charging_resets_only_as_often_as_is_needed() {
    let mut events: Vec<(u32, Event)> = (1..=24).map(|m| (m, tap())).collect();
    events.push((31, Event::Quit));
    let kindle = run_on(5, None, true, events);
    // Not interrupted, and asleep in its time once the reading ends.
    assert_eq!(minutes(&kindle.slept), [29]);
    // And never long enough without one for the Kindle's ten minutes.
    let reset = minutes(&kindle.reset);
    assert!(reset.len() <= 7, "{reset:?}");
    let mut last = 0;
    for at in reset.into_iter().chain([29]) {
        assert!(at - last < 10, "{at} after {last}");
        last = at;
    }
}

#[test]
fn waking_starts_the_count_anew() {
    let events = vec![(10, Event::Wake), (13, tap()), (22, Event::Quit)];
    let kindle = run(5, None, events);
    assert_eq!(minutes(&kindle.slept), [5, 18]);
}

/// Programs standing for lipc-get-prop and lipc-set-prop: powerd's state is
/// in a file, and its button turns it over.
fn lipc(name: &str, state: Option<&str>, deaf: bool) -> (Tools, PathBuf) {
    let folder = std::env::temp_dir().join(format!("kashkol-idle-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    if let Some(state) = state {
        fs::write(folder.join("state"), state).unwrap();
    }
    let here = folder.display();
    let script = |name: &str, text: String| {
        let path = folder.join(name);
        fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let get = script("get", format!("cat '{here}/state'"));
    let turn = if deaf {
        String::new()
    } else {
        format!("echo screenSaver >'{here}/state'")
    };
    let set = script("set", format!("echo \"$@\" >>'{here}/sets'\n{turn}"));
    let tools = Tools {
        get,
        set,
        link: folder.join("link"),
        backlight: folder.join("brightness"),
        ..Tools::default()
    };
    (tools, folder)
}

fn presses(folder: &std::path::Path) -> usize {
    fs::read_to_string(folder.join("sets")).map_or(0, |s| s.lines().count())
}

#[test]
fn the_power_button_is_pressed_once_and_only_when_the_kindle_is_awake() {
    for (name, state, deaf, said, pressed) in [
        ("awake", Some("active"), false, "asleep", 1),
        (
            "asleep",
            Some("screenSaver"),
            false,
            "the Kindle is not awake, left as it is",
            0,
        ),
        (
            "silent",
            None,
            false,
            "powerd does not answer, left to the Kindle",
            0,
        ),
        (
            "deaf",
            Some("active"),
            true,
            "still awake, left to the Kindle",
            1,
        ),
    ] {
        let (tools, folder) = lipc(name, state, deaf);
        assert_eq!(tools.press_sleep(), said, "{name}");
        assert_eq!(presses(&folder), pressed, "{name}");
        fs::remove_dir_all(folder).unwrap();
    }
}
/// Runs for 14 minutes with the Kindle's Wi-Fi, switched on from a state of
/// `was` if at all, and says what was set.
fn wifi_after(was: Option<Wifi>, off_after_use: bool, wanted: Option<u32>) -> String {
    let name = format!("wifi-{was:?}-{off_after_use}-{wanted:?}").replace(' ', "");
    let (tools, folder) = lipc(&name, Some("0"), true);
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    );
    app.minute = MINUTE;
    app.shared.settings.sleep_after_minutes = 30;
    app.shared.settings.wifi_off_after_use = off_after_use;
    app.shared.tools = Some(tools);
    if let Some(was) = was {
        app.shared.wifi_chosen(true, was);
    }
    app.start_with(Box::new(Page { wanted }));
    let (sender, received) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let player = std::thread::spawn(move || {
        std::thread::sleep(MINUTE * 14);
        sender.send(Event::Quit).unwrap();
    });
    let mut device = Kindle::default();
    app.run(
        &mut device,
        &received,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    player.join().unwrap();
    let sets = || fs::read_to_string(folder.join("sets")).unwrap_or_default();
    // It is switched off on a thread, by two commands, and a program just
    // written can be slow to start. The count of changes tells at once whether
    // the app began, so that both are waited for, wanted or not.
    let lines = if app.shared.changes > 0 { 2 } else { 0 };
    let late = Instant::now() + Duration::from_secs(10);
    while sets().lines().count() < lines && Instant::now() < late {
        std::thread::sleep(Duration::from_millis(10));
    }
    let set = sets();
    fs::remove_dir_all(folder).unwrap();
    set
}

#[test]
fn unused_wifi_that_was_switched_on_here_is_switched_off() {
    let set = wifi_after(Some(Wifi::Off), true, None);
    assert_eq!(
        set,
        "-i com.lab126.wifid enable 0\n-i com.lab126.cmd wirelessEnable 0\n"
    );
}

#[test]
fn wifi_is_left_alone_if_it_was_on_before_is_to_stay_or_is_in_use() {
    // On before, never touched here, kept by the setting, and in use.
    assert_eq!(wifi_after(Some(Wifi::NoKnownNetwork), true, None), "");
    assert_eq!(wifi_after(None, true, None), "");
    assert_eq!(wifi_after(Some(Wifi::Off), false, None), "");
    assert_eq!(wifi_after(Some(Wifi::Off), true, Some(30)), "");
}

#[test]
fn use_of_the_network_starts_wifis_count_anew() {
    let mut shared = Shared::default();
    shared.settings.wifi_off_after_use = true;
    shared.network_in_use();
    assert_eq!(shared.wifi_off_at(MINUTE), None);
    shared.wifi_chosen(true, Wifi::Off);
    let first = shared.wifi_off_at(MINUTE).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    shared.network_in_use();
    assert!(shared.wifi_off_at(MINUTE).unwrap() > first);
    shared.wifi_chosen(false, Wifi::TurningOn);
    assert_eq!(shared.wifi_off_at(MINUTE), None);
}

/// A screen that needs Wi-Fi from one time to another, as while joining.
struct Joining {
    from: Instant,
    until: Instant,
}

impl Screen for Joining {
    fn draw(&mut self, _: &mut Canvas, _: &mut Context) {}

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    fn needs_wifi(&self) -> bool {
        (self.from..self.until).contains(&Instant::now())
    }
}

/// How the simulated Kindle's Wi-Fi goes, in minutes.
#[derive(Default)]
struct Searching {
    name: &'static str,
    /// How the setting stands at the start; none if it cannot be read.
    enabled: Option<&'static str>,
    /// Connected until then.
    lost: u32,
    /// A screen joins between these.
    joins: (u32, u32),
    events: Vec<(u32, Event)>,
    keep: bool,
    end: u32,
}

/// Longer than the other tests' minute: each look runs two programs.
const SLOW: Duration = Duration::from_millis(400);

/// When Wi-Fi was switched off, if it was, and whether a note to switch it on
/// again was left.
fn search(what: Searching) -> (Option<u128>, bool) {
    let (mut tools, folder) = lipc(what.name, None, false);
    let here = folder.display().to_string();
    let script = |name: &str, text: String| {
        fs::write(folder.join(name), format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(folder.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    };
    script("get", format!("cat '{here}/'\"$2\" 2>/dev/null"));
    script(
        "set",
        format!(
            "echo \"$@\" >>'{here}/sets'\n[ \"$3\" != enable ] || echo \"$4\" >'{here}/enable'"
        ),
    );
    // The first run of a new script takes long on some machines.
    for tool in ["get", "set"] {
        let _ = std::process::Command::new(folder.join(tool)).output();
    }
    let _ = fs::remove_file(folder.join("sets"));
    let _ = fs::remove_file(folder.join("enable"));
    if let Some(enabled) = what.enabled {
        fs::write(folder.join("enable"), enabled).unwrap();
        let state = if what.lost > 0 {
            "CONNECTED"
        } else {
            "PENDING"
        };
        fs::write(folder.join("cmState"), state).unwrap();
    }
    if what.lost > 0 {
        fs::write(folder.join("link"), "up\n").unwrap();
    }
    tools.link = folder.join("link");
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    );
    app.minute = SLOW;
    app.shared.settings.sleep_after_minutes = 30;
    app.shared.settings.wifi_stop_searching = !what.keep;
    app.shared.tools = Some(tools);
    app.shared.sources.data = Some(folder.join("data"));
    let started = Instant::now();
    app.start_with(Box::new(Joining {
        from: started + SLOW * what.joins.0 - SLOW / 10,
        until: started + SLOW * what.joins.1,
    }));
    let (sender, received) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let (events, end, lost) = (what.events, what.end, what.lost);
    let watched = folder.clone();
    let player = std::thread::spawn(move || {
        let mut events = events.into_iter().peekable();
        let mut off = None;
        while started.elapsed() < SLOW * end {
            let now = started.elapsed().as_millis() / SLOW.as_millis();
            if lost > 0 && now >= u128::from(lost) && watched.join("link").exists() {
                fs::remove_file(watched.join("link")).unwrap();
                fs::write(watched.join("cmState"), "PENDING").unwrap();
            }
            if events.peek().is_some_and(|e| now >= u128::from(e.0)) {
                sender.send(events.next().unwrap().1).unwrap();
            }
            let sets = fs::read_to_string(watched.join("sets")).unwrap_or_default();
            if off.is_none() && sets.contains("wifid enable 0") {
                off = Some(now);
            }
            std::thread::sleep(SLOW / 10);
        }
        sender.send(Event::Quit).unwrap();
        off
    });
    let mut device = Kindle::default();
    app.run(&mut device, &received, Limits::default(), started, None)
        .unwrap();
    let off = player.join().unwrap();
    let noted = folder.join("data/wifi-off").exists();
    fs::remove_dir_all(folder).unwrap();
    (off, noted)
}

#[test]
fn wifi_that_finds_no_network_is_switched_off_after_two_minutes() {
    let (off, noted) = search(Searching {
        name: "never",
        enabled: Some("1"),
        end: 6,
        ..Searching::default()
    });
    // It was on at the start, so it is noted to be on again.
    assert!(matches!(off, Some(2)), "{off:?}");
    assert!(noted);
}

#[test]
fn the_two_minutes_start_when_a_connection_is_lost() {
    let (off, _) = search(Searching {
        name: "lost",
        enabled: Some("1"),
        lost: 3,
        end: 9,
        ..Searching::default()
    });
    assert!(off.is_some_and(|m| (5..=6).contains(&m)), "{off:?}");
}

#[test]
fn joining_and_sleep_start_the_two_minutes_anew() {
    let (off, _) = search(Searching {
        name: "joining",
        enabled: Some("1"),
        joins: (2, 4),
        end: 9,
        ..Searching::default()
    });
    assert!(off.is_some_and(|m| (5..=6).contains(&m)), "{off:?}");
    let (off, _) = search(Searching {
        name: "sleeping",
        enabled: Some("1"),
        events: vec![(1, Event::Sleep), (5, Event::Wake)],
        end: 10,
        ..Searching::default()
    });
    assert!(off.is_some_and(|m| (7..=8).contains(&m)), "{off:?}");
}

#[test]
fn wifi_that_is_off_unreadable_connected_or_to_stay_is_left_alone() {
    for (name, enabled, lost, keep) in [
        ("is-off", Some("0"), 0, false),
        ("unreadable", None, 0, false),
        ("connected", Some("1"), 100, false),
        ("kept", Some("1"), 0, true),
    ] {
        let (off, noted) = search(Searching {
            name,
            enabled,
            lost,
            keep,
            end: 5,
            ..Searching::default()
        });
        assert_eq!((off, noted), (None, false), "{name}");
    }
}

/// What the light stood at when something happened.
struct Lit {
    file: PathBuf,
    seen: Vec<(&'static str, String)>,
    /// What the Kindle does itself on waking.
    system_sleeps: bool,
}

impl Lit {
    fn note(&mut self, what: &'static str) {
        let level = fs::read_to_string(&self.file).unwrap_or_default();
        self.seen.push((what, level.trim().to_owned()));
    }
}

impl Device for Lit {
    fn show(&mut self, _: &Canvas, refresh: Refresh) -> io::Result<()> {
        if refresh == Refresh::Full {
            self.note("picture");
        }
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn system_sleeps(&self) -> bool {
        self.system_sleeps
    }

    fn sleeping(&mut self, on: bool) {
        self.note(if on { "asleep" } else { "waking" });
    }
}

/// A screen whose every tap is the sleep button.
struct Button;

impl Screen for Button {
    fn draw(&mut self, _: &mut Canvas, _: &mut Context) {}

    fn tap(&mut self, _: i32, _: i32, context: &mut Context) -> ScreenRequest {
        context.shared.sleep_asked = true;
        ScreenRequest::Nothing
    }
}

/// Runs the events, each after its time in tenths of a minute, with the light
/// at `level`. Gives what the light was at each step and at the end, and
/// whether the launcher still has a note.
fn lit(
    name: &str,
    level: &str,
    system_sleeps: bool,
    events: Vec<(u32, Event)>,
) -> (Vec<(&'static str, String)>, String, bool) {
    let (tools, folder) = lipc(name, None, false);
    let file = tools.backlight.clone();
    fs::write(&file, level).unwrap();
    let data = folder.join("data");
    fs::create_dir_all(&data).unwrap();
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    );
    app.minute = MINUTE;
    app.shared.tools = Some(tools);
    app.shared.sources.data = Some(data.clone());
    app.start_with(Box::new(Button));
    let (sender, received) = mpsc::channel();
    let watched = file.clone();
    let player = std::thread::spawn(move || {
        let mut at = Vec::new();
        for (tenths, event) in events {
            std::thread::sleep(MINUTE * tenths / 10);
            at.push(fs::read_to_string(&watched).unwrap_or_default());
            sender.send(event).unwrap();
        }
        std::thread::sleep(MINUTE / 2);
        at.push(fs::read_to_string(&watched).unwrap_or_default());
        sender.send(Event::Quit).unwrap();
    });
    let mut device = Lit {
        file: file.clone(),
        seen: Vec::new(),
        system_sleeps,
    };
    app.run(
        &mut device,
        &received,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    player.join().unwrap();
    let end = fs::read_to_string(&file).unwrap_or_default();
    let noted = data.join("light-out").exists();
    fs::remove_dir_all(folder).unwrap();
    (device.seen, end.trim().to_owned(), noted)
}

fn steps(seen: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    seen.iter().map(|(w, l)| (*w, (*l).to_owned())).collect()
}

#[test]
fn the_light_goes_first_and_comes_back_after_the_page() {
    let events = vec![(2, Event::Sleep), (5, Event::Wake)];
    let (seen, end, noted) = lit("light", "900", false, events);
    let expected = [
        ("picture", "900"),
        ("picture", "0"),
        ("asleep", "0"),
        ("waking", "0"),
        ("picture", "0"),
    ];
    assert_eq!(seen, steps(&expected));
    assert_eq!((end.as_str(), noted), ("900", false));
    // With the Kindle's own sleep screen it goes first too; woken at once.
    let events = vec![(2, Event::Sleep), (0, Event::Wake)];
    let (seen, end, noted) = lit("light-ads", "900", true, events);
    assert_eq!(seen[1], ("asleep", "0".into()));
    assert_eq!((end.as_str(), noted), ("900", false));
}

#[test]
fn the_button_puts_the_light_out_and_a_refused_sleep_or_a_touch_brings_it_back() {
    // Refused: nothing comes of the tap.
    let (_, end, noted) = lit("light-refused", "900", false, vec![(2, tap())]);
    assert_eq!((end.as_str(), noted), ("900", false));
    // The Kindle sleeps at once, and the app's end while asleep lights it.
    let events = vec![(2, tap()), (0, Event::Sleep)];
    let (seen, end, noted) = lit("light-button", "900", false, events);
    assert_eq!(seen[1..], steps(&[("picture", "0"), ("asleep", "0")]));
    assert_eq!((end.as_str(), noted), ("900", false));
    let events = vec![(2, tap()), (0, Event::Wake)];
    let (_, end, noted) = lit("light-cut-short", "900", false, events);
    assert_eq!((end.as_str(), noted), ("900", false));
}

#[test]
fn a_light_that_was_off_stays_off() {
    let events = vec![(2, tap()), (0, Event::Sleep), (2, Event::Wake)];
    let (seen, end, noted) = lit("light-off", "0", false, events);
    assert!(seen.iter().all(|(_, level)| level == "0"), "{seen:?}");
    assert_eq!((end.as_str(), noted), ("0", false));
}

#[test]
fn a_light_the_kindle_lit_itself_is_left_so() {
    let (tools, folder) = lipc("light-own", None, false);
    let file = &tools.backlight;
    fs::write(file, "900\n").unwrap();
    let mut light = Light::default();
    assert!(light.out(file, Some(&folder)));
    assert_eq!(fs::read_to_string(folder.join("light-out")).unwrap(), "900");
    fs::write(file, "300").unwrap();
    light.back();
    assert_eq!(fs::read_to_string(file).unwrap(), "300");
    assert!(!folder.join("light-out").exists());
    // No file: nothing is done.
    assert!(!light.out(&folder.join("none"), Some(&folder)));
    fs::remove_dir_all(folder).unwrap();
}

/// Sleeps and wakes with the clock moved by `seconds` meanwhile, and says
/// which parts were shown alone in the two seconds after.
fn woken_after(seconds: i64, system_sleeps: bool) -> Vec<(i32, i32, Duration)> {
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    );
    let asked = Cell::new(0);
    app.wall = Box::new(move || {
        let moved = Duration::from_secs(seconds.unsigned_abs());
        let start = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        match asked.replace(asked.get() + 1) {
            0 => start,
            _ if seconds < 0 => start - moved,
            _ => start + moved,
        }
    });
    app.start_with(Box::new(Page { wanted: None }));
    let (sender, received) = mpsc::channel();
    let mut device = Kindle {
        start: Some(Instant::now()),
        system_sleeps,
        ..Kindle::default()
    };
    let player = std::thread::spawn(move || {
        sender.send(Event::Sleep).unwrap();
        sender.send(Event::Wake).unwrap();
        std::thread::sleep(Duration::from_millis(2200));
        sender.send(Event::Quit).unwrap();
    });
    app.run(
        &mut device,
        &received,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    player.join().unwrap();
    device.parts
}

#[test]
fn after_a_long_sleep_the_bottom_of_the_page_is_shown_once_more() {
    let parts = woken_after(2 * 3600, false);
    let [(top, height, at)] = parts[..] else {
        panic!("{parts:?}");
    };
    let screen = ScreenMetrics::compute(ScreenShape::PW4).screen.height;
    assert_eq!((top + height, height), (screen, (screen + 9) / 10));
    assert!(at >= Duration::from_millis(1500), "{at:?}");
}

#[test]
fn not_after_a_short_one_a_clock_set_back_or_the_kindles_own_screen() {
    for (seconds, system_sleeps) in [(600, false), (-7200, false), (7200, true)] {
        assert_eq!(woken_after(seconds, system_sleeps), [], "{seconds}");
    }
}
