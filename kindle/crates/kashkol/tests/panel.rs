//! The quick panel over a made-up page, with programs that stand for the
//! Kindle's.

mod common;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::fonts_folder;
use kashkol::app::{App, Limits};
use kashkol::canvas::{BLACK, Canvas, Rect};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::events::Post;
use kashkol::device::hardware::Tools;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::{Context, Fixed, Screen, ScreenRequest, TestPageFacts, panel};
use kashkol::text::Fonts;

struct Page;

impl Screen for Page {
    fn draw(&mut self, canvas: &mut Canvas, _: &mut Context) {
        canvas.fill(Rect::new(100, 1200, 50, 50), BLACK);
    }

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        panic!("the page got a tap meant to close the panel");
    }
}

#[derive(Default)]
struct Shown {
    whole: Vec<Vec<u8>>,
    parts: Vec<(Rect, Vec<u8>)>,
}

impl Device for Shown {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> io::Result<()> {
        self.whole.push(canvas.pixels.clone());
        Ok(())
    }

    fn show_area(&mut self, canvas: &Canvas, area: Rect, refresh: Refresh) -> io::Result<()> {
        if refresh == Refresh::Fast {
            let grey = (area.y..area.y + area.h)
                .flat_map(|y| (area.x..area.x + area.w).map(move |x| (x, y)))
                .find(|&(x, y)| !matches!(canvas.pixels[(y * canvas.width + x) as usize], 0 | 255));
            assert_eq!(grey, None, "grey in an area shown in black and white");
        }
        self.parts.push((area, canvas.pixels.clone()));
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

fn script(folder: &Path, name: &str, body: &str) -> PathBuf {
    let path = folder.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn app() -> App {
    App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    )
}

/// Sends gestures a moment apart, then ends the app.
fn play(app: &mut App, gestures: Vec<Gesture>) -> Shown {
    let (sender, events) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let player = std::thread::spawn(move || {
        for gesture in gestures {
            std::thread::sleep(Duration::from_millis(60));
            sender.send(Event::Touch(gesture)).unwrap();
        }
        std::thread::sleep(Duration::from_millis(200));
        sender.send(Event::Quit).unwrap();
    });
    let mut device = Shown::default();
    app.run(
        &mut device,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    player.join().unwrap();
    device
}

/// Becomes another screen when told to.
struct Opens;

impl Screen for Opens {
    fn draw(&mut self, _: &mut Canvas, _: &mut Context) {}

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    fn event(&mut self, event: &dyn std::any::Any, _: &mut Context) -> ScreenRequest {
        if event.is::<u8>() {
            ScreenRequest::Replace(Box::new(Page))
        } else {
            ScreenRequest::Nothing
        }
    }
}

#[test]
fn what_opens_under_the_panel_shows_when_it_closes() {
    let mut app = app();
    app.shared.sources.fonts = fonts_folder();
    app.start_with(Box::new(Opens));
    let (sender, events) = mpsc::channel();
    let post = Post::new(sender.clone());
    app.shared.post = post.clone();
    let player = std::thread::spawn(move || {
        let wait = || std::thread::sleep(Duration::from_millis(100));
        sender.send(Event::Touch(down_from(20))).unwrap();
        wait();
        post.send(1u8);
        wait();
        sender
            .send(Event::Touch(Gesture::Tap { x: 500, y: 1300 }))
            .unwrap();
        wait();
        sender.send(Event::Quit).unwrap();
    });
    let mut device = Shown::default();
    app.run(
        &mut device,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    player.join().unwrap();
    let last = device.whole.last().unwrap();
    assert_eq!(last[1210 * 1072 + 110], BLACK);
}

fn down_from(y: i32) -> Gesture {
    Gesture::Swipe { x: 500, y, dy: 500 }
}

#[test]
fn it_opens_from_the_top_edge_and_leaves_the_page_as_it_was() {
    let mut app = app();
    app.shared.sources.fonts = fonts_folder();
    app.start_with(Box::new(Page));
    let shown = play(
        &mut app,
        // Lower down, a swipe does nothing; from the edge it opens; a tap
        // outside closes without reaching the page.
        vec![
            down_from(400),
            down_from(20),
            Gesture::Tap { x: 500, y: 1300 },
        ],
    );
    assert_eq!(shown.whole.len(), 1, "the page was drawn once");
    let page = &shown.whole[0];
    let (area, open) = &shown.parts[0];
    assert!(area.y == 0 && area.h < 1100, "{area:?}");
    assert_ne!(open, page);
    let (closed_area, closed) = shown.parts.last().unwrap();
    assert_eq!(closed_area, area);
    assert_eq!(closed, page);
}

#[test]
fn nothing_grey_is_shown_in_black_and_white() {
    let root = std::env::temp_dir().join(format!("kashkol-panel-du-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let tools = answering(&root, "du", 0, "10");
    let mut app = knowing(&tools, 10);
    app.shared.sources.fonts = fonts_folder();
    app.start_with(Box::new(Page));
    let tap = |x, y| Gesture::Tap { x, y };
    // Wi-Fi says "Starting…"; a step of the light, and a place on its bar.
    let shown = play(
        &mut app,
        vec![down_from(20), tap(125, 170), tap(912, 364), tap(800, 364)],
    );
    // Opened, and each of the three taps.
    assert_eq!(shown.parts.len(), 4);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_tap_on_the_sun_switches_the_light_off_and_on_again() {
    let root = std::env::temp_dir().join(format!("kashkol-panel-sun-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let tools = answering(&root, "sun", 0, "17");
    let sun = Gesture::Tap { x: 60, y: 364 };
    let mut last = 0;
    for (taps, level) in [(1, 0), (2, 17), (3, 0)] {
        let mut app = knowing(&tools, 17);
        app.shared.sources.fonts = fonts_folder();
        app.start_with(Box::new(Page));
        let mut steps = vec![down_from(20)];
        steps.extend(std::iter::repeat_n(sun, taps));
        let shown = play(&mut app, steps);
        assert_eq!(shown.parts.len(), taps + 1);
        assert_eq!(app.shared.light, Some(level), "after {taps}");
        last = app.shared.settings.light_when_on;
    }
    assert_eq!(last, 17);

    // Off when Kashkol starts: on to what is in the settings.
    let tools = answering(&root, "dark", 0, "0");
    let mut app = knowing(&tools, 0);
    app.shared.sources.fonts = fonts_folder();
    app.shared.settings.light_when_on = 6;
    app.start_with(Box::new(Page));
    play(&mut app, vec![down_from(20), sun]);
    assert_eq!(app.shared.light, Some(6));
    let _ = fs::remove_dir_all(&root);
}

/// Shows pictures as [`Shown`] does, under a finger that has always moved on
/// by the time the display is free again.
struct Finger {
    shown: Shown,
    sender: Option<mpsc::Sender<Event>>,
    steps: std::array::IntoIter<Gesture, 4>,
}

impl Device for Finger {
    fn show(&mut self, canvas: &Canvas, refresh: Refresh) -> io::Result<()> {
        self.shown.show(canvas, refresh)
    }

    fn show_area(&mut self, canvas: &Canvas, area: Rect, refresh: Refresh) -> io::Result<()> {
        self.shown.show_area(canvas, area, refresh)
    }

    fn wait(&mut self) -> io::Result<()> {
        std::thread::sleep(Duration::from_millis(100));
        let sent = self.steps.next().map(Event::Touch);
        // Nothing more is shown once the finger is gone.
        if let (Some(event), Some(sender)) = (sent, &self.sender) {
            sender.send(event).unwrap();
        }
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

/// The place on the light's bar, and level with it.
const BAR: (i32, i32) = (800, 364);

#[test]
fn the_bar_goes_along_with_a_finger_that_never_rests() {
    let root = std::env::temp_dir().join(format!("kashkol-panel-drag-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let tools = answering(&root, "drag", 0, "22");
    // Lifted askew, where the last movement says best where it was.
    let ends = [
        Gesture::Side {
            x: BAR.0,
            y: BAR.1,
            dx: -500,
        },
        Gesture::Swipe {
            x: BAR.0,
            y: BAR.1,
            dy: 600,
        },
        Gesture::Slant {
            x: BAR.0,
            y: BAR.1,
            dx: -500,
            dy: 300,
        },
        Gesture::Lift { x: 300, y: 380 },
    ];
    for (end, rests) in ends.into_iter().zip([false, false, true, true]) {
        let mut app = knowing(&tools, 22);
        app.shared.sources.fonts = fonts_folder();
        app.start_with(Box::new(Page));
        let (sender, events) = mpsc::channel();
        app.shared.post = Post::new(sender.clone());
        let to = |x| Gesture::Move { x, y: BAR.1 + 20 };
        let first = to(700);
        let steps = [600, 500, 400, 300].map(to).into_iter();
        let mut device = Finger {
            shown: Shown::default(),
            sender: Some(sender.clone()),
            steps,
        };
        let player = std::thread::spawn(move || {
            let touch = |gesture| sender.send(Event::Touch(gesture)).unwrap();
            touch(down_from(20));
            std::thread::sleep(Duration::from_millis(400));
            touch(Gesture::Press { x: BAR.0, y: BAR.1 });
            // Longer than a finger rests before it counts as held.
            std::thread::sleep(Duration::from_millis(if rests { 800 } else { 20 }));
            touch(first);
            std::thread::sleep(Duration::from_millis(1500));
            touch(end);
            std::thread::sleep(Duration::from_millis(300));
            sender.send(Event::Quit).unwrap();
        });
        app.run(
            &mut device,
            &events,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
        player.join().unwrap();
        assert_eq!(app.shared.light, Some(3), "{end:?}");
        // The panel, and then the bar on its way and not only at its end.
        let shown = device.shown.parts.len();
        assert!(shown >= 4, "{end:?}: shown {shown} times");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_level_on_its_way_is_not_overtaken_by_a_question() {
    let root = std::env::temp_dir().join(format!("kashkol-panel-late-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let kept = root.join("level");
    fs::write(&kept, "22").unwrap();
    let kept_at = kept.display();
    let tools = Tools {
        get: script(
            &root,
            "get",
            &format!("case $2 in flIntensity) cat '{kept_at}';; *) echo 0;; esac"),
        ),
        // A Kindle that takes a moment to change its light.
        set: script(
            &root,
            "set",
            &format!("sleep 0.5; echo \"$4\" >'{kept_at}'"),
        ),
        link: root.join("no-link"),
        backlight: root.join("brightness"),
        ..Tools::default()
    };
    let mut app = knowing(&tools, 22);
    app.shared.sources.fonts = fonts_folder();
    app.start_with(Box::new(Page));
    let (sender, events) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let changed = kept.clone();
    let player = std::thread::spawn(move || {
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        let touch = |gesture| sender.send(Event::Touch(gesture)).unwrap();
        wait(500);
        touch(down_from(20));
        wait(300);
        // Dimmer, the panel closed, and opened again at once.
        touch(Gesture::Tap { x: 300, y: BAR.1 });
        wait(60);
        touch(Gesture::Tap { x: 500, y: 1300 });
        touch(down_from(20));
        let started = Instant::now();
        while fs::read_to_string(&changed).is_ok_and(|level| level.trim() != "3")
            && started.elapsed() < PATIENCE
        {
            wait(20);
        }
        // The question that came after it.
        wait(1000);
        sender.send(Event::Quit).unwrap();
    });
    let mut device = Shown::default();
    app.run(
        &mut device,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    player.join().unwrap();
    assert_eq!(fs::read_to_string(&kept).unwrap().trim(), "3");
    assert_eq!(
        app.shared.light,
        Some(3),
        "the bar went back to the old level"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_hung_kindle_program_delays_nothing() {
    let root = std::env::temp_dir().join(format!("kashkol-panel-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let hangs = script(&root, "hangs", "exec sleep 30");
    let tools = Tools {
        get: hangs.clone(),
        set: hangs,
        link: root.join("link"),
        backlight: root.join("brightness"),
        ..Tools::default()
    };
    let app = &mut app();
    let mut context = Context {
        fonts: &mut app.fonts,
        covers: &mut app.covers,
        facts: &app.facts,
        metrics: app.metrics,
        shared: &mut app.shared,
        book: None,
    };
    context.shared.sources.fonts = fonts_folder();
    context.shared.tools = Some(tools.clone());
    let started = Instant::now();
    for _ in 0..200 {
        let mut screen = panel::open_with(&mut context, tools.clone());
        screen.draw(&mut app.canvas, &mut context);
    }
    let took = started.elapsed();
    assert!(took < Duration::from_secs(20), "{took:?}");
    fs::remove_dir_all(&root).unwrap();
}

/// Opens the panel over a page, waits, and gives back what was shown of it.
fn panel_shows(app: &mut App, wait: Duration) -> Vec<Vec<u8>> {
    panel_shows_when(app, || true, wait)
}

/// The same, once `ready`, on a busy computer too.
fn panel_shows_when(
    app: &mut App,
    ready: impl Fn() -> bool + Send + 'static,
    wait: Duration,
) -> Vec<Vec<u8>> {
    app.shared.sources.fonts = fonts_folder();
    app.start_with(Box::new(Page));
    let (sender, events) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let player = std::thread::spawn(move || {
        // After what is asked at the start, where that is quick.
        let started = Instant::now();
        while !ready() && started.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(500));
        sender.send(Event::Touch(down_from(20))).unwrap();
        std::thread::sleep(wait);
        sender.send(Event::Quit).unwrap();
    });
    let mut device = Shown::default();
    let started = Instant::now();
    app.run(&mut device, &events, Limits::default(), started, None)
        .unwrap();
    player.join().unwrap();
    // The panel reaches from the top; the rest is the status line, if shown.
    let panel = device.parts.into_iter().filter(|(a, _)| a.y < 600);
    panel.map(|(_, pixels)| pixels).collect()
}

/// The most an answer that must come is waited for.
const PATIENCE: Duration = Duration::from_secs(20);

/// Programs that answer after `seconds`: the light is `light`, Wi-Fi is off.
fn answering(root: &Path, name: &str, seconds: u32, light: &str) -> Tools {
    let get = format!(
        "sleep {seconds}\ncase $2 in flIntensity) echo '{light}';; enable) echo 0;; esac\n\
         echo $2 >>'{}'",
        root.join(format!("{name}-answered")).display()
    );
    Tools {
        get: script(root, name, &get),
        set: script(root, "set", "exit 0"),
        link: root.join("no-link"),
        backlight: root.join("brightness"),
        ..Tools::default()
    }
}

/// An app that last heard of this light, with the Wi-Fi off.
fn knowing(tools: &Tools, light: u8) -> App {
    let mut app = app();
    app.shared.tools = Some(tools.clone());
    app.shared.light = Some(light);
    app.shared.wifi_state = Some(ui::quick::Wifi::Off);
    // The clock stands, so that pictures of different runs can be compared.
    app.shared.fixed = Some(Fixed {
        time: 1_800_000_000,
        battery: Some((80, false)),
    });
    app
}

#[test]
fn the_first_picture_has_the_light_and_nothing_is_shown_again() {
    let root = std::env::temp_dir().join(format!("kashkol-known-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let long = Duration::from_millis(3000);
    let short = Duration::from_millis(300);

    // Slow tools that agree: one picture, complete from the start.
    let same = answering(&root, "same", 2, "7");
    let shown = panel_shows(&mut knowing(&same, 7), long);
    assert_eq!(shown.len(), 1, "a second refresh though nothing changed");
    let at_seven = shown[0].clone();

    // The first picture is the last known one; a changed level follows.
    let changed = answering(&root, "changed", 2, "12");
    let shown = panel_shows(&mut knowing(&changed, 7), long);
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0], at_seven);
    let at_twelve = panel_shows(&mut knowing(&changed, 12), short);
    assert_eq!(at_twelve[0], shown[1]);
    assert_ne!(at_twelve[0], at_seven);

    // Failing, hanging and nonsense leave what was known.
    for (name, seconds, light) in [("nonsense", 0, "bright"), ("hangs", 30, "3")] {
        let tools = answering(&root, name, seconds, light);
        let shown = panel_shows(&mut knowing(&tools, 7), short * 3);
        assert_eq!(shown, std::slice::from_ref(&at_seven), "{name}");
    }
    let mut fails = answering(&root, "fails", 0, "3");
    fails.get = script(&root, "failing", "exit 1");
    let shown = panel_shows(&mut knowing(&fails, 7), short * 3);
    assert_eq!(shown, std::slice::from_ref(&at_seven));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_light_is_asked_after_the_start() {
    let root = std::env::temp_dir().join(format!("kashkol-asked-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let tools = answering(&root, "quick", 0, "9");
    let mut app = app();
    app.shared.tools = Some(tools.clone());
    let answers = root.join("quick-answered");
    let answered = move || {
        let said = fs::read_to_string(&answers).unwrap_or_default();
        said.contains("flIntensity") && said.contains("enable")
    };
    let shown = panel_shows_when(&mut app, answered, Duration::from_millis(500));
    assert_eq!(shown.len(), 1, "known before the panel was opened");
    assert_eq!(app.shared.light, Some(9));
    assert!(!app.shared.wifi);

    // The link's file says the Wi-Fi is up before any program has answered.
    fs::write(root.join("link"), "up\n").unwrap();
    let mut slow = answering(&root, "slow", 30, "9");
    slow.link = root.join("link");
    let mut app = knowing(&slow, 9);
    app.shared.wifi_state = None;
    panel_shows(&mut app, Duration::from_millis(100));
    assert!(app.shared.wifi);
    fs::remove_dir_all(&root).unwrap();
}
