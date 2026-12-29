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

use crate::device::events::Post;

/// The program's first argument as the second process.
pub const LAY_OUT: &str = "--lay-out";
/// Where the second process's folders are, inside the layout cache.
const FOLDER: &str = "preparing";
const POLL: Duration = Duration::from_millis(250);
pub const STILL: &str = "Still preparing this book";

/// The niceness of the second process: it runs when nothing else wants to.
#[cfg(target_os = "linux")]
const LOWEST_PRIORITY: i32 = 19;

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
    let _ = nice(LOWEST_PRIORITY);
    let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
}

#[cfg(not(target_os = "linux"))]
fn give_way() {}

#[cfg(test)]
mod tests {
    use super::*;

    fn order<'a>(program: &'a Path, cache: &'a Path, setup: &'a Setup) -> Order<'a> {
        static STYLE: std::sync::OnceLock<PageStyle> = std::sync::OnceLock::new();
        Order {
            program,
            cache,
            book: Path::new("made-up.epub"),
            language: "en",
            dom_version: None,
            setup,
            style: STYLE.get_or_init(PageStyle::default),
        }
    }

    fn ended(job: &Job) -> bool {
        loop {
            if let Some(well) = job.ended() {
                return well;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_job_says_how_its_process_ended_and_takes_its_folder_with_it() {
        let cache = tempfile::tempdir().expect("a folder");
        let setup = Setup::default();
        for (program, well) in [("/usr/bin/true", true), ("/usr/bin/false", false)] {
            let order = order(Path::new(program), cache.path(), &setup);
            let job = Job::start(&order, Post::default()).expect("a process");
            assert_eq!(ended(&job), well, "{program}");
            assert!(!job.killed());
            let folder = job.folder.clone();
            assert!(folder.is_dir());
            drop(job);
            assert!(!folder.exists());
        }
    }

    #[test]
    fn a_program_that_cannot_start_leaves_no_folder() {
        let cache = tempfile::tempdir().expect("a folder");
        let setup = Setup::default();
        let order = order(Path::new("/nothing/here"), cache.path(), &setup);
        assert!(Job::start(&order, Post::default()).is_none());
        let left = std::fs::read_dir(cache.path().join(FOLDER)).expect("the folder");
        assert_eq!(left.count(), 0);
        clear(cache.path());
        assert!(!cache.path().join(FOLDER).exists());
    }

    #[test]
    fn a_second_process_told_too_little_fails() {
        assert_eq!(lay_out(&["folder".into(), "book".into()], 0), 1);
    }
}
