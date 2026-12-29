//! A book being opened on another thread, so that sleeping, leaving and going
//! back work meanwhile. This screen is shown only when that takes long: the
//! book's cover, what the engine is doing, and how far it has got.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use kashkol_engine::{Opening as Watch, Stage};
use reading_data::AppSettings;

use crate::canvas::{BLACK, Canvas, DARK, LIGHT, Rect, WHITE};
use crate::cover_cache::CachedCover;
use crate::decorations;
use crate::idle;
use crate::layout::ScreenMetrics;
use crate::screens::busy::Busy;
use crate::screens::reading::OpenBook;
use crate::screens::{
    Context, Post, Refresh, Screen, ScreenRequest, Sources, back_area, button_node, components,
    exit_area, top_bar,
};
use crate::text::Placing;

/// Quicker than this, the page comes without an opening screen.
pub const UNNOTICED: Duration = Duration::from_millis(300);
/// The screen changes no more often than this.
const TICK: Duration = Duration::from_secs(1);
/// After this many ticks a second line says so.
const SLOW: u32 = 10;
/// Laying a book out goes deep, and a new thread's stack is small.
const STACK: usize = 8 << 20;

type Result = std::result::Result<Box<OpenBook>, &'static str>;

/// Posted when the book is open, or could not be.
struct Done;
/// Posted every [`TICK`] while the screen is up and the book is not open.
struct Tick;

/// Posted when the book has been looked into for its cover.
struct Looked(PathBuf, Option<Vec<u8>>);

/// A cover as the library keeps it: grey pixels, `width` in a row.
pub struct Cover {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
    /// The title is on it, as on a pattern cover.
    pub titled: bool,
}

pub struct Opening {
    title: String,
    result: Receiver<Result>,
    watch: Watch,
    cover: Option<Cover>,
    /// The book whose cover is looked for, and its authors.
    wanted: (PathBuf, String),
    /// The opening screen is gone: a cover not yet read need not be.
    gone: Arc<AtomicBool>,
    ticks: u32,
    /// Closed when the opening thread ends. Taken by the thread that ticks.
    working: Option<Receiver<()>>,
    /// What the screen last said: stage and percent of the bar.
    shown: (Stage, u32),
    /// Shared with the opening thread for as long as it runs.
    running: Arc<()>,
}

/// Starts opening the book. What comes of it is taken with [`Opening::wait`] or
/// arrives as an event. If the screen is dropped first, the opening is
/// cancelled and the book's saved place stays as it was.
pub fn start(
    path: PathBuf,
    title: String,
    sources: Sources,
    settings: AppSettings,
    metrics: ScreenMetrics,
    post: Post,
) -> Opening {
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
    Opening {
        title,
        result,
        watch,
        cover: None,
        wanted: Default::default(),
        gone: Arc::default(),
        ticks: 0,
        working: Some(working),
        shown: (Stage::Waiting, 0),
        running,
    }
}

const NOT_STARTED: &str = "Kashkol could not open this book. Try again.";

/// How far the whole opening is, from the engine's stage and its percent.
fn overall(stage: Stage, percent: u8) -> u32 {
    let percent = u32::from(percent.min(100));
    match stage {
        Stage::Waiting => 0,
        Stage::Reading => percent * 40 / 100,
        Stage::Layout => 40 + percent * 55 / 100,
        Stage::Saving => 95 + percent * 5 / 100,
    }
}

impl Opening {
    /// The book, if it is open within `time`.
    pub fn wait(&self, time: Duration) -> Option<Result> {
        match self.result.recv_timeout(time) {
            Ok(result) => Some(result),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => Some(Err(NOT_STARTED)),
        }
    }

    /// Puts the book's cover on the screen: at once if one is kept, else
    /// when it has been read on another thread and posted. A pattern stands
    /// in only for a book that has none.
    pub fn find_cover(&mut self, path: &Path, authors: String, context: &mut Context) {
        self.wanted = (path.to_owned(), authors);
        let size = Self::cover_size(&context.metrics);
        match context.covers.cached_cover(path, &context.metrics, size) {
            CachedCover::Cover(pixels) => self.put_cover(Some(pixels), context),
            CachedCover::NoCover => self.put_cover(None, context),
            CachedCover::Unknown => {
                let job = context.covers.cover_job(path, size);
                let post = context.shared.post.clone();
                let (path, gone) = (path.to_owned(), self.gone.clone());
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
        }
    }

    fn cover_size(metrics: &ScreenMetrics) -> (usize, usize) {
        let (width, height) = metrics.grid_cover();
        (width as usize, height as usize)
    }

    /// The book's cover, or a pattern for a book without one.
    fn put_cover(&mut self, pixels: Option<Vec<u8>>, context: &mut Context) {
        let metrics = context.metrics;
        let size = Self::cover_size(&metrics);
        let titled = pixels.is_none();
        let pixels = pixels.unwrap_or_else(|| {
            decorations::title_cover(
                context.shared.sources.cache.as_deref(),
                context.fonts,
                &self.title,
                &self.wanted.1,
                size,
            )
        });
        let cover = Cover {
            width: size.0 as i32,
            height: size.1 as i32,
            pixels,
            titled,
        };
        self.show_cover(cover, context.shared.settings.night_mode);
    }

    /// Shown in the middle of the screen, as it is also in night mode.
    pub fn show_cover(&mut self, mut cover: Cover, night: bool) {
        if night {
            // The panel inverts it back.
            for pixel in &mut cover.pixels {
                *pixel = !*pixel;
            }
        }
        self.cover = Some(cover);
    }

    /// Follows the engine, once a second, until the book is open.
    pub fn count(&mut self, post: Post) {
        let Some(working) = self.working.take() else {
            return;
        };
        let ticking = std::thread::Builder::new()
            .stack_size(64 << 10)
            .spawn(move || {
                while working.recv_timeout(TICK) == Err(mpsc::RecvTimeoutError::Timeout) {
                    post.send(Tick);
                }
            });
        // Without it the screen only stays as it is.
        drop(ticking);
    }

    fn lines(metrics: &ScreenMetrics) -> Rect {
        let height = metrics.scale(116);
        Rect::new(
            0,
            metrics.screen.height - height,
            metrics.screen.width,
            height,
        )
    }

    /// The text and bar at the bottom. The text is also the first answer to
    /// the tap.
    pub fn draw_lines(&self, canvas: &mut Canvas, context: &mut Context) -> Rect {
        let metrics = context.metrics;
        let area = Self::lines(&metrics);
        canvas.fill(area, WHITE);
        let middle = metrics.screen.width / 2;
        let style = context.style(32);
        let (stage, done) = self.shown;
        let words = if stage == Stage::Layout {
            "Laying out the pages"
        } else {
            "Opening the book"
        };
        let top = area.y + metrics.scale(30);
        context
            .fonts
            .label_centred(canvas, words, style, middle, top);
        if self.ticks >= SLOW {
            context.fonts.label_centred(
                canvas,
                "This can take up to a minute",
                style.ink(DARK),
                middle,
                top + metrics.scale(44),
            );
        }
        // Where the bar under a page is.
        if done > 0 {
            let height = metrics.scale(8).max(1);
            let y = metrics.screen.height - height;
            let width = metrics.screen.width;
            canvas.fill(Rect::new(0, y, width, height), LIGHT);
            let read = width * done as i32 / 100;
            canvas.fill(Rect::new(0, y, read, height), BLACK);
        }
        area
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        // Nothing to stop once the book is open.
        self.watch.cancel();
        self.gone.store(true, Ordering::Relaxed);
    }
}

impl Screen for Opening {
    fn stays_awake(&self, touched: Instant, minute: Duration) -> Option<Instant> {
        // Not once it has ended, however it did.
        (Arc::strong_count(&self.running) > 1).then(|| touched + minute * idle::LIMIT)
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        top_bar(canvas, context, "", 0, true);
        // Opening can take long: leaving is offered as well as going back.
        let exit = button_node(exit_area(&context.metrics), "Exit", false);
        components(canvas, context, vec![exit]);
        let mut under = metrics.screen.height * 2 / 5;
        if let Some(cover) = &self.cover {
            let area = Rect::new(
                (metrics.screen.width - cover.width) / 2,
                (metrics.screen.height - cover.height) * 2 / 5,
                cover.width,
                cover.height,
            );
            canvas.image(area.x, area.y, area.w as u32, &cover.pixels);
            canvas.frame(area, 1, DARK);
            under = area.y + area.h + metrics.scale(40);
        }
        if !self.cover.as_ref().is_some_and(|c| c.titled) {
            let style = context.style(44);
            context.fonts.paragraph(
                canvas,
                &self.title,
                style,
                (metrics.margin(), under),
                (
                    metrics.screen.width - 2 * metrics.margin(),
                    metrics.screen.height - Self::lines(&metrics).h,
                ),
                true,
            );
        }
        self.draw_lines(canvas, context);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if back_area(&context.metrics).contains(x, y) {
            ScreenRequest::Back
        } else if exit_area(&context.metrics).contains(x, y) {
            ScreenRequest::Exit
        } else {
            ScreenRequest::Nothing
        }
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        vec![self.draw_lines(canvas, context)]
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        if let Some(Looked(path, pixels)) = event.downcast_ref() {
            if *path != self.wanted.0 {
                return ScreenRequest::Nothing;
            }
            self.put_cover(pixels.clone(), context);
            return ScreenRequest::Redraw(Refresh::Partial);
        }
        if event.is::<Tick>() {
            self.ticks += 1;
            let (stage, percent) = self.watch.progress();
            let now = (stage, overall(stage, percent));
            if now == self.shown && self.ticks != SLOW {
                return ScreenRequest::Nothing;
            }
            self.shown = now;
            return ScreenRequest::Update(Refresh::Partial);
        }
        if !event.is::<Done>() {
            return ScreenRequest::Nothing;
        }
        match self.wait(Duration::ZERO) {
            Some(Ok(book)) => ScreenRequest::Replace(book),
            Some(Err(why)) => ScreenRequest::Replace(Box::new(Busy::failure(why))),
            None => ScreenRequest::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_that_cannot_be_opened_does_not_keep_the_kindle_awake() {
        let opening = start(
            PathBuf::from("/nowhere/no book.epub"),
            "No book".into(),
            Sources::default(),
            AppSettings::default(),
            ScreenMetrics::compute(crate::layout::ScreenShape::PW4),
            Post::default(),
        );
        assert!(matches!(
            opening.wait(Duration::from_secs(10)),
            Some(Err(_))
        ));
        let (start, minute) = (Instant::now(), Duration::from_secs(60));
        while opening.stays_awake(start, minute).is_some() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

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
