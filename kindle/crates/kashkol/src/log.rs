//! A small log. It never holds book titles or file names.

use reading_data::{MINUTES_PER_HOUR, SECONDS_PER_DAY, SECONDS_PER_HOUR, SECONDS_PER_MINUTE};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

const MAX_BYTES: u64 = 64 << 10;

/// The time of day to a millisecond, in UTC, to put events in order.
pub fn clock() -> String {
    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
    let s = now.as_secs() % SECONDS_PER_DAY as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        s / SECONDS_PER_HOUR as u64,
        s / SECONDS_PER_MINUTE as u64 % MINUTES_PER_HOUR as u64,
        s % SECONDS_PER_MINUTE as u64,
        now.subsec_millis()
    )
}

#[derive(Clone, Default)]
pub struct Log(Option<PathBuf>);

/// The app's log, for what has no [`Log`] at hand.
static APP: OnceLock<Log> = OnceLock::new();

/// Writes to the log set by [`Log::install`], if one is.
pub fn note(text: &str) {
    if let Some(log) = APP.get() {
        log.line(text);
    }
}

impl Log {
    /// Makes this the log that [`note`] writes to.
    pub fn install(&self) {
        let _ = APP.set(self.clone());
    }

    pub fn new(path: PathBuf) -> Self {
        Log(Some(path))
    }

    pub fn line(&self, text: &str) {
        let Some(path) = &self.0 else { return };
        // Keep one older file.
        if fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
            let _ = fs::rename(path, path.with_extension("log.old"));
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "app: {text}");
        }
    }
}
