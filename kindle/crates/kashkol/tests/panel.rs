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
use kashkol::app::{App, Device, Event, Limits};
use kashkol::canvas::{BLACK, Canvas, Rect};
use kashkol::layout::{Key, Layout};
use kashkol::library::Library;
use kashkol::log::Log;
use kashkol::screens::{Context, Outcome, Post, Refresh, Screen, Stats, panel};
use kashkol::text::Fonts;
use kashkol::touch::Gesture;

struct Page;

impl Screen for Page {
    fn draw(&mut self, canvas: &mut Canvas, _: &mut Context) {
        canvas.fill(Rect::new(100, 1200, 50, 50), BLACK);
    }

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> Outcome {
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

    fn show_area(&mut self, canvas: &Canvas, area: Rect, _: Refresh) -> io::Result<()> {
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
        Library::empty(),
        Stats::default(),
        Log::default(),
        Layout::compute(Key::PW4),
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

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> Outcome {
        Outcome::Nothing
    }

    fn event(&mut self, event: &dyn std::any::Any, _: &mut Context) -> Outcome {
        if event.is::<u8>() {
            Outcome::Replace(Box::new(Page))
        } else {
            Outcome::Nothing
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
fn a_hung_kindle_program_delays_nothing() {
    let root = std::env::temp_dir().join(format!("kashkol-panel-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let hangs = script(&root, "hangs", "exec sleep 30");
    let tools = panel::Tools {
        get: hangs.clone(),
        set: hangs,
    };
    let app = &mut app();
    let mut context = Context {
        fonts: &mut app.fonts,
        library: &mut app.library,
        stats: &app.stats,
        layout: app.layout,
        shared: &mut app.shared,
        book: None,
    };
    context.shared.sources.fonts = fonts_folder();
    let started = Instant::now();
    for _ in 0..200 {
        let mut screen = panel::open_with(&mut context, tools.clone());
        screen.draw(&mut app.canvas, &mut context);
    }
    let took = started.elapsed();
    assert!(took < Duration::from_secs(20), "{took:?}");
    fs::remove_dir_all(&root).unwrap();
}
