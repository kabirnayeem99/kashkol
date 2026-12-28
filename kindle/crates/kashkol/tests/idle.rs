//! Sleep after a time without a touch: the frame with a made-up screen and a
//! short minute, and the power button with programs standing for lipc.

mod common;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use common::fonts_folder;
use kashkol::app::{App, Device, Event, Limits};
use kashkol::canvas::Canvas;
use kashkol::layout::{Key, Layout};
use kashkol::library::Library;
use kashkol::log::Log;
use kashkol::screens::panel::Tools;
use kashkol::screens::{Context, Outcome, Refresh, Screen, Stats};
use kashkol::text::Fonts;
use kashkol::touch::Gesture;

const MINUTE: Duration = Duration::from_millis(100);

/// A screen that wants the Kindle awake for so many minutes after the last
/// touch.
struct Page {
    wanted: Option<u32>,
}

impl Screen for Page {
    fn draw(&mut self, _: &mut Canvas, _: &mut Context) {}

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> Outcome {
        Outcome::Nothing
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

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn user_active(&mut self) {
        self.reset.push(self.since());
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
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        Library::empty(),
        Stats::default(),
        Log::default(),
        Layout::compute(Key::PW4),
    );
    app.minute = MINUTE;
    app.shared.settings.sleep_after_minutes = after;
    app.start_with(Box::new(Page { wanted }));
    let (sender, received) = mpsc::channel();
    let mut device = Kindle {
        start: Some(Instant::now()),
        events: Some(sender.clone()),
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
