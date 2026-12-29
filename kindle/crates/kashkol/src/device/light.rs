//! The front light on the way to sleep: out first, through the kernel's file,
//! so that the level the Kindle has stored stays as it is, and back if the
//! Kindle does not sleep or does not light it itself on waking.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The brightest the Kindle's light goes, and the warmest.
pub const LIGHT_MAX: u8 = 24;
/// The note of what the file held, for the launcher after a crash.
const NOTE: &str = "light-out";

#[derive(Debug, Default)]
pub struct Light {
    /// What the file held before the light was put out here.
    was: Option<(PathBuf, u32)>,
    note: Option<PathBuf>,
    /// When to bring it back: sleep was refused, or the page is up again.
    pub due: Option<Instant>,
}

fn level(file: &Path) -> Option<u32> {
    fs::read_to_string(file).ok()?.trim().parse().ok()
}

impl Light {
    /// Puts the light out. False if it was off, or cannot be read or written.
    pub fn out(&mut self, file: &Path, data: Option<&Path>) -> bool {
        self.due = None;
        let Some(was) = level(file).filter(|l| *l > 0) else {
            return false;
        };
        if fs::write(file, "0").is_err() {
            return false;
        }
        self.was = Some((file.to_owned(), was));
        self.note = data.map(|d| d.join(NOTE));
        if let Some(note) = &self.note {
            // Without it only a crash now would leave the light out.
            let _ = fs::write(note, was.to_string());
        }
        true
    }

    /// Lights it as it was, unless the Kindle has done so itself.
    pub fn back(&mut self) {
        self.due = None;
        let Some((file, was)) = self.was.take() else {
            return;
        };
        if level(&file) == Some(0) && fs::write(&file, was.to_string()).is_err() {
            return;
        }
        if let Some(note) = self.note.take() {
            let _ = fs::remove_file(note);
        }
    }
}
