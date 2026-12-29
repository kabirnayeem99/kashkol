//! What is shown while the list of books is read.

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use kashkol::app::{App, Ended, Limits};
use kashkol::canvas::{Canvas, Rect};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::loading::Loading;
use kashkol::screens::exit_area;

use crate::books::*;

/// What was put on the screen: whole screens, or a part.
#[derive(Default)]
struct Shown(Vec<&'static str>);

impl Device for Shown {
    fn show(&mut self, _: &Canvas, refresh: Refresh) -> io::Result<()> {
        self.0.push(match refresh {
            Refresh::Partial => "partial",
            Refresh::Page => "page",
            Refresh::Full => "full",
            Refresh::Fast => "fast",
        });
        Ok(())
    }

    fn show_area(&mut self, _: &Canvas, area: Rect, _: Refresh) -> io::Result<()> {
        assert!(area.h < 200, "only the count's line is refreshed");
        self.0.push("line");
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

/// An app still waiting for its list, and what delivers it.
fn waiting(folder: &BooksFolder) -> (App, mpsc::Sender<CoverCache>, Arc<AtomicUsize>) {
    let mut app = folder.app(ScreenShape::PW4);
    app.covers = CoverCache::empty();
    let (deliver, done) = mpsc::channel();
    let found = Arc::new(AtomicUsize::new(0));
    app.wait_for_books(Loading::new(done, found.clone()));
    (app, deliver, found)
}

fn pause(milliseconds: u64) {
    std::thread::sleep(Duration::from_millis(milliseconds));
}

#[test]
fn a_slow_list_is_announced_and_counted() {
    let folder = BooksFolder::new("slow");
    folder.made_up();
    let (mut app, deliver, found) = waiting(&folder);
    let (sender, receiver) = mpsc::channel();
    let covers = CoverCache::open(&folder.0.join("books"), None);
    let player = std::thread::spawn(move || {
        pause(800);
        found.store(3, Ordering::Relaxed);
        // Two counts within a second of the last change: one update.
        pause(400);
        found.store(4, Ordering::Relaxed);
        pause(1500);
        // Nothing new: nothing is refreshed.
        pause(1200);
        deliver.send(covers).unwrap();
        sender.send(Event::Listed).unwrap();
        pause(500);
        sender.send(Event::Quit).unwrap();
    });
    let mut device = Shown::default();
    let ended = app
        .run(
            &mut device,
            &receiver,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
    player.join().unwrap();
    assert_eq!(ended, Ended::Quit);
    assert_eq!(app.covers.books.len(), 6);
    // The words, the count once, the books, their covers.
    assert_eq!(device.0, ["partial", "line", "full", "partial"]);
}

#[test]
fn exit_and_sleep_work_while_the_list_is_read() {
    let folder = BooksFolder::new("leave");
    let (mut app, _deliver, _) = waiting(&folder);
    let (sender, receiver) = mpsc::channel();
    let (x, y) = centre(exit_area(&ScreenMetrics::compute(ScreenShape::PW4)));
    let player = std::thread::spawn(move || {
        // Before anything is shown, a touch is nobody's.
        sender.send(Event::Touch(Gesture::Tap { x, y })).unwrap();
        pause(800);
        sender.send(Event::Sleep).unwrap();
        pause(1300);
        sender.send(Event::Wake).unwrap();
        pause(300);
        sender.send(Event::Touch(Gesture::Tap { x, y })).unwrap();
        pause(2000);
    });
    let mut device = Shown::default();
    let ended = app
        .run(
            &mut device,
            &receiver,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
    player.join().unwrap();
    assert_eq!(ended, Ended::Exit);
    // Shown, the sleep picture, nothing while asleep, shown again on waking.
    assert_eq!(device.0, ["partial", "full", "full"]);
}
