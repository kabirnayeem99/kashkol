//! The frame with made-up screens: a hold while the finger is down, and a
//! screen over another, which is put back as it was.

mod common;

use std::io;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use common::fonts_folder;
use kashkol::app::{App, Limits};
use kashkol::canvas::{BLACK, Canvas, Rect};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::{Context, Screen, ScreenRequest, TestPageFacts};
use kashkol::text::Fonts;

type Calls = Arc<Mutex<Vec<String>>>;

const PANEL: Rect = Rect::new(0, 0, 1072, 300);

struct Base(Calls);

impl Screen for Base {
    fn draw(&mut self, canvas: &mut Canvas, _: &mut Context) {
        self.0.lock().unwrap().push("base drawn".into());
        canvas.fill(Rect::new(100, 100, 50, 50), BLACK);
    }

    fn swipe_sideways(&mut self, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Push(Box::new(Blank))
    }

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        self.0.lock().unwrap().push("base tapped".into());
        ScreenRequest::Nothing
    }

    fn hold(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        self.0.lock().unwrap().push("held".into());
        ScreenRequest::Push(Box::new(Panel(self.0.clone())))
    }
}

struct Panel(Calls);

impl Screen for Panel {
    fn draw(&mut self, canvas: &mut Canvas, _: &mut Context) {
        canvas.fill(PANEL, BLACK);
    }

    fn area(&self, _: &ScreenMetrics) -> Option<Rect> {
        Some(PANEL)
    }

    fn lift(&mut self, x: i32, y: i32, _: &mut Context) -> ScreenRequest {
        self.0.lock().unwrap().push(format!("lifted at {x} {y}"));
        ScreenRequest::Nothing
    }

    // Closed by the frame for a tap outside.
    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }
}

/// A screen over the page that fails to draw.
struct Blank;

impl Screen for Blank {
    fn draw(&mut self, _: &mut Canvas, _: &mut Context) {}

    fn area(&self, _: &ScreenMetrics) -> Option<Rect> {
        Some(PANEL)
    }

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }
}

/// A screen that changes in as many places as it was tapped from the left.
struct Scattered(i32);

impl Screen for Scattered {
    fn draw(&mut self, _: &mut Canvas, _: &mut Context) {}

    fn update(&mut self, canvas: &mut Canvas, _: &mut Context) -> Vec<Rect> {
        let part = |i| Rect::new(100 * i, 200 * i, 50, 50);
        (0..self.0)
            .map(|i| {
                canvas.fill(part(i), BLACK);
                part(i)
            })
            .collect()
    }

    fn tap(&mut self, x: i32, _: i32, _: &mut Context) -> ScreenRequest {
        self.0 = x;
        ScreenRequest::Update(Refresh::Partial)
    }
}

#[test]
fn many_changed_parts_are_shown_as_one() {
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    );
    app.start_with(Box::new(Scattered(0)));
    let (sender, events) = mpsc::channel();
    for x in [2, 6] {
        sender
            .send(Event::Touch(Gesture::Tap { x, y: 700 }))
            .unwrap();
    }
    sender.send(Event::Quit).unwrap();
    let mut device = Shown::default();
    app.run(
        &mut device,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();

    // Both taps were waiting: one change of the panel holds all of both.
    assert_eq!(
        device.parts.iter().map(|p| p.0).collect::<Vec<_>>(),
        [Rect::new(0, 0, 550, 1050)]
    );
}

/// A screen with Urdu on it until it is touched, and work left to do. When that
/// is done it is touched.
struct Urdu {
    left: u32,
    done: mpsc::Sender<Event>,
}

impl Screen for Urdu {
    fn draw(&mut self, _: &mut Canvas, context: &mut Context) {
        let style = context.style(40);
        context.fonts.single("دریا", style);
    }

    fn update(&mut self, _: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        assert!(context.fonts.urdu_loaded(), "lost by the work");
        Vec::new()
    }

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Update(Refresh::Partial)
    }

    fn has_idle_work(&self) -> bool {
        self.left > 0
    }

    fn do_idle_work(&mut self, _: &mut Canvas, _: &mut Context) -> Vec<Rect> {
        self.left -= 1;
        if self.left == 0 {
            let touch = Event::Touch(Gesture::Tap { x: 500, y: 700 });
            self.done.send(touch).unwrap();
            self.done.send(Event::Quit).unwrap();
        }
        Vec::new()
    }
}

#[test]
fn the_urdu_font_goes_with_the_urdu_also_after_deferred_work() {
    let fonts = Fonts::open(&fonts_folder()).unwrap();
    if !fonts.folder().join("MutalaNastaliq-Regular.ttf").exists() {
        eprintln!("SKIPPED: no MutalaNastaliq-Regular.ttf in the font folder");
        return;
    }
    let mut app = App::new(
        fonts,
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    );
    let (done, events) = mpsc::channel();
    app.start_with(Box::new(Urdu { left: 3, done }));
    app.run(
        &mut Shown::default(),
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    assert!(!app.fonts.urdu_loaded());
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

#[test]
fn a_hold_opens_a_panel_and_a_tap_outside_it_puts_the_page_back() {
    let calls = Calls::default();
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        ScreenMetrics::compute(ScreenShape::PW4),
    );
    app.start_with(Box::new(Base(calls.clone())));
    let (sender, events) = mpsc::channel();
    let player = std::thread::spawn(move || {
        let pause = |ms| std::thread::sleep(Duration::from_millis(ms));
        let send = |g| sender.send(Event::Touch(g)).unwrap();
        pause(100);
        send(Gesture::Press { x: 500, y: 700 });
        // Long enough for the app to call it a hold.
        pause(900);
        send(Gesture::Lift { x: 510, y: 710 });
        pause(100);
        // Outside the panel: it closes, and the page does not get the tap.
        send(Gesture::Tap { x: 500, y: 900 });
        pause(100);
        // A short press is no hold.
        send(Gesture::Press { x: 500, y: 700 });
        send(Gesture::Tap { x: 500, y: 700 });
        pause(900);
        // A screen that draws nothing does not stay to take the next tap.
        send(Gesture::Side {
            x: 500,
            y: 700,
            dx: -500,
        });
        pause(100);
        send(Gesture::Tap { x: 100, y: 100 });
        pause(100);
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

    assert_eq!(
        *calls.lock().unwrap(),
        [
            "base drawn",
            "held",
            "lifted at 510 710",
            "base tapped",
            "base tapped"
        ]
    );
    assert_eq!(device.whole.len(), 1, "the page was drawn once");
    assert_eq!(
        device.parts.iter().map(|p| p.0).collect::<Vec<_>>(),
        [PANEL, PANEL]
    );
    assert_ne!(device.parts[0].1, device.whole[0]);
    assert_eq!(device.parts[1].1, device.whole[0]);
}
