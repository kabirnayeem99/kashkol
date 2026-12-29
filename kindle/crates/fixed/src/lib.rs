//! Books of fixed pages (PDF): a book is opened, its pages are drawn on a
//! thread of its own, and the last request is the one that counts.

pub mod view;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

pub use kashkol_mupdf::doc::{ContentsEntry, Doc, Failure, Stop};
// Linked for FreeType.
use kashkol_engine as _;
use view::Area;

/// The step that means the last one of a page.
pub const LAST: u32 = u32::MAX;
/// The width of the drawing that margins are found on.
const THUMBNAIL: f32 = 300.0;
/// Pages whose printed part is remembered.
const REMEMBERED: usize = 2000;

/// What is wanted on the screen: a step of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screenful {
    pub page: u32,
    pub step: u32,
}

/// How pages are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageFit {
    /// The page's width in steps instead of the whole page.
    pub by_width: bool,
    /// White margins are cut off.
    pub trim: bool,
}

/// A drawn screenful.
#[derive(Debug)]
pub struct Drawn {
    /// As asked for.
    pub asked: Screenful,
    pub options: PageFit,
    /// The step drawn and how many the page has.
    pub step: u32,
    pub steps: u32,
    /// Greys, or why the page cannot be shown.
    pub pixels: Result<Vec<u8>, Failure>,
    /// Mostly greys, as a photograph is.
    pub picture: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Job {
    screenful: Screenful,
    options: PageFit,
    /// Somebody waits for it.
    shown: bool,
}

#[derive(Default)]
struct State {
    next: Option<Job>,
    running: Option<Job>,
    done: Vec<Drawn>,
    /// The running job was told to stop.
    stopped: bool,
    quit: bool,
}

struct Shared {
    state: Mutex<State>,
    /// A job came.
    work: Condvar,
    /// A drawing came.
    drawn: Condvar,
    stop: Stop,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        // What a thread that stopped left is still usable.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Run on a finished screenful of greys, `width` wide.
pub type Finish = fn(&mut [u8], usize);

/// An open book and its drawing thread.
pub struct Viewer {
    shared: Arc<Shared>,
    pages: u32,
    contents: Vec<ContentsEntry>,
    thread: Option<thread::JoinHandle<()>>,
}

struct Painter {
    doc: Doc,
    width: u32,
    height: u32,
    /// The paper left around a page whose white margins were cut.
    margin: u32,
    printed: HashMap<u32, Area>,
    finish: Finish,
}

impl Painter {
    /// What of the page is shown.
    fn part(&mut self, page: u32, whole: Area, trim: bool, stop: &Stop) -> Result<Area, Failure> {
        if !trim {
            return Ok(whole);
        }
        if let Some(&part) = self.printed.get(&page) {
            return Ok(part);
        }
        let longest = whole.width().max(whole.height() / 2.0).max(1.0);
        let scale = THUMBNAIL / longest;
        /// The widest and highest a thumbnail is drawn.
        const MAX_SIDE: u32 = 4000;
        let side = |v: f32| ((v * scale).round() as u32).clamp(1, MAX_SIDE);
        let (w, h) = (side(whole.width()), side(whole.height()));
        let mut small = vec![0; w as usize * h as usize];
        let from = (whole.left, whole.top);
        self.doc.draw(page, scale, from, &mut small, w, h, stop)?;
        let part = view::printed(whole, &small, w as usize, h as usize);
        if self.printed.len() >= REMEMBERED {
            self.printed.clear();
        }
        self.printed.insert(page, part);
        Ok(part)
    }

    /// The step drawn, the number of steps, and the greys.
    fn paint(&mut self, job: Job, stop: &Stop) -> (u32, u32, Result<Vec<u8>, Failure>) {
        let Screenful { page, step } = job.screenful;
        let found = self.doc.bounds(page, stop).and_then(|whole| {
            let whole = Area::from(whole);
            Ok((whole, self.part(page, whole, job.options.trim, stop)?))
        });
        let (whole, part) = match found {
            Ok(found) => found,
            Err(e) => return (0, 1, Err(e)),
        };
        // Only beside an edge that was cut: what reaches the page's own edge
        // stays against the screen's.
        let [left, top, right, bottom] = [
            part.left > whole.left,
            part.top > whole.top,
            part.right < whole.right,
            part.bottom < whole.bottom,
        ]
        .map(|cut| if cut { self.margin } else { 0 });
        let width = self.width.saturating_sub(left + right).max(1);
        let height = self.height.saturating_sub(top + bottom).max(1);
        let views = view::views(part, width, height, job.options.by_width);
        let steps = views.len() as u32;
        let step = step.min(steps.saturating_sub(1));
        let Some(view) = views.get(step as usize) else {
            return (0, 1, Err(Failure::Damaged));
        };
        let mut inner = vec![u8::MAX; width as usize * height as usize];
        let drawn = self
            .doc
            .draw(page, view.scale, view.from, &mut inner, width, height, stop);
        let pixels = drawn.map(|()| {
            if (width, height) == (self.width, self.height) {
                return inner;
            }
            let across = self.width as usize;
            let mut pixels = vec![u8::MAX; across * self.height as usize];
            let rows = pixels.chunks_exact_mut(across).skip(top as usize);
            for (row, drawn) in rows.zip(inner.chunks_exact(width as usize)) {
                row[left as usize..][..drawn.len()].copy_from_slice(drawn);
            }
            pixels
        });
        (step, steps, pixels)
    }

    fn run(mut self, shared: &Shared, notify: &dyn Fn()) {
        loop {
            let job = {
                let mut state = shared.state();
                loop {
                    if state.quit {
                        return;
                    }
                    if let Some(job) = state.next.take() {
                        state.running = Some(job);
                        state.stopped = false;
                        shared.stop.set(false);
                        break job;
                    }
                    state = shared
                        .work
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            };
            let (step, steps, mut pixels) = self.paint(job, &shared.stop);
            let picture = pixels.as_ref().is_ok_and(|p| view::greys(p));
            if picture && let Ok(pixels) = &mut pixels {
                (self.finish)(pixels, self.width as usize);
            }
            let mut state = shared.state();
            state.running = None;
            if pixels.as_ref().err() == Some(&Failure::Stopped) {
                continue;
            }
            state.done.push(Drawn {
                asked: job.screenful,
                options: job.options,
                step,
                steps,
                pixels,
                picture,
            });
            // Nobody has room for more than these.
            const MAX_DRAWN: usize = 3;
            if state.done.len() > MAX_DRAWN {
                state.done.remove(0);
            }
            drop(state);
            shared.drawn.notify_all();
            notify();
        }
    }
}

impl Viewer {
    /// Opens the book, to be drawn on a screen of `width` x `height`, with
    /// `margin` pixels of paper beside each cut edge. `notify`
    /// is called from the drawing thread when a screenful is done.
    pub fn open(
        path: &Path,
        (width, height): (u32, u32),
        margin: u32,
        finish: Finish,
        notify: impl Fn() + Send + 'static,
    ) -> Result<Viewer, Failure> {
        /// A margin takes at most one part in this many of a side.
        const MARGIN_DIVISOR: u32 = 4;
        const STACK_BYTES: usize = 8 << 20;
        let mut doc = Doc::open(path)?;
        let pages = doc.pages();
        let contents = doc.contents();
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            work: Condvar::new(),
            drawn: Condvar::new(),
            stop: Stop::new(),
        });
        let painter = Painter {
            doc,
            width,
            height,
            margin: margin
                .min(width / MARGIN_DIVISOR)
                .min(height / MARGIN_DIVISOR),
            printed: HashMap::new(),
            finish,
        };
        let theirs = shared.clone();
        let thread = thread::Builder::new()
            .name("pages".into())
            .stack_size(STACK_BYTES)
            .spawn(move || painter.run(&theirs, &notify))
            .map_err(|_| Failure::TooLarge)?;
        Ok(Viewer {
            shared,
            pages,
            contents,
            thread: Some(thread),
        })
    }

    pub fn pages(&self) -> u32 {
        self.pages
    }

    pub fn contents(&self) -> &[ContentsEntry] {
        &self.contents
    }

    fn ask(&self, job: Job) {
        let mut state = self.shared.state();
        let same = |j: &Job| j.screenful == job.screenful && j.options == job.options;
        if !state.stopped && state.running.as_ref().is_some_and(same) {
            // It is on its way; what waited is not wanted now.
            if job.shown {
                state.next = None;
                state.running = Some(job);
            }
            return;
        }
        if job.shown {
            // What is being drawn is no longer wanted.
            state.stopped = true;
            self.shared.stop.set(true);
        } else if state.next.is_some_and(|j| j.shown) {
            return;
        }
        state.next = Some(job);
        self.shared.work.notify_one();
    }

    /// Asks for a screenful that somebody waits for. Any other is stopped.
    pub fn show(&self, screenful: Screenful, options: PageFit) {
        self.ask(Job {
            screenful,
            options,
            shown: true,
        });
    }

    /// Asks for one to have ready, when there is nothing else to draw.
    pub fn prepare(&self, screenful: Screenful, options: PageFit) {
        self.ask(Job {
            screenful,
            options,
            shown: false,
        });
    }

    /// The reader is at something else: what is only being prepared stops.
    pub fn stop_preparing(&self) {
        let mut state = self.shared.state();
        if state.running.is_some_and(|j| !j.shown) {
            state.stopped = true;
            self.shared.stop.set(true);
        }
        if state.next.is_some_and(|j| !j.shown) {
            state.next = None;
        }
    }

    /// What has been drawn since this was last asked.
    pub fn take(&self) -> Vec<Drawn> {
        std::mem::take(&mut self.shared.state().done)
    }

    /// As [`Viewer::take`], waiting until `screenful` is among them.
    pub fn wait(&self, screenful: Screenful, time: Duration) -> Vec<Drawn> {
        let end = Instant::now() + time;
        let mut state = self.shared.state();
        while !state.done.iter().any(|d| d.asked == screenful) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            state = self
                .shared
                .drawn
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        std::mem::take(&mut state.done)
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        {
            let mut state = self.shared.state();
            state.quit = true;
            state.next = None;
        }
        self.shared.stop.set(true);
        self.shared.work.notify_one();
        // Everything of the book is freed when this returns.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
