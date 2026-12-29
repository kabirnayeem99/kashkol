//! The app driven as the Kindle drives it, with a pretend screen.
//!
//! Needs the fonts: `KASHKOL_FONTS`, else `rust/fonts`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use kashkol::app::{App, Ended, Limits};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::TestPageFacts;
use kashkol::text::Fonts;

/// The menu, "Exit Kashkol" and "Exit to Kindle".
const EXIT: [Event; 3] = [
    Event::Touch(Gesture::Tap { x: 1007, y: 139 }),
    Event::Touch(Gesture::Tap { x: 728, y: 592 }),
    Event::Touch(Gesture::Tap { x: 536, y: 636 }),
];
const TEST: Event = Event::Touch(Gesture::Tap { x: 790, y: 55 });
const UP: Event = Event::Touch(Gesture::Swipe {
    x: 0,
    y: 700,
    dy: -500,
});

fn then_exit(mut events: Vec<Event>) -> Vec<Event> {
    events.extend(EXIT);
    events
}

fn fonts_folder() -> PathBuf {
    std::env::var_os("KASHKOL_FONTS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts"),
        PathBuf::from,
    )
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("kashkol-app-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("books")).unwrap();
        Folder(path)
    }

    fn book(&self, name: &str) -> PathBuf {
        let path = self.0.join("books").join(name);
        fs::write(&path, "not really a book").unwrap();
        path
    }

    fn app(&self) -> App {
        let fonts = Fonts::open(&fonts_folder()).expect("set KASHKOL_FONTS to the font folder");
        let covers = CoverCache::open(&self.0.join("books"), Some(self.0.join("cache")));
        App::new(
            fonts,
            covers,
            TestPageFacts::default(),
            Log::new(self.0.join("log")),
            ScreenMetrics::compute(ScreenShape::PW4),
        )
    }

    fn log(&self) -> String {
        fs::read_to_string(self.0.join("log")).unwrap_or_default()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Pretend {
    /// What happened, in order.
    history: Vec<String>,
    grabbed: bool,
    /// A Kindle with ads, which shows its own sleep screen.
    ads: bool,
}

impl Device for Pretend {
    fn show(&mut self, canvas: &Canvas, refresh: Refresh) -> io::Result<()> {
        assert!(canvas.pixels.iter().any(|&p| p < 128), "a blank screen");
        self.history.push(format!("{refresh:?}"));
        Ok(())
    }

    fn grab(&mut self, on: bool) -> io::Result<()> {
        if on != self.grabbed {
            self.history.push(if on { "grab" } else { "ungrab" }.into());
        }
        self.grabbed = on;
        Ok(())
    }

    fn system_sleeps(&self) -> bool {
        self.ads
    }

    fn sleeping(&mut self, on: bool) {
        self.history.push(format!("sleeping {on}"));
    }
}

/// Sends the events a moment apart, so that each finds the screen finished.
fn drive(app: &mut App, events: Vec<Event>, limits: Limits) -> (Ended, Pretend) {
    drive_on(Pretend::default(), app, events, limits)
}

fn drive_on(
    mut device: Pretend,
    app: &mut App,
    events: Vec<Event>,
    limits: Limits,
) -> (Ended, Pretend) {
    let (sender, receiver) = mpsc::channel();
    let player = std::thread::spawn(move || {
        for event in events {
            std::thread::sleep(Duration::from_millis(150));
            if sender.send(event).is_err() {
                return;
            }
        }
        // Keep the channel open so that only the limits end the run.
        std::thread::sleep(Duration::from_secs(2));
    });
    let ended = app
        .run(&mut device, &receiver, limits, Instant::now(), Some(5))
        .unwrap();
    drop(receiver);
    player.join().unwrap();
    assert!(!device.grabbed, "the touchscreen was not given back");
    // Whether the covers are filled in before the next event depends on speed.
    device.history.retain(|h| h != "Partial");
    (ended, device)
}

#[test]
fn exit_ends_the_run_and_gives_the_touchscreen_back() {
    let folder = Folder::new("exit");
    folder.book("A Book - A Writer.pdf");
    let (ended, device) = drive(&mut folder.app(), then_exit(vec![]), Limits::default());
    assert_eq!(ended, Ended::Exit);
    assert_eq!(device.history, ["grab", "Full", "ungrab"]);
}

#[test]
fn an_empty_and_a_missing_folder_still_show_a_screen_with_exit() {
    for name in ["empty", "missing"] {
        let folder = Folder::new(name);
        if name == "missing" {
            fs::remove_dir(folder.0.join("books")).unwrap();
        }
        let mut app = folder.app();
        assert_eq!(app.covers.error.is_some(), name == "missing");
        let (ended, _) = drive(&mut app, then_exit(vec![UP]), Limits::default());
        assert_eq!(ended, Ended::Exit);
    }
}

#[test]
fn scrolling_moves_whole_rows_and_stops_at_the_ends() {
    let folder = Folder::new("scroll");
    for i in 0..20 {
        folder.book(&format!("Book {i:02}.pdf"));
    }
    let mut app = folder.app();
    // Five rows of four, three on screen.
    let down = Event::Touch(Gesture::Swipe {
        x: 0,
        y: 700,
        dy: 500,
    });
    drive(&mut app, then_exit(vec![down, UP]), Limits::default());
    assert_eq!(app.top_row(), 2);
    let far = || {
        Event::Touch(Gesture::Swipe {
            x: 0,
            y: 1400,
            dy: -1400,
        })
    };
    drive(
        &mut app,
        then_exit(vec![far(), far(), far()]),
        Limits::default(),
    );
    assert_eq!(app.top_row(), 2);
    assert!(folder.log().contains("scroll "), "{}", folder.log());
}

#[test]
fn page_buttons_turn_like_half_a_screen_and_do_nothing_asleep() {
    let folder = Folder::new("buttons");
    for i in 0..20 {
        folder.book(&format!("Book {i:02}.pdf"));
    }
    let on = || Event::PageButton { forward: true };
    let mut app = folder.app();
    drive(&mut app, then_exit(vec![on()]), Limits::default());
    assert_eq!(app.top_row(), 2);
    // Pressed on the sleep screen.
    let back = Event::PageButton { forward: false };
    let events = vec![Event::Sleep, back, TEST, Event::Wake];
    drive(&mut app, then_exit(events), Limits::default());
    assert_eq!(app.top_row(), 2);
}

#[test]
fn what_comes_right_after_waking_is_not_lost() {
    let folder = Folder::new("wake");
    folder.book("A Book.pdf");
    let (sender, receiver) = mpsc::channel();
    for event in [Event::Sleep, Event::Wake, Event::Quit] {
        sender.send(event).unwrap();
    }
    let limits = Limits {
        idle: Duration::from_secs(3),
        ..Limits::default()
    };
    let mut device = Pretend::default();
    let ended = folder
        .app()
        .run(&mut device, &receiver, limits, Instant::now(), None)
        .unwrap();
    assert_eq!(ended, Ended::Quit);
}

#[test]
fn nothing_is_drawn_or_grabbed_while_asleep() {
    let folder = Folder::new("sleep");
    folder.book("A Book.pdf");
    let mut events = vec![Event::Sleep];
    // Touches on the sleep screen, even on the way out, are not for the app.
    events.extend(EXIT);
    events.extend([TEST, Event::Sleep, Event::Wake]);
    events.extend(EXIT);
    let (ended, device) = drive(&mut folder.app(), events, Limits::default());
    assert_eq!(ended, Ended::Exit);
    assert_eq!(
        device.history,
        [
            "grab",
            "Full",
            // The sleep picture.
            "Full",
            "sleeping true",
            "sleeping false",
            "Full",
            "ungrab"
        ]
    );
}

#[test]
fn a_kindle_with_ads_keeps_its_own_sleep_screen_and_is_drawn_over_twice() {
    let folder = Folder::new("ads");
    folder.book("A Book.pdf");
    let device = Pretend {
        ads: true,
        ..Pretend::default()
    };
    // Long enough after waking for the second drawing.
    let waits = (0..24).map(|_| Event::Touch(Gesture::Lift { x: 0, y: 0 }));
    let events = [Event::Sleep, Event::Wake].into_iter().chain(waits);
    let events = then_exit(events.collect());
    let (ended, device) = drive_on(device, &mut folder.app(), events, Limits::default());
    assert_eq!(ended, Ended::Exit);
    assert_eq!(
        device.history,
        [
            "grab",
            "Full",
            // No picture of the app's own.
            "ungrab",
            "sleeping true",
            "sleeping false",
            "grab",
            "Full",
            "Full",
            "ungrab"
        ]
    );
}

#[test]
fn sleeping_and_waking_again_and_again_ends_where_it_began() {
    let folder = Folder::new("again");
    folder.book("A Book.pdf");
    let events = [
        // Told twice, woken at once, and woken without having slept.
        Event::Sleep,
        Event::Sleep,
        Event::Wake,
        Event::Sleep,
        Event::Wake,
        Event::Wake,
    ];
    let (ended, device) = drive(
        &mut folder.app(),
        then_exit(events.into()),
        Limits::default(),
    );
    assert_eq!(ended, Ended::Exit);
    let count = |what: &str| device.history.iter().filter(|h| *h == what).count();
    assert_eq!((count("sleeping true"), count("sleeping false")), (2, 2));
    // One grab for all of it: the app's picture never lets the touchscreen go.
    assert_eq!((count("grab"), count("ungrab")), (1, 1));
    let log = folder.log();
    for step in ["sleep at ", "asleep after ", "wake at ", "page back after "] {
        assert_eq!(log.matches(step).count(), 2, "{step}: {log}");
    }
}

#[test]
fn it_ends_by_itself() {
    let folder = Folder::new("limits");
    let short = Duration::from_millis(600);
    let limits = Limits {
        idle: short,
        total: Duration::from_secs(60),
    };
    assert_eq!(drive(&mut folder.app(), vec![], limits).0, Ended::Idle);

    // Touching again and again does not pass the total limit.
    let limits = Limits {
        idle: Duration::from_secs(60),
        total: short,
    };
    let taps = (0..8).map(|_| Event::Touch(Gesture::Tap { x: 5, y: 500 }));
    let (ended, _) = drive(&mut folder.app(), taps.collect(), limits);
    assert_eq!(ended, Ended::TimeLimit);

    // Nor does sleeping.
    let (ended, _) = drive(&mut folder.app(), vec![Event::Sleep], limits);
    assert_eq!(ended, Ended::TimeLimit);
}

#[test]
fn a_lost_touchscreen_ends_the_run() {
    let folder = Folder::new("lost");
    let (ended, _) = drive(&mut folder.app(), vec![Event::InputLost], Limits::default());
    assert_eq!(ended, Ended::InputLost);
}

#[test]
fn damaged_and_vanished_books_and_covers_are_shown_by_name() {
    let folder = Folder::new("damaged");
    let damaged = folder.book("Damaged - Nobody.epub");
    let gone = folder.book("Gone.epub");
    folder.book("Covered.pdf");
    let sdr = folder.0.join("books/Covered.sdr");
    fs::create_dir(&sdr).unwrap();
    fs::write(sdr.join("cover.jpg"), b"\xff\xd8 rubbish").unwrap();
    let mut app = folder.app();
    fs::remove_file(gone).unwrap();
    let (ended, _) = drive(&mut app, then_exit(vec![]), Limits::default());
    assert_eq!(ended, Ended::Exit);
    assert_eq!(app.covers.books.len(), 3);
    assert_eq!(fs::read(damaged).unwrap(), b"not really a book");
    assert_eq!(
        fs::read_dir(sdr).unwrap().count(),
        1,
        "something was written"
    );
    assert!(!folder.log().contains("Covered"), "a title was logged");
}

fn program(folder: &Folder, fonts: &Path, script: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_kashkol"))
        .arg("--books")
        .arg(folder.0.join("books"))
        .arg("--fonts")
        .arg(fonts)
        .arg("--log")
        .arg(folder.0.join("log"))
        .arg("--pictures")
        .arg(folder.0.join("pictures"))
        .args(["--script", script])
        .output()
        .unwrap()
}

#[test]
fn the_program_runs_and_a_crash_logs_only_its_place() {
    let folder = Folder::new("program");
    folder.book("Secret Title.pdf");
    let run = program(&folder, &fonts_folder(), "tap 994 55");
    assert!(run.status.success(), "{}", folder.log());
    assert!(folder.0.join("pictures/01-full.png").exists());

    let crash = program(&folder, &fonts_folder(), "panic");
    assert!(!crash.status.success());
    let log = folder.log();
    assert!(log.contains("crashed at "), "{log}");
    assert!(!log.contains("Secret"), "{log}");
}

#[test]
fn missing_fonts_end_the_program_before_anything_is_drawn() {
    let folder = Folder::new("fonts");
    let run = program(&folder, &folder.0, "tap 994 55");
    assert!(!run.status.success());
    assert!(folder.log().contains("fonts cannot be read"));
    assert!(!folder.0.join("pictures").exists());
}
