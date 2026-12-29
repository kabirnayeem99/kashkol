//! A book at its first opening. One section is shown at once while a second
//! process, this program at a low priority, lays the whole book out into an
//! empty folder of its own. The book takes the layout over when that ends
//! well.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use kashkol_engine::{PageStyle, Setup};

use crate::canvas::{Canvas, DARK};
use crate::screens::busy::Busy;
use crate::screens::{
    Context, LayoutState, Post, Screen, ScreenRequest, ShownBook, back_area, button_node,
    components, exit_area, top_bar,
};
use crate::text::Placing;

/// The program's first argument as the second process.
pub const LAY_OUT: &str = "--lay-out";
/// Where the second process's folders are, inside the layout cache.
const FOLDER: &str = "preparing";
const POLL: Duration = Duration::from_millis(250);
pub const STILL: &str = "Still preparing this book";

/// Posted when the second process has ended.
pub struct Prepared;

/// The second process and its folder. Both go when this does.
pub struct Job {
    child: Arc<Mutex<Child>>,
    pub folder: PathBuf,
}

/// What the second process is told.
pub struct Order<'a> {
    pub program: &'a Path,
    pub cache: &'a Path,
    pub book: &'a Path,
    pub language: &'a str,
    pub dom_version: Option<u32>,
    pub setup: &'a Setup,
    pub style: &'a PageStyle,
}

impl Order<'_> {
    fn args(&self, folder: &Path) -> Vec<OsString> {
        let dom = self
            .dom_version
            .map_or_else(|| "-".into(), |v| v.to_string());
        let mut args: Vec<OsString> = vec![
            LAY_OUT.into(),
            folder.into(),
            self.book.into(),
            self.language.into(),
            dom.into(),
        ];
        args.extend(self.setup.to_args());
        args.push("--".into());
        args.extend(self.style.to_args());
        args
    }
}

impl Job {
    pub fn start(order: &Order, post: Post) -> Option<Job> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = order
            .cache
            .join(FOLDER)
            .join(format!("{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder).ok()?;
        let spawned = Command::new(order.program)
            .args(order.args(&folder))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(child) = spawned else {
            let _ = std::fs::remove_dir_all(&folder);
            return None;
        };
        let child = Arc::new(Mutex::new(child));
        let watch = Arc::downgrade(&child);
        thread::spawn(move || {
            while let Some(child) = watch.upgrade() {
                let running = matches!(lock(&child).try_wait(), Ok(None));
                drop(child);
                if !running {
                    post.send(Prepared);
                    return;
                }
                thread::sleep(POLL);
            }
        });
        Some(Job { child, folder })
    }

    /// Whether it ended well; `None` while it runs.
    pub fn ended(&self) -> Option<bool> {
        match lock(&self.child).try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => Some(status.success()),
            Err(_) => Some(false),
        }
    }

    /// Whether something else killed it: the kernel, short of memory.
    pub fn killed(&self) -> bool {
        use std::os::unix::process::ExitStatusExt;
        const KILL: i32 = 9;
        matches!(lock(&self.child).try_wait(), Ok(Some(status)) if status.signal() == Some(KILL))
    }

    /// Halts it, or lets it go on. One that is halted can still be ended.
    pub fn halt(&self, halted: bool) {
        use rustix::process::{Pid, Signal, kill_process};
        let mut child = lock(&self.child);
        // Not one that has ended: its number may be another's by now.
        if matches!(child.try_wait(), Ok(None)) {
            let signal = if halted { Signal::STOP } else { Signal::CONT };
            // Refused, it goes on, at its low priority.
            let _ = kill_process(Pid::from_child(&child), signal);
        }
    }

    pub fn id(&self) -> u32 {
        lock(&self.child).id()
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut child = lock(&self.child);
        // Refused once it has ended and was waited for.
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn lock(child: &Mutex<Child>) -> std::sync::MutexGuard<'_, Child> {
    child.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Removes what an app that died left behind. For the start.
pub fn clear(cache: &Path) {
    let _ = std::fs::remove_dir_all(cache.join(FOLDER));
}

/// The second process: `FOLDER BOOK LANGUAGE DOM SETUP.. -- LOOK..`. Returns
/// its exit code.
pub fn lay_out(args: &[OsString], cache_bytes: u32) -> u8 {
    give_way();
    let run = || -> Option<()> {
        let [folder, book, language, dom, rest @ ..] = args else {
            return None;
        };
        let split = rest.iter().position(|a| a == "--")?;
        let cache = Some((PathBuf::from(folder), cache_bytes));
        let setup = Setup::from_args(&rest[..split], cache)?;
        let style = PageStyle::from_args(&rest[split + 1..])?;
        let dom = dom.to_str().and_then(|d| d.parse().ok());
        kashkol_engine::set_up(&setup).ok()?;
        kashkol_engine::lay_out(Path::new(book), &style, language.to_str()?, dom).ok()
    };
    u8::from(run().is_none())
}

/// Ends with the app, runs after it, and is the first to go when memory runs
/// out.
#[cfg(target_os = "linux")]
fn give_way() {
    use rustix::process::{Signal, getppid, nice, set_parent_process_death_signal};
    let _ = set_parent_process_death_signal(Some(Signal::KILL));
    // The app may have died before that was said.
    if getppid().is_none_or(|parent| parent.is_init()) {
        std::process::exit(1);
    }
    let _ = nice(19);
    let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
}

#[cfg(not(target_os = "linux"))]
fn give_way() {}

/// What is shown instead of a screen that needs the whole book, while there is
/// only a section of it.
pub(super) fn instead(book: &dyn ShownBook) -> Option<Box<dyn Screen>> {
    Some(match book.preparing()? {
        LayoutState::Running => Box::new(Busy::failure(STILL)),
        LayoutState::Failed => Box::new(Whole {
            book: book.path().to_owned(),
        }),
    })
}

/// Shown when the second process failed: the contents and the search need the
/// whole book, and here it can be opened.
pub struct Whole {
    pub book: PathBuf,
}

const OPEN_WHOLE: &str = "Open the whole book";

impl Screen for Whole {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        top_bar(canvas, context, "", 0, true);
        let style = context.style(36).ink(DARK);
        context.fonts.label_centred(
            canvas,
            "This needs the whole book.",
            style,
            metrics.screen.width / 2,
            metrics.screen.height * 2 / 5,
        );
        let area = crate::screens::busy::close_area(&metrics);
        let wide = crate::canvas::Rect::new(area.x - area.w / 4, area.y, area.w * 3 / 2, area.h);
        components(canvas, context, vec![button_node(wide, OPEN_WHOLE, false)]);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if crate::screens::busy::close_area(&context.metrics).contains(x, y) {
            ScreenRequest::ReadWhole(self.book.clone())
        } else if back_area(&context.metrics).contains(x, y) {
            ScreenRequest::Back
        } else if exit_area(&context.metrics).contains(x, y) {
            ScreenRequest::Exit
        } else {
            ScreenRequest::Nothing
        }
    }
}
