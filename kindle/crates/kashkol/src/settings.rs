//! Writes the settings off the event loop, the newest state only. The file is
//! `reading_data::AppSettings` (text with a version, unknown entries kept, a
//! damaged file set aside, written beside, synced and renamed).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use reading_data::AppSettings;

/// How long closing waits for the settings to be written
const LAST_WRITE: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Queue {
    /// The newest state not yet written, and where it goes.
    next: Option<(PathBuf, AppSettings)>,
    writing: bool,
    /// The last write failed: the disk is full or read-only.
    failed: bool,
    /// A failure nobody has been told of.
    news: bool,
}

#[derive(Default)]
struct Saver {
    queue: Mutex<Queue>,
    done: Condvar,
}

impl Saver {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn drain(&self) {
        let mut queue = self.lock();
        while let Some((path, settings)) = queue.next.take() {
            drop(queue);
            let saved = settings.save(&path).is_ok();
            queue = self.lock();
            queue.news |= !saved && !queue.failed;
            queue.failed = !saved;
            // Kept for the next change or flush, unless there is a newer one.
            if !saved && queue.next.is_none() {
                queue.next = Some((path, settings));
                break;
            }
        }
        queue.writing = false;
        drop(queue);
        self.done.notify_all();
    }
}

#[derive(Default)]
pub struct Writer {
    saver: Arc<Saver>,
}

impl Writer {
    /// Has `settings` written to `path` soon. Nothing is written if the file
    /// holds them already.
    pub fn save(&self, path: &Path, settings: &AppSettings) {
        self.saver.lock().next = Some((path.to_owned(), settings.clone()));
        self.start();
    }

    fn start(&self) {
        let mut queue = self.saver.lock();
        if queue.writing || queue.next.is_none() {
            return;
        }
        queue.writing = true;
        drop(queue);
        let saver = Arc::clone(&self.saver);
        if thread::Builder::new().spawn(move || saver.drain()).is_err() {
            // No memory for a thread: late is better than never.
            self.saver.drain();
        }
    }

    /// Before sleep and at the end: waits until the file is written, at most
    /// for `patience`, and tries once more after a failure. False if the newest
    /// settings are not on disk.
    pub fn flush(&self, patience: Duration) -> bool {
        self.start();
        let until = Instant::now() + patience;
        let mut queue = self.saver.lock();
        while queue.writing {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            queue = self
                .saver
                .done
                .wait_timeout(queue, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        queue.next.is_none()
    }

    /// True once after writing has begun to fail, to say so on the screen.
    pub fn take_failure(&self) -> bool {
        std::mem::take(&mut self.saver.lock().news)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.flush(LAST_WRITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SOON: Duration = Duration::from_secs(5);

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("kashkol-writer-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn light(level: u32) -> AppSettings {
        let mut settings = AppSettings::default();
        settings.light = level;
        settings
    }

    #[test]
    fn the_newest_state_reaches_the_disk() {
        let dir = folder("kept");
        let path = dir.join("settings.txt");
        let writer = Writer::default();
        for level in 0..20 {
            writer.save(&path, &light(level));
        }
        assert!(writer.flush(SOON));
        assert_eq!(AppSettings::load(&path).unwrap().0.light, 19);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_disk_that_cannot_be_written_is_told_once_and_tried_again() {
        let dir = folder("full");
        // A file where the folder should be: nothing can be written below it.
        let block = dir.join("no");
        fs::write(&block, "x").unwrap();
        let path = block.join("settings.txt");
        let writer = Writer::default();
        writer.save(&path, &light(1));
        assert!(!writer.flush(SOON));
        assert!(writer.take_failure());
        writer.save(&path, &light(2));
        assert!(!writer.flush(SOON));
        assert!(!writer.take_failure(), "said once");
        fs::remove_file(&block).unwrap();
        assert!(writer.flush(SOON));
        assert_eq!(AppSettings::load(&path).unwrap().0.light, 2);
        let _ = fs::remove_dir_all(dir);
    }
}
