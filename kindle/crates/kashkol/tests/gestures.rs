//! Gestures over a made-up book in the whole app. The engine is one for the
//! process, so everything is in one test.

mod common;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::{fonts_folder, zip};
use kashkol::app::{App, Limits};
use kashkol::canvas::{Canvas, Rect, WHITE};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::events::Post;
use kashkol::device::hardware::Tools;
use kashkol::device::model::Lights;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::reading::OpenBook;
use kashkol::screens::{Fixed, TestPageFacts};
use kashkol::text::Fonts;
use reading_data::AppSettings;

fn book() -> Vec<u8> {
    let chapter = |n: u32| {
        let text = "<p>Boats came in before the rain. </p>".repeat(200);
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{n}</title></head><body><h1>Part {n}</h1>{text}</body></html>"#
        )
    };
    let opf = r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>en</dc:language></metadata><manifest><item id="ncx" href="t.ncx" media-type="application/x-dtbncx+xml"/><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" media-type="application/xhtml+xml"/></manifest><spine toc="ncx"><itemref idref="a"/><itemref idref="b"/></spine></package>"#;
    let points: String = [(1, "a"), (2, "b")]
        .iter()
        .map(|(n, file)| {
            format!(
                r#"<navPoint id="p{n}" playOrder="{n}"><navLabel><text>Part {n}</text></navLabel><content src="{file}.xhtml"/></navPoint>"#
            )
        })
        .collect();
    let ncx = format!(
        r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>{points}</navMap></ncx>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("t.ncx", ncx.as_bytes()),
        ("a.xhtml", chapter(1).as_bytes()),
        ("b.xhtml", chapter(2).as_bytes()),
    ])
}

/// Longer than the light's level stays.
const REST: Duration = Duration::from_secs(2);

/// The picture after a gesture, and what the display was told on the way.
type Step = (Vec<u8>, Vec<(Rect, Refresh)>);

#[derive(Default)]
struct Player {
    sender: Option<mpsc::Sender<Event>>,
    /// `None` is a rest, in which the app's own clocks run out.
    gestures: Vec<Option<Gesture>>,
    played: usize,
    screen: Vec<u8>,
    now: Vec<(Rect, Refresh)>,
    after: Vec<Step>,
}

impl Device for Player {
    fn show(&mut self, canvas: &Canvas, refresh: Refresh) -> io::Result<()> {
        self.screen.clone_from(&canvas.pixels);
        let whole = Rect::new(0, 0, canvas.width, canvas.height);
        self.now.push((whole, refresh));
        Ok(())
    }

    fn show_area(&mut self, canvas: &Canvas, area: Rect, refresh: Refresh) -> io::Result<()> {
        self.screen.clone_from(&canvas.pixels);
        self.now.push((area, refresh));
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn idle(&mut self) {
        // A step is over once; the app may rest again while a clock runs.
        if self.after.len() > self.played {
            return;
        }
        let shown = std::mem::take(&mut self.now);
        self.after.push((self.screen.clone(), shown));
        let event = match self.gestures.get(self.played) {
            Some(&Some(gesture)) => Some(Event::Touch(gesture)),
            Some(None) => {
                std::thread::sleep(REST);
                None
            }
            None => Some(Event::Quit),
        };
        self.played += 1;
        if let Some(event) = event {
            let _ = self.sender.as_ref().map(|s| s.send(event));
        }
    }
}

/// The book's first page, then each gesture.
fn play(path: &Path, change: impl Fn(&mut AppSettings), gestures: &[Gesture]) -> (Player, App) {
    let steps: Vec<_> = gestures.iter().map(|&g| Some(g)).collect();
    play_steps(path, change, |_| {}, &steps)
}

fn play_steps(
    path: &Path,
    change: impl Fn(&mut AppSettings),
    prepare: impl Fn(&mut App),
    steps: &[Option<Gesture>],
) -> (Player, App) {
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        metrics,
    );
    app.shared.sources.fonts = fonts_folder();
    app.shared.fixed = Some(Fixed {
        time: 1_800_000_000,
        battery: Some((80, false)),
    });
    change(&mut app.shared.settings);
    let screen = OpenBook::open(path, &app.shared.sources, &app.shared.settings, &metrics)
        .unwrap_or_else(|why| panic!("{why}"));
    app.start_with(Box::new(screen));
    prepare(&mut app);
    let (sender, events) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let mut player = Player {
        sender: Some(sender),
        gestures: steps.to_vec(),
        ..Player::default()
    };
    app.run(
        &mut player,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    (player, app)
}

fn picture(player: &Player, at: usize) -> &[u8] {
    &player.after[at].0
}

fn tap(x: i32, y: i32) -> Gesture {
    Gesture::Tap { x, y }
}

fn swipe(x: i32, y: i32, dy: i32) -> Gesture {
    Gesture::Swipe { x, y, dy }
}

/// The top swipe and the middle tap, on and off.
fn panel_and_toolbar(path: &Path) {
    let (middle, top) = (tap(536, 724), swipe(500, 20, 500));
    let (on, _) = play(path, |_| {}, &[top]);
    assert_ne!(picture(&on, 1), picture(&on, 0), "no panel");
    let (off, _) = play(path, |s| s.swipe_top_panel = false, &[top]);
    assert_eq!(picture(&off, 1), picture(&off, 0), "the panel all the same");

    let (open, _) = play(path, |_| {}, &[middle]);
    let (turned, _) = play(path, |_| {}, &[tap(900, 724)]);
    assert_ne!(picture(&open, 1), picture(&turned, 1), "no toolbar");
    let no_toolbar = |s: &mut AppSettings| s.tap_toolbar = false;
    let (off, _) = play(path, no_toolbar, &[middle]);
    assert_eq!(picture(&off, 1), picture(&turned, 1), "the middle turns on");
    let (top_tap, _) = play(path, no_toolbar, &[tap(536, 60)]);
    assert_ne!(picture(&top_tap, 1), picture(&turned, 1));
    assert_ne!(picture(&top_tap, 1), picture(&top_tap, 0), "no way out");
}

/// The bottom corners, on and off.
fn corners(path: &Path) {
    let (left, right) = (tap(60, 1400), tap(1000, 1400));
    let (turned, _) = play(path, |_| {}, &[tap(900, 724)]);
    let (panel, _) = play(path, |_| {}, &[swipe(500, 20, 500)]);
    let (light, _) = play(path, |_| {}, &[left]);
    assert_eq!(picture(&light, 1), picture(&panel, 1), "not the panel");
    let (contents, _) = play(path, |_| {}, &[right]);
    let shown = picture(&contents, 1);
    assert!(shown != picture(&contents, 0) && shown != picture(&turned, 1));
    let off = |s: &mut AppSettings| {
        s.tap_bottom_left_light = false;
        s.tap_bottom_right_contents = false;
    };
    // As any tap there: the right side turns on, the left not back from the
    // first page.
    let (none, _) = play(path, off, &[left]);
    assert_eq!(picture(&none, 1), picture(&none, 0));
    let (none, _) = play(path, off, &[right]);
    assert_eq!(picture(&none, 1), picture(&turned, 1));
}

fn script(root: &Path, name: &str, body: &str) -> PathBuf {
    let path = root.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Programs that stand for the Kindle's: the levels set are written down.
fn tools(root: &Path) -> Tools {
    let set = format!("echo \"$4\" >> '{}'", root.join("levels").display());
    Tools {
        get: script(root, "get", "exit 1"),
        set: script(root, "set", &set),
        link: root.join("link"),
        backlight: root.join("brightness"),
        ..Tools::default()
    }
}

/// The swipe along the left edge: the level over the page, then gone.
fn edge_light(path: &Path, root: &Path) {
    let tools = tools(root);
    let lit = |app: &mut App| {
        app.shared.tools = Some(tools.clone());
        app.shared.light = Some(3);
    };
    let (down, up) = (swipe(20, 600, 500), swipe(20, 900, -200));
    let steps = [Some(down), Some(up), None];
    let (player, app) = play_steps(path, |_| {}, lit, &steps);
    assert_eq!(app.shared.light, Some(4), "to none and four back");
    let page = picture(&player, 0);
    let shown = &player.after[1].1;
    assert_eq!(shown.len(), 1, "{shown:?}");
    let (area, how) = shown[0];
    assert!(area.w < 200 && area.h < 200 && how == Refresh::Partial);
    assert_ne!(picture(&player, 1), page);
    assert_ne!(picture(&player, 2), picture(&player, 1), "the level");
    // After the rest the app is left to hear its clock.
    assert!(picture(&player, 4) == page, "not taken away");
    assert_eq!(player.after[4].1, [(area, Refresh::Partial)]);
    std::thread::sleep(Duration::from_millis(300));
    let levels = fs::read_to_string(root.join("levels")).unwrap();
    assert_eq!(levels.lines().last(), Some("4"), "{levels}");

    let off = |s: &mut AppSettings| s.swipe_left_edge_light = false;
    let (player, app) = play_steps(path, off, lit, &[Some(up)]);
    assert_eq!(app.shared.light, Some(3));
    assert_eq!(picture(&player, 1), picture(&player, 0));

    // A Kindle without a light: nothing is shown, set or asked.
    let dark = |app: &mut App| {
        app.shared.tools = Some(tools.clone());
        app.shared.lights = Lights::None;
    };
    let set = fs::read_to_string(root.join("levels")).unwrap();
    let (player, app) = play_steps(path, |_| {}, dark, &[Some(up)]);
    assert_eq!(app.shared.light, None);
    assert_eq!(picture(&player, 1), picture(&player, 0));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fs::read_to_string(root.join("levels")).unwrap(), set);
}

/// The light follows a finger that stays on the left edge, and the end of it
/// turns no page.
fn light_under_the_finger(path: &Path, root: &Path) {
    let tools = tools(root);
    let lit = |app: &mut App| {
        app.shared.tools = Some(tools.clone());
        app.shared.light = Some(10);
    };
    let press = Gesture::Press { x: 20, y: 900 };
    let to = |x, y| Some(Gesture::Move { x, y });
    let up = [Some(press), to(22, 850), to(24, 780), to(24, 600)];
    let (player, app) = play_steps(path, |_| {}, lit, &up);
    let page = picture(&player, 0);
    assert!(picture(&player, 2) == page, "too short to be meant");
    assert!(picture(&player, 3) != page, "not while the finger moves");
    assert!(app.shared.light.is_some_and(|l| l > 10));

    // The place where it is lifted counts, also back where it began.
    let lifted = Some(swipe(20, 900, -400));
    let back = Some(Gesture::Lift { x: 24, y: 890 });
    // To the side in the end: still no page turned.
    let aside = Some(Gesture::Side {
        x: 20,
        y: 900,
        dx: 300,
    });
    for (end, level) in [(lifted, 18), (back, 10), (aside, 12)] {
        let steps = [Some(press), to(24, 780), end, None];
        let (player, app) = play_steps(path, |s| s.swipe_pages = true, lit, &steps);
        assert_eq!(app.shared.light, Some(level), "{end:?}");
        // After the rest the level is gone again.
        assert!(player.screen == picture(&player, 0), "{end:?}");
    }

    // An arc that turns the page may begin at the edge.
    let turn = [
        Some(press),
        to(120, 860),
        Some(Gesture::Side {
            x: 20,
            y: 900,
            dx: 400,
        }),
    ];
    let (_, app) = play_steps(path, |s| s.swipe_pages = true, lit, &turn);
    assert_eq!(app.shared.light, Some(10));
}

/// Two fingers down hide the status line and show it again, on the same page.
fn status_line(path: &Path) {
    let two = Gesture::TwoDown;
    let (player, app) = play(path, |_| {}, &[two]);
    assert!(!app.shared.settings.status_line);
    let (shown, hidden) = (picture(&player, 0), picture(&player, 1));
    // Only the foot differs: the page is laid out as before.
    let foot = (1448 - 56) * 1072;
    assert!(shown[..foot] == hidden[..foot], "the page moved");
    assert!(shown[foot..] != hidden[foot..]);
    assert!(hidden[foot..].iter().all(|&p| p == WHITE));
    assert_eq!(player.after[1].1.len(), 1);

    let (player, app) = play(path, |_| {}, &[two, two]);
    assert!(app.shared.settings.status_line);
    assert!(picture(&player, 2) == picture(&player, 0));

    let off = |s: &mut AppSettings| s.two_fingers_status = false;
    let (player, app) = play(path, off, &[two]);
    assert!(app.shared.settings.status_line);
    assert!(picture(&player, 1) == picture(&player, 0));
}

/// A short slant flashes the screen; off, it is the swipe it looks like.
fn slant(path: &Path) {
    let slant = |dx, dy| Gesture::Slant {
        x: 500,
        y: 700,
        dx,
        dy,
    };
    let (player, _) = play(path, |_| {}, &[slant(150, -150)]);
    let whole = Rect::new(0, 0, 1072, 1448);
    assert_eq!(player.after[1].1, [(whole, Refresh::Full)]);
    assert!(picture(&player, 1) == picture(&player, 0), "it turned");

    // With the toolbar over the page it is no refresh.
    let (player, _) = play(path, |_| {}, &[tap(536, 724), slant(150, -150)]);
    assert!(
        player.after[2]
            .1
            .iter()
            .all(|&(_, how)| how != Refresh::Full)
    );

    // Off: to the side it turns the page only if swipes do.
    let off = |s: &mut AppSettings| {
        s.slant_swipe_refresh = false;
        s.swipe_pages = true;
    };
    let (player, _) = play(path, off, &[slant(-200, 160)]);
    assert!(picture(&player, 1) != picture(&player, 0));
    assert_eq!(player.after[1].1, [(whole, Refresh::Page)]);
    let (player, _) = play(path, off, &[slant(150, -150)]);
    assert!(player.after[1].1.is_empty());
}

/// Before the level is known the swipes are kept, and taken when it comes.
fn first_light_swipe(path: &Path, root: &Path) {
    let up = swipe(20, 900, -200);
    let run = |name: &str, steps: &[Option<Gesture>]| {
        let folder = root.join(name);
        fs::create_dir_all(&folder).unwrap();
        let mut tools = tools(&folder);
        // A Kindle that takes a moment to say that the light is at 3.
        tools.get = script(&folder, "slow", "sleep 1; echo 3");
        let dark = |app: &mut App| app.shared.tools = Some(tools.clone());
        let (player, app) = play_steps(path, |_| {}, dark, steps);
        // The level is set once the line's own question has been answered.
        let set = || fs::read_to_string(folder.join("levels")).unwrap_or_default();
        let waited = Instant::now();
        while set().is_empty() && waited.elapsed() < REST {
            std::thread::sleep(Duration::from_millis(50));
        }
        (player, app.shared.light, set())
    };
    let (player, light, levels) = run("kept", &[Some(up), Some(up), None, None]);
    assert_eq!((light, levels.as_str()), (Some(11), "11\n"));
    let page = picture(&player, 0);
    assert!(picture(&player, 1) == page, "a level not yet known");
    assert!(
        (player.after.iter()).any(|(shown, _)| shown != page),
        "the box never showed"
    );

    // A turned page, and another screen, drop them.
    let turn = [Some(up), Some(tap(900, 724)), None, None];
    let (_, light, levels) = run("turned", &turn);
    assert_eq!((light, levels.as_str()), (Some(3), ""));
    let panel = [Some(up), Some(swipe(500, 20, 500)), None, None];
    let (_, light, levels) = run("covered", &panel);
    assert_eq!((light, levels.as_str()), (Some(3), ""));
}

#[test]
fn every_gesture_over_a_book() {
    let root = std::env::temp_dir().join(format!("kashkol-gestures-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("made-up.epub");
    fs::write(&path, book()).unwrap();
    panel_and_toolbar(&path);
    corners(&path);
    edge_light(&path, &root);
    light_under_the_finger(&path, &root);
    first_light_swipe(&path, &root);
    status_line(&path);
    slant(&path);
    fs::remove_dir_all(&root).unwrap();
}
