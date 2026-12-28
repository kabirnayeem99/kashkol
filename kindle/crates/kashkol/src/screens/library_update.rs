//! What the settings' Library page does: looking through the books folder
//! again, in the background, with its progress shown.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ui::data::{Key, Value};

use crate::catalogue::Control;
use crate::library::LibraryScanned;
use crate::screens::Context;
use crate::view::books_count;

/// Time to show how far the check is.
pub(super) struct Tick;

/// How often: each time is a refresh of the panel.
const TICK: Duration = Duration::from_secs(1);

/// A check asked for on this page.
struct Running {
    rebuild: bool,
    control: Arc<Control>,
    /// The ticks stop when this goes.
    _alive: Arc<()>,
}

#[derive(Default)]
pub(super) struct LibraryUpdate {
    running: Option<Running>,
    /// What the last one came to.
    note: String,
}

impl LibraryUpdate {
    pub(super) fn running(&self) -> bool {
        self.running.is_some()
    }

    pub(super) fn get(&self, key: Key) -> Value<'_> {
        let running = self.running.as_ref();
        let count =
            |of: fn(&Control) -> usize| Value::Int(running.map_or(0, |r| of(&r.control)) as i64);
        match key {
            Key::Scanning => Value::Int(running.map_or(0, |r| if r.rebuild { 2 } else { 1 })),
            Key::ScanDone => count(|c| c.done.load(std::sync::atomic::Ordering::Relaxed)),
            Key::ScanTotal => count(|c| c.total.load(std::sync::atomic::Ordering::Relaxed)),
            Key::LibraryNote => Value::Text(&self.note),
            _ => Value::None,
        }
    }

    /// Starts a check now, in place of any that runs. A rebuild reads every
    /// book again and makes every cover anew; nothing about reading is
    /// touched.
    pub(super) fn start(&mut self, rebuild: bool, context: &mut Context) {
        context.covers.library.cancel();
        if rebuild {
            context.covers.clear_cache();
        }
        context.covers.library.check(rebuild);
        let post = context.shared.post.clone();
        context
            .covers
            .library
            .start(move || post.send(LibraryScanned));
        let Some(control) = context.covers.library.control() else {
            return;
        };
        let alive = Arc::new(());
        let (watch, post) = (Arc::downgrade(&alive), context.shared.post.clone());
        thread::spawn(move || {
            while watch.upgrade().is_some() {
                thread::sleep(TICK);
                if watch.upgrade().is_some() {
                    post.send(Tick);
                }
            }
        });
        self.note.clear();
        self.running = Some(Running {
            rebuild,
            control,
            _alive: alive,
        });
    }

    /// Stops it and keeps the list as it was.
    pub(super) fn cancel(&mut self, context: &mut Context) {
        if self.running.take().is_some() {
            context.covers.library.cancel();
        }
    }

    /// Notes that the check has ended; true if it just did.
    pub(super) fn ended(&mut self, context: &mut Context) -> bool {
        if self.running.is_none() {
            return false;
        }
        // The library screen, which is below, may not have taken it.
        context.covers.take_check();
        if context.covers.library.control().is_some() {
            return false;
        }
        self.running = None;
        let library = &context.covers.library;
        self.note = if library.unavailable {
            "The books folder cannot be read.".into()
        } else {
            books_count(library.catalogue.books.len())
        };
        true
    }
}
