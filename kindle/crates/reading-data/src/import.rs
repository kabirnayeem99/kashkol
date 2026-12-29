//! Takes over KOReader's reading data, once. KOReader's files are only read.
//!
//! All is written to `store.new` in the data folder, synced, and renamed to
//! `store` with the mark `done` in it. Cut off at any point, it starts again.

use crate::error::{IoContext, Result};
use crate::folders::{self, Folders, MetadataFolder, RecordFolders};
use crate::lua;
use crate::settings::{AppSettings, FullRefresh, Loaded};
use crate::spelling::{self, canonical};
use crate::store::{self, STORE};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Folders deeper than this are not looked in
const MOST_DEPTH: u32 = 32;
const DONE: &str = "done";
const VERSION: &str = "version 1\n";
/// KOReader's book endings, to count what there is to look at
const BOOKS: [&str; 22] = [
    "azw", "azw3", "cbr", "cbt", "cbz", "chm", "djvu", "doc", "docx", "epub", "fb2", "fb3", "htm",
    "html", "md", "mobi", "odt", "pdb", "pdf", "prc", "txt", "zip",
];

#[derive(Debug, Clone)]
pub struct Import {
    /// KOReader's folder; it need not be there
    pub koreader: PathBuf,
    /// The books folder
    pub books: PathBuf,
    /// Kashkol's data folder
    pub data: PathBuf,
    /// Kashkol's settings file. If there is none, two of KOReader's settings
    /// are taken into a new one.
    pub settings: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    /// Books looked at
    pub books: usize,
    /// Books that had reading data or custom details
    pub taken: usize,
    /// Books whose reading data could not be read
    pub skipped: usize,
}

#[cfg(test)]
thread_local! {
    /// Writes left before the power goes
    static CUT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Every change to the data folder passes here.
fn step() -> io::Result<()> {
    #[cfg(test)]
    if let Some(left) = CUT.get() {
        if left == 0 {
            return Err(ErrorKind::StorageFull.into());
        }
        CUT.set(Some(left - 1));
    }
    Ok(())
}

/// Whether KOReader's data has been taken over; then it is never read again.
pub fn is_done(data: &Path) -> bool {
    fs::read(data.join(STORE).join(DONE)).is_ok_and(|mark| mark == VERSION.as_bytes())
}

/// Copies `from` to `to`, keeping its time. The second error is in writing.
fn copy(from: &Path, to: &Path) -> Result<()> {
    let mut source = File::open(from).context("open", from)?;
    let modified = source.metadata().and_then(|m| m.modified()).ok();
    write(to, |out| io::copy(&mut source, out).map(|_| ()), modified)
}

fn write(
    to: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
    modified: Option<SystemTime>,
) -> Result<()> {
    step()
        .and_then(|()| {
            to.parent().map_or(Ok(()), fs::create_dir_all)?;
            let mut out = File::create(to)?;
            fill(&mut out)?;
            if let Some(time) = modified {
                // The time says when the book was last read
                let _ = out.set_modified(time);
            }
            Ok(())
        })
        .context("write", to)
}

/// The book files under `folder`, without going into `.sdr` folders or links
fn find_books(folder: &Path, found: &mut Vec<PathBuf>, depth: u32) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if kind.is_dir() {
            if extension != "sdr" && depth < MOST_DEPTH {
                // A folder that cannot be read does not stop the rest
                let _ = find_books(&path, found, depth + 1);
            }
        } else if BOOKS.iter().any(|b| extension.eq_ignore_ascii_case(b)) {
            found.push(path);
        }
    }
    Ok(())
}

impl Import {
    /// Does nothing and returns `None` if it was done before. `progress` is
    /// told of books done and in all.
    pub fn run(&self, progress: &mut dyn FnMut(usize, usize)) -> Result<Option<Report>> {
        if is_done(&self.data) {
            return Ok(None);
        }
        let new = self.data.join("store.new");
        let store = self.data.join(STORE);
        match fs::remove_dir_all(&new) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e).context("remove", &new),
            _ => {}
        }
        step()
            .and_then(|()| fs::create_dir_all(&new))
            .context("create", &new)?;

        let koreader = self.koreader.is_dir();
        let mut books = Vec::new();
        let folder = self
            .books
            .to_str()
            .map_or_else(|| self.books.clone(), |p| canonical(p).into_owned().into());
        if let Err(e) = find_books(&folder, &mut books, 0) {
            // With KOReader there, a books folder that is away may only be so
            // for now, with all that is kept beside the books
            if koreader || e.kind() != ErrorKind::NotFound {
                return Err(e).context("read", &folder);
            }
        }
        // Books elsewhere that were read
        for (file, _) in self.read_history() {
            let path = PathBuf::from(file);
            if !path.starts_with(&folder) && path.is_file() {
                books.push(path);
            }
        }
        books.sort();
        books.dedup();

        let theirs = RecordFolders::of_koreader(&self.koreader);
        let mut report = Report::default();
        for (done, book) in books.iter().enumerate() {
            progress(done, books.len());
            report.books += 1;
            match book.to_str() {
                Some(path) => self.book(&theirs, path, &new, &mut report)?,
                None => report.skipped += 1,
            }
        }
        progress(books.len(), books.len());
        self.files(&new)?;
        self.take_settings()?;

        // Everything is on the disk before the mark says so
        rustix::fs::sync();
        write(
            &new.join(DONE),
            |out| {
                io::Write::write_all(out, VERSION.as_bytes())?;
                out.sync_all()
            },
            None,
        )?;
        if store.exists() {
            // Never made by this code; kept all the same
            let aside = self.data.join("store.aside");
            fs::rename(&store, &aside).context("move", &store)?;
        }
        step()
            .and_then(|()| fs::rename(&new, &store))
            .context("rename", &new)?;
        rustix::fs::sync();
        Ok(Some(report))
    }

    /// KOReader's history in Kashkol's spelling, the latest first
    fn read_history(&self) -> Vec<(String, i64)> {
        let file = self.koreader.join("history.lua");
        let table = fs::read(file).ok().and_then(|bytes| lua::parse(&bytes));
        let list = table
            .iter()
            .flat_map(|t| t.list())
            .filter_map(|entry| match entry {
                lua::Value::Table(entry) => Some((
                    canonical(&entry.str("file")?).into_owned(),
                    entry.number("time").unwrap_or(0.0) as i64,
                )),
                _ => None,
            })
            .collect();
        store::latest_first(list)
    }

    fn book(
        &self,
        theirs: &RecordFolders,
        book: &str,
        new: &Path,
        report: &mut Report,
    ) -> Result<()> {
        // KOReader may have filed the book under either name of its path.
        let other = spelling::other(book);
        let mut all = vec![(Folders::of(theirs, book), book)];
        if let Some(other) = &other {
            all.push((Folders::of(theirs, other), other.as_str()));
        }
        let mut candidates: Vec<_> = all.iter().flat_map(|(f, b)| f.candidates(b)).collect();
        // Stable, so ties stay in the order of the folders
        candidates.sort_by_key(|found| std::cmp::Reverse(found.1));
        let mut sdr = new.join("docsettings").into_os_string();
        sdr.push(format!("{}.sdr", folders::stem(book)));
        let sdr = PathBuf::from(sdr);
        let mut taken = false;

        let none = candidates.is_empty();
        // What the record calls the file; the statistics know it by that even
        // if the file was replaced since.
        let mut recorded = None;
        match folders::read_first(candidates) {
            Ok(Some(found)) => {
                let file = sdr.join(folders::file_name(book));
                write(
                    &file,
                    |out| io::Write::write_all(out, &found.bytes),
                    Some(found.modified),
                )?;
                taken = true;
                recorded = found
                    .table
                    .str("partial_md5_checksum")
                    .map(|md5| md5.into_owned());
            }
            Ok(None) if none => {}
            _ => report.skipped += 1,
        }

        // Custom details and cover, from the first place that has each
        let mut places: Vec<&Path> = Vec::new();
        for (folders, _) in &all {
            let mut these: Vec<&Path> = [&folders.doc, &folders.dir, &folders.hash]
                .into_iter()
                .filter_map(Option::as_deref)
                .collect();
            match theirs.preferred {
                MetadataFolder::Doc => {}
                MetadataFolder::Dir => {
                    let second = 1.min(these.len() - 1);
                    these.swap(0, second);
                }
                MetadataFolder::Hash => these.rotate_right(1),
            }
            places.extend(these);
        }
        let (mut details, mut cover) = (false, false);
        for place in places {
            let Ok(entries) = fs::read_dir(place) else {
                continue;
            };
            let mut has_cover = false;
            for entry in entries.flatten() {
                let name = entry.file_name();
                let wanted = match name.to_str() {
                    Some("custom_metadata.lua") if !details => {
                        details = true;
                        true
                    }
                    Some(n) if n.starts_with("cover.") && !cover => {
                        has_cover = true;
                        true
                    }
                    _ => false,
                };
                if wanted {
                    match copy(&entry.path(), &sdr.join(&name)) {
                        Ok(()) => taken = true,
                        Err(crate::Error::Io { action: "open", .. }) => report.skipped += 1,
                        Err(e) => return Err(e),
                    }
                }
            }
            cover |= has_cover;
        }

        if taken {
            report.taken += 1;
            let now = folders::partial_md5(Path::new(book)).ok();
            for md5 in now
                .iter()
                .chain(recorded.iter().filter(|r| now.as_ref() != Some(r)))
            {
                if let (Some(pointer), Some(text)) =
                    (store::pointer(new, md5), store::pointer_text(book))
                {
                    write(
                        &pointer,
                        |out| io::Write::write_all(out, text.as_bytes()),
                        None,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// History and collections, with paths in Kashkol's spelling, and the
    /// statistics as they are
    fn files(&self, new: &Path) -> Result<()> {
        let history = self.read_history();
        if !history.is_empty() {
            let file = new.join("history.lua");
            let text = store::history_file(&self.data.join(STORE).join("history.lua"), history);
            write(&file, |out| io::Write::write_all(out, &text), None)?;
        }
        let theirs = self.koreader.join("settings/collection.lua");
        if theirs.is_file() {
            let file = new.join("collection.lua");
            let table = fs::read(&theirs).ok().and_then(|bytes| lua::parse(&bytes));
            match table {
                Some(table) => {
                    let text = lua::file(
                        &self
                            .data
                            .join(STORE)
                            .join("collection.lua")
                            .to_string_lossy(),
                        &respell(table),
                    );
                    write(&file, |out| io::Write::write_all(out, &text), None)?;
                }
                // Kept as it is, so that nothing is lost
                None => copy(&theirs, &file)?,
            }
        }
        // A database is copied with what SQLite needs to finish or undo a
        // write that was cut off; opening the copy does that. Opening
        // KOReader's would leave files beside it.
        for (from, to) in [
            ("settings/statistics.sqlite3", "statistics.sqlite3"),
            ("settings/statistics.sqlite3-wal", "statistics.sqlite3-wal"),
            (
                "settings/statistics.sqlite3-journal",
                "statistics.sqlite3-journal",
            ),
        ] {
            let from = self.koreader.join(from);
            if from.is_file() {
                copy(&from, &new.join(to))?;
            }
        }
        Ok(())
    }

    /// KOReader's two refresh settings, if Kashkol has no settings yet. Part of
    /// [`Import::run`], and cheap enough to do before the app reads them.
    pub fn take_settings(&self) -> Result<()> {
        let Some(file) = &self.settings else {
            return Ok(());
        };
        let (mut settings, loaded) = AppSettings::load(file)?;
        if !matches!(loaded, Loaded::Defaults) {
            return Ok(());
        }
        let theirs = fs::read(self.koreader.join("settings.reader.lua"))
            .ok()
            .and_then(|bytes| lua::parse(&bytes));
        let Some(theirs) = theirs else {
            return Ok(());
        };
        match theirs.number("full_refresh_count") {
            Some(1.0) => settings.full_refresh = FullRefresh::EveryPage,
            Some(count) if count <= 0.0 => settings.full_refresh = FullRefresh::ChapterOnly,
            _ => {}
        }
        if let Some(chapter) = theirs.bool("refresh_on_chapter_boundaries") {
            settings.refresh_at_chapter = chapter;
        }
        step().context("write", file)?;
        settings.save(file)
    }
}

/// KOReader's collections with each book's path in Kashkol's spelling, once in
/// each collection
fn respell(mut collections: lua::Table) -> lua::Table {
    for value in collections.0.values_mut() {
        let lua::Value::Table(collection) = value else {
            continue;
        };
        let mut seen = std::collections::HashSet::new();
        let mut books = Vec::new();
        collection.0.retain(|key, value| {
            if !matches!(key, lua::Key::Number(_)) {
                return true;
            }
            books.push(std::mem::replace(value, lua::Value::Bool(false)));
            false
        });
        books.retain_mut(|book| {
            let lua::Value::Table(book) = book else {
                return true;
            };
            let Some(file) = book.str("file").map(|f| canonical(&f).into_owned()) else {
                return true;
            };
            book.set("file", Some(file.clone().into()));
            seen.insert(file)
        });
        collection.0.extend(lua::Table::from_list(books).0);
    }
    collections
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
