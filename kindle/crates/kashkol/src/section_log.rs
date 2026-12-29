//! What was read of a book while only one section of it was laid out, when the
//! statistics could not count its pages. It is kept in the book's own folder of
//! Kashkol's store until it has been told to them.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use reading_data::RecordFolders;

/// A line is a time, a kind and, for one kind, a place
const FIELDS: usize = 3;

const NAME: &str = "chapter-first.log";
/// The first line.
const HEAD: &str = "chapter-first 1";
/// A larger file is not one of ours.
const MAX_BYTES: u64 = 1 << 20;
/// Entries kept; beyond this the oldest are lost.
const MAX_ENTRIES: usize = 4000;
/// Second processes a book may lose before it is only opened whole.
pub const STRIKES: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogEntry {
    /// The place in view.
    Shown(String),
    Hidden,
    /// The book was opened again.
    Opened,
}

#[derive(Default)]
pub struct SectionLog {
    /// Where it is kept; without one it only lasts as long as the screen.
    file: Option<PathBuf>,
    entries: Vec<(i64, LogEntry)>,
    strikes: u32,
    dirty: bool,
}

impl SectionLog {
    /// What is kept for `book`, under the data folder. A damaged file is
    /// dropped.
    pub fn load(data: Option<&Path>, book: &Path) -> SectionLog {
        let file = data
            .zip(book.to_str())
            .and_then(|(data, book)| RecordFolders::own(data).own_folder(book))
            .map(|folder| folder.join(NAME));
        let mut log = SectionLog {
            file,
            ..SectionLog::default()
        };
        let Some(file) = &log.file else {
            return log;
        };
        match read(file) {
            Some(Ok((strikes, entries))) => (log.strikes, log.entries) = (strikes, entries),
            Some(Err(())) => drop(fs::remove_file(file)),
            None => {}
        }
        if let Some(&(at, _)) = log.entries.last() {
            log.push(at, LogEntry::Opened);
        }
        log
    }

    /// Hands over what was kept, and goes on empty in the same file: a new
    /// look may show a section alone again.
    pub fn take(&mut self) -> SectionLog {
        let empty = SectionLog {
            file: self.file.clone(),
            ..SectionLog::default()
        };
        std::mem::replace(self, empty)
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn entries(&self) -> &[(i64, LogEntry)] {
        &self.entries
    }

    pub fn push(&mut self, at: i64, entry: LogEntry) {
        let last = self.entries.last().map(|e| &e.1);
        // Said once. Hiding what was never shown says nothing.
        if last == Some(&entry) && !matches!(entry, LogEntry::Shown(_))
            || entry == LogEntry::Hidden && !matches!(last, Some(LogEntry::Shown(_)))
        {
            return;
        }
        if self.entries.len() == MAX_ENTRIES {
            self.entries.remove(0);
        }
        self.entries.push((at, entry));
        self.dirty = true;
    }

    /// Whether this book has lost its second process too often.
    pub fn given_up(&self) -> bool {
        self.strikes >= STRIKES
    }

    pub fn strike(&mut self, count: u32) {
        self.strikes = self.strikes.saturating_add(count).min(STRIKES);
        self.dirty = true;
    }

    /// Writes what has changed, replacing the file at once. A failure is tried
    /// again at the next one.
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(file) = &self.file else { return };
        let mut text = format!("{HEAD}\nstrikes\t{}\n", self.strikes);
        for (at, entry) in &self.entries {
            match entry {
                LogEntry::Shown(place) => text += &format!("{at}\ts\t{place}\n"),
                LogEntry::Hidden => text += &format!("{at}\th\n"),
                LogEntry::Opened => text += &format!("{at}\to\n"),
            }
        }
        if write(file, text.as_bytes()).is_ok() {
            self.dirty = false;
        }
    }
}

type Kept = (u32, Vec<(i64, LogEntry)>);

/// Nothing if there is no file, an error if it is not a whole one of ours.
fn read(file: &Path) -> Option<Result<Kept, ()>> {
    let mut bytes = Vec::new();
    let opened = fs::File::open(file).ok()?;
    if opened.take(MAX_BYTES + 1).read_to_end(&mut bytes).is_err() {
        return None;
    }
    Some(parse(&bytes).ok_or(()))
}

fn parse(bytes: &[u8]) -> Option<Kept> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
    let mut lines = text.split('\n');
    if lines.next()? != HEAD {
        return None;
    }
    let strikes = lines.next()?.strip_prefix("strikes\t")?.parse().ok()?;
    let entries = lines
        .map(|line| {
            let mut parts = line.splitn(FIELDS, '\t');
            let at = parts.next()?.parse().ok()?;
            let entry = match (parts.next()?, parts.next()) {
                ("s", Some(place)) => LogEntry::Shown(place.to_owned()),
                ("h", None) => LogEntry::Hidden,
                ("o", None) => LogEntry::Opened,
                _ => return None,
            };
            Some((at, entry))
        })
        .collect::<Option<Vec<_>>>()?;
    Some((strikes, entries))
}

fn write(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("new");
    let mut out = fs::File::create(&new)?;
    out.write_all(bytes)?;
    out.sync_data()?;
    fs::rename(&new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_read_back_and_a_damaged_one_is_dropped() {
        let root = std::env::temp_dir().join(format!("kashkol-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let book = root.join("a.epub");
        fs::write(&book, "a").unwrap();
        let load = || SectionLog::load(Some(&root), &book);
        let mut log = load();
        log.push(1, LogEntry::Hidden);
        log.push(2, LogEntry::Shown("/body/p[1].0".into()));
        log.push(9, LogEntry::Hidden);
        log.push(10, LogEntry::Hidden);
        log.strike(1);
        log.save();
        let kept = load();
        assert_eq!(kept.entries()[..2], log.entries()[..]);
        assert_eq!(kept.entries()[2], (9, LogEntry::Opened));
        assert!(!kept.given_up());
        for damaged in ["", "chapter-first 1\nstrikes\t0\n5\ts\t/bo", "junk\n"] {
            fs::write(kept.file().unwrap(), damaged).unwrap();
            assert!(load().entries().is_empty());
            assert!(!kept.file().unwrap().exists(), "{damaged:?}");
        }
        let _ = fs::remove_dir_all(root);
    }
}
