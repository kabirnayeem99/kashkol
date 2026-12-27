//! A small log. It never holds book titles or file names.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

const MAX_BYTES: u64 = 64 << 10;

#[derive(Clone, Default)]
pub struct Log(Option<PathBuf>);

impl Log {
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
