//! The work behind the opening screen, on threads of its own: opening the
//! book, looking for its cover and ticking while it lasts.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use kashkol_engine::{Opening as Watch, Stage};
use reading_data::AppSettings;

use crate::cover_cache::CoverJob;
use crate::device::events::Post;
use crate::layout::ScreenMetrics;
use crate::screens::Sources;
use crate::screens::reading::OpenBook;

/// Laying a book out goes deep, and a new thread's stack is small.
const STACK: usize = 8 << 20;
/// The ticking thread only sleeps and posts.
const TICKING_STACK: usize = 64 << 10;
/// The screen changes no more often than this.
const TICK: Duration = Duration::from_secs(1);
/// Where the engine's stages end on the whole way, in percent.
const READ: u32 = 40;
const LAID_OUT: u32 = 95;
const WHOLE: u32 = 100;

pub(crate) type Result = std::result::Result<Box<OpenBook>, &'static str>;

/// Posted when the book is open, or could not be.
pub(crate) struct Done;
/// Posted every [`TICK`] while the screen is up and the book is not open.
pub(crate) struct Tick;
/// Posted when the book has been looked into for its cover.
pub(crate) struct Looked(pub(crate) PathBuf, pub(crate) Option<Vec<u8>>);

/// What is left to follow of a book being opened.
pub(crate) struct Job {
    pub(crate) result: Receiver<Result>,
    pub(crate) watch: Watch,
    /// Closed when the opening thread ends. Taken by the thread that ticks.
    working: Option<Receiver<()>>,
    /// Shared with the opening thread for as long as it runs.
    running: Arc<()>,
}

/// Opens the book at `path` on another thread, which posts [`Done`].
pub(crate) fn start(
    path: PathBuf,
    sources: Sources,
    settings: AppSettings,
    metrics: ScreenMetrics,
    post: Post,
) -> Job {
    let (sender, result) = mpsc::sync_channel(1);
    let (alive, working) = mpsc::channel::<()>();
    let watch = Watch::new();
    let followed = watch.clone();
    let running = Arc::new(());
    let held = running.clone();
    let spawned = std::thread::Builder::new()
        .name("open".into())
        .stack_size(STACK)
        .spawn(move || {
            let opened = OpenBook::open_watched(&path, &sources, &settings, &metrics, &followed)
                .map(Box::new);
            // Nobody takes it after Back.
            if sender.send(opened).is_ok() {
                post.send(Done);
            }
            drop((alive, held));
        });
    // Without a thread the channel is closed, which `wait` reports.
    drop(spawned);
    Job {
        result,
        watch,
        working: Some(working),
        running,
    }
}

impl Job {
    /// The book, if it is open within `time`.
    pub(crate) fn wait(&self, time: Duration) -> Option<Result> {
        match self.result.recv_timeout(time) {
            Ok(result) => Some(result),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Err(NOT_STARTED)),
        }
    }

    pub(crate) fn is_running(&self) -> bool {
        Arc::strong_count(&self.running) > 1
    }

    /// Posts [`Tick`] once a second until the book is open.
    pub(crate) fn tick(&mut self, post: Post) {
        let Some(working) = self.working.take() else {
            return;
        };
        let ticking = std::thread::Builder::new()
            .stack_size(TICKING_STACK)
            .spawn(move || {
                while working.recv_timeout(TICK) == Err(RecvTimeoutError::Timeout) {
                    post.send(Tick);
                }
            });
        // Without it the screen only stays as it is.
        drop(ticking);
    }
}

const NOT_STARTED: &str = "Kashkol could not open this book. Try again.";

/// Reads a cover on another thread, which posts [`Looked`]; not if `gone` is
/// set by then.
pub(crate) fn look_for_cover(path: PathBuf, job: CoverJob, gone: Arc<AtomicBool>, post: Post) {
    let looking = std::thread::Builder::new()
        .name("cover".into())
        .spawn(move || {
            if !gone.load(Ordering::Relaxed) {
                post.send(Looked(path, job.run()));
            }
        });
    // Without a thread the screen stays with the title.
    drop(looking);
}

/// How far the whole opening is, from the engine's stage and its percent.
pub(crate) fn overall(stage: Stage, percent: u8) -> u32 {
    let percent = u32::from(percent).min(WHOLE);
    let part = |from: u32, to: u32| from + percent * (to - from) / WHOLE;
    match stage {
        Stage::Waiting => 0,
        Stage::Reading => part(0, READ),
        Stage::Layout => part(READ, LAID_OUT),
        Stage::Saving => part(LAID_OUT, WHOLE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_never_goes_back() {
        let mut last = 0;
        for stage in [Stage::Waiting, Stage::Reading, Stage::Layout, Stage::Saving] {
            for percent in 0..=100 {
                let now = overall(stage, percent);
                assert!(now >= last && now <= 100, "{stage:?} {percent}");
                last = now;
            }
        }
        assert_eq!(last, 100);
    }
}
