use crate::annotation::{self, Annotation, AnnotationId};
use crate::appearance::Appearance;
use crate::error::{Error, IoContext, Result};
use crate::folders::{self, Folders, Loaded, RecordFolders};
use crate::highlight::{self, Highlight, ReadingStatus};
use crate::lua::{self, Table, Value};
use crate::merge::{merge, Newer};
use crate::safe::{self, Existing};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// In reflowable books. `dom_version` is the engine's current one, kept
    /// only if the book has none yet.
    Xpointer { xpointer: String, dom_version: u32 },
    /// From 1, in PDFs and other books with fixed pages
    Page(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedPlace {
    pub xpointer: Option<String>,
    pub page: Option<u32>,
    /// 0 to 1, as KOReader stores it
    pub fraction: Option<f64>,
}

/// Two shares of a book closer than this are the same place: KOReader writes
/// 14 digits.
const SAME_SHARE: f64 = 1e-9;

/// The line where the reader stopped, marked in the margin beside it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingMark {
    /// Where the marked words start and end
    pub start: String,
    pub end: String,
    /// In the right margin, not the left
    pub right: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    /// Nothing to write, or not yet time
    No,
    Written,
    /// Written together with what KOReader did meanwhile, which is now also in
    /// this [`ReadingRecord`]
    Merged,
}

/// The reading record of one book, read once and written when asked
#[derive(Debug)]
pub struct ReadingRecord {
    path: String,
    folders: RecordFolders,
    table: Table,
    /// As on disk when last read or written
    base: Table,
    disk: Option<Vec<u8>>,
    last_read: Option<SystemTime>,
    moved_at: Option<SystemTime>,
    changed_at: Option<SystemTime>,
    dirty: bool,
    saved_at: Option<Instant>,
}

impl RecordFolders {
    /// Reads the book's record. `book` is its full path on this device,
    /// which KOReader uses to name folders.
    pub fn open(&self, book: &str) -> Result<ReadingRecord> {
        // Kashkol's store knows a book by one spelling of its path.
        let canonical = self.store.as_ref().map(|_| crate::canonical(book));
        let book = canonical.as_deref().unwrap_or(book);
        if !Path::new(book).is_file() {
            return Err(Error::BookMissing(book.into()));
        }
        self.follow(book);
        let found = folders::load(&Folders::of(self, book), book)?;
        let (table, disk, last_read) = match found {
            Some(Loaded {
                table,
                bytes,
                modified,
                ..
            }) => (table, Some(bytes), Some(modified)),
            None => (Table::default(), None, None),
        };
        Ok(ReadingRecord {
            path: book.to_owned(),
            folders: self.clone(),
            base: table.clone(),
            table,
            disk,
            last_read,
            moved_at: None,
            changed_at: None,
            dirty: false,
            saved_at: None,
        })
    }
}

/// The fingerprints a replaced file had, the latest last, as words.
const EARLIER: &str = "kashkol_previous_md5";
const EARLIER_KEPT: usize = 4;

fn earlier(table: &Table) -> Vec<String> {
    table.str(EARLIER).map_or_else(Vec::new, |all| {
        all.split_whitespace().map(str::to_owned).collect()
    })
}

/// Sets the record's fingerprint, and keeps the one it replaces.
fn set_fingerprint(table: &mut Table, md5: String) {
    let old = table
        .str("partial_md5_checksum")
        .map(|old| old.into_owned());
    if let Some(old) = old.filter(|old| *old != md5) {
        let mut all = earlier(table);
        all.retain(|one| *one != old && *one != md5);
        all.push(old);
        let from = all.len().saturating_sub(EARLIER_KEPT);
        table.set(EARLIER, Some(all[from..].join(" ").into()));
    }
    table.set("partial_md5_checksum", Some(md5.into()));
}

impl ReadingRecord {
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Everything in the file, known or not
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// When the record was last written, by either reader
    pub fn last_read(&self) -> Option<SystemTime> {
        self.last_read
    }

    pub fn has_unsaved_changes(&self) -> bool {
        self.dirty
    }

    pub fn saved_place(&self) -> SavedPlace {
        SavedPlace {
            xpointer: self.table.str("last_xpointer").map(Into::into),
            page: self
                .table
                .number("last_page")
                .filter(|p| (1.0..=f64::from(u32::MAX)).contains(p))
                .map(|p| p as u32),
            fraction: self.table.number("percent_finished"),
        }
    }

    /// Call on every page turn; it only marks a change. [`Book::save_if_due`]
    /// and [`Book::save`] write it.
    pub fn set_place(&mut self, place: &Place, fraction: f64) {
        let mut t = position_of(&self.table);
        match place {
            Place::Xpointer {
                xpointer,
                dom_version,
            } => {
                t.set("last_xpointer", Some(xpointer.as_str().into()));
                if self.table.get("cre_dom_version").is_none() {
                    self.table
                        .set("cre_dom_version", Some(f64::from(*dom_version).into()));
                }
            }
            Place::Page(page) => t.set("last_page", Some(f64::from(*page).into())),
        }
        if fraction.is_finite() {
            // Within the 14 digits KOReader keeps, so it reads back the same
            let fraction = (fraction.clamp(0.0, 1.0) * 1e10).round() / 1e10;
            t.set("percent_finished", Some(fraction.into()));
        }
        if t == position_of(&self.table) {
            return;
        }
        for (key, value) in t.0 {
            self.table.0.insert(key, value);
        }
        self.moved_at = Some(SystemTime::now());
        self.changed();
    }

    pub fn status(&self) -> Option<ReadingStatus> {
        match self.table.table("summary")?.str("status")?.as_ref() {
            "reading" => Some(ReadingStatus::Reading),
            "complete" => Some(ReadingStatus::Finished),
            "abandoned" => Some(ReadingStatus::SetAside),
            _ => None,
        }
    }

    /// `today` is `YYYY-MM-DD`
    pub fn set_status(&mut self, status: ReadingStatus, today: &str) {
        if self.status() == Some(status) {
            return;
        }
        let name = match status {
            ReadingStatus::Reading => "reading",
            ReadingStatus::Finished => "complete",
            ReadingStatus::SetAside => "abandoned",
        };
        let mut summary = self.table.table("summary").cloned().unwrap_or_default();
        summary.set("status", Some(name.into()));
        summary.set("modified", Some(today.into()));
        self.table.set("summary", Some(summary.into()));
        self.changed();
    }

    /// Highlights and bookmarks, in the order of the book
    pub fn annotations(&self) -> Vec<Annotation> {
        annotation::of(&self.table)
    }

    /// The highlights in the form the rest of Kashkol uses
    pub fn highlights(&self) -> Vec<Highlight> {
        self.annotations()
            .iter()
            .filter_map(highlight::of)
            .collect()
    }

    /// Adds it, or replaces the one at the same place
    pub fn put_annotation(&mut self, new: Annotation) {
        let mut list = self.annotations();
        let id = new.id();
        match list.iter_mut().find(|a| a.id() == id) {
            Some(old) if *old == new => return,
            Some(old) => *old = new,
            None => {
                let at = list.partition_point(|a| a.order() <= new.order());
                list.insert(at, new);
                // KOReader then sorts them by their place on the pages
                self.table
                    .set("annotations_externally_modified", Some(true.into()));
            }
        }
        self.set_annotations(list);
    }

    pub fn remove_annotation(&mut self, id: &AnnotationId) -> bool {
        let mut list = self.annotations();
        let before = list.len();
        list.retain(|a| a.id() != *id);
        let removed = list.len() != before;
        if removed {
            self.set_annotations(list);
        }
        removed
    }

    /// Changes one; `now` is recorded as the time of the edit
    pub fn edit_annotation(
        &mut self,
        id: &AnnotationId,
        now: &str,
        edit: impl FnOnce(&mut Annotation),
    ) -> bool {
        let mut list = self.annotations();
        let Some(found) = list.iter_mut().find(|a| a.id() == *id) else {
            return false;
        };
        let before = found.clone();
        edit(found);
        if *found != before {
            found.0.set("datetime_updated", Some(now.into()));
            self.set_annotations(list);
        }
        true
    }

    fn set_annotations(&mut self, list: Vec<Annotation>) {
        // The counts KOReader shows in its book lists
        if let Some(mut stats) = self.table.table("stats").cloned() {
            let highlights = list.iter().filter(|a| a.is_highlight());
            let notes = highlights
                .clone()
                .filter(|a| a.0.get("note").is_some())
                .count();
            stats.set(
                "highlights",
                Some(((highlights.count() - notes) as f64).into()),
            );
            stats.set("notes", Some((notes as f64).into()));
            self.table.set("stats", Some(stats.into()));
        }
        self.table.set(
            "annotations",
            Some(Table::from_list(list.into_iter().map(|a| Value::Table(a.0))).into()),
        );
        self.changed();
    }

    pub fn appearance(&self) -> Appearance {
        Appearance::read(&self.table)
    }

    pub fn set_appearance(&mut self, look: &Appearance) {
        let mut table = self.table.clone();
        look.write(&mut table);
        if table != self.table {
            self.table = table;
            self.changed();
        }
    }

    /// Whether this book's own fonts are used; `None` leaves it to the
    /// settings, and takes the choice out of the file.
    pub fn use_publisher_fonts(&mut self, choice: Option<bool>) {
        let value = choice.map(|on| Value::Number(f64::from(u8::from(on))));
        if self.table.get("copt_embedded_fonts") != value.as_ref() {
            self.table.set("copt_embedded_fonts", value);
            self.changed();
        }
    }

    /// Whether the reader has been told that this book keeps its own fonts.
    pub fn told_own_fonts(&self) -> bool {
        matches!(self.table.get("kashkol"), Some(Value::Table(own)) if own.get("told_fonts").is_some())
    }

    pub fn tell_own_fonts(&mut self) {
        if !self.told_own_fonts() {
            self.change_own(|own| own.set("told_fonts", Some(true.into())));
        }
    }

    /// Changes what only Kashkol keeps about the book.
    fn change_own(&mut self, change: impl FnOnce(&mut Table)) {
        let mut own = self.table.table("kashkol").cloned().unwrap_or_default();
        change(&mut own);
        self.table.set("kashkol", Some(own.into()));
        self.changed();
    }

    /// Where the reader marked the margin.
    pub fn reading_mark(&self) -> Option<ReadingMark> {
        let mark = self.table.table("kashkol")?.table("reading_mark")?;
        Some(ReadingMark {
            start: mark.str("start")?.into_owned(),
            end: mark.str("end")?.into_owned(),
            right: mark.str("side").as_deref() == Some("right"),
        })
    }

    pub fn set_reading_mark(&mut self, mark: Option<&ReadingMark>) {
        let table = mark.map(|mark| {
            let mut table = Table::default();
            table.set("start", Some(mark.start.clone().into()));
            table.set("end", Some(mark.end.clone().into()));
            let side = if mark.right { "right" } else { "left" };
            table.set("side", Some(side.into()));
            table.into()
        });
        self.change_own(|own| own.set("reading_mark", table));
    }

    /// How much is read when the book's notes are left out. KOReader counts
    /// them, so its own share stays as it is, and tells whether this one
    /// belongs to the same page.
    pub fn share_without_notes(&self) -> Option<f64> {
        let own = self.table.table("kashkol")?.table("without_notes")?;
        let whole = self.saved_place().fraction?;
        let same = (own.number("whole")? - whole).abs() < SAME_SHARE;
        same.then(|| own.number("share"))?
    }

    pub fn set_share_without_notes(&mut self, share: Option<f64>) {
        let whole = self.saved_place().fraction;
        if share.is_none() && self.share_without_notes().is_none() {
            return;
        }
        let table = share.zip(whole).map(|(share, whole)| {
            let mut table = Table::default();
            table.set("share", Some(share.into()));
            table.set("whole", Some(whole.into()));
            table.into()
        });
        self.change_own(|own| own.set("without_notes", table));
    }

    /// Takes this book's own choices of type, lines and margins out of the
    /// file, so that the settings apply again.
    pub fn reset_appearance(&mut self) {
        let mut own = self.table.table("kashkol").cloned().unwrap_or_default();
        if own.get("alignment").is_some() || own.get("exact").is_some() {
            own.set("alignment", None);
            own.set("exact", None);
            self.table.set("kashkol", Some(Value::Table(own)));
            self.changed();
        }
        const OWN: [&str; 16] = [
            "hyphenation",
            "font_face",
            "copt_font_size",
            "copt_line_spacing",
            "copt_h_page_margins",
            "copt_t_page_margin",
            "copt_b_page_margin",
            "copt_sync_t_b_page_margins",
            "copt_font_base_weight",
            "copt_font_kerning",
            "copt_font_gamma",
            "copt_font_hinting",
            "copt_word_spacing",
            "copt_word_expansion",
            "copt_embedded_css",
            "copt_embedded_fonts",
        ];
        for name in OWN {
            if self.table.get(name).is_some() {
                self.table.set(name, None);
                self.changed();
            }
        }
    }

    fn changed(&mut self) {
        self.changed_at = Some(SystemTime::now());
        self.dirty = true;
    }

    /// Brings the record's fingerprint up to date if the book's file was
    /// replaced, to be saved like any change, and returns those it had before:
    /// what else is filed under one of them belongs to this book.
    pub fn renew_fingerprint(&mut self) -> Result<Vec<String>> {
        let md5 = folders::partial_md5(Path::new(&self.path))?;
        let known = self.table.str("partial_md5_checksum");
        if known.is_some_and(|known| known != md5) {
            set_fingerprint(&mut self.table, md5);
            self.changed();
        }
        Ok(earlier(&self.table))
    }

    /// The chapter the place is in, for lists of books. It is saved with the
    /// place; an empty title takes it out.
    /// How many pages the book has: as printed if the book tells, else as
    /// last laid out.
    pub fn pages(&self) -> Option<u32> {
        let stats = self.table.table("stats");
        self.table
            .number("pagemap_doc_pages")
            .or_else(|| self.table.number("doc_pages"))
            .or_else(|| stats.and_then(|s| s.number("pages")))
            .filter(|&n| n >= 1.0 && n <= f64::from(u32::MAX))
            .map(|n| n as u32)
    }

    /// Keeps the number of pages of the whole book as laid out.
    pub fn set_pages(&mut self, pages: u32) {
        if pages > 0 {
            self.table.set("doc_pages", Some(f64::from(pages).into()));
        }
    }

    pub fn set_chapter_title(&mut self, title: &str) {
        let known = self.table.str("chapter_title");
        if known.as_deref().unwrap_or_default() == title {
            return;
        }
        let title = (!title.is_empty()).then(|| title.to_owned().into());
        self.table.set("chapter_title", title);
        self.changed();
    }

    /// A number only Kashkol keeps about the book.
    pub fn extra(&self, key: &str) -> Option<f64> {
        self.table.number(key)
    }

    pub fn set_extra(&mut self, key: &str, value: f64) {
        if self.table.number(key) == Some(value) {
            return;
        }
        self.table.set(key, Some(value.into()));
        self.changed();
    }

    /// For page turns: writes at most once every `interval`
    pub fn save_if_due(&mut self, now: Instant, interval: Duration) -> Result<Saved> {
        if self
            .saved_at
            .is_some_and(|at| now.saturating_duration_since(at) < interval)
        {
            return Ok(Saved::No);
        }
        // Counted even if it fails, so a full disk is not tried at every page
        if self.dirty {
            self.saved_at = Some(now);
        }
        self.save()
    }

    /// Writes any changes now: on sleep and on closing the book. After an
    /// error the old file is as it was and the changes are still here.
    pub fn save(&mut self) -> Result<Saved> {
        if !self.dirty {
            return Ok(Saved::No);
        }
        if !Path::new(&self.path).is_file() {
            return Err(Error::BookMissing(self.path.as_str().into()));
        }
        let folders = Folders::of(&self.folders, &self.path);
        let found = folders::load(&folders, &self.path)?;
        let mut merged = false;
        let mut out = match &found {
            // A backup no newer than what was read is what is left of a
            // damaged file, not a change: merging it would undo ours
            Some(theirs)
                if Some(&theirs.bytes) != self.disk.as_ref()
                    && !(theirs.backup
                        && self.last_read.is_some_and(|at| theirs.modified <= at)) =>
            {
                merged = true;
                let later = |ours: Option<SystemTime>| ours.is_some_and(|at| at > theirs.modified);
                merge(
                    &self.base,
                    &self.table,
                    &theirs.table,
                    &Newer {
                        position: later(self.moved_at),
                        rest: later(self.changed_at),
                    },
                )
            }
            _ => self.table.clone(),
        };
        self.complete(&mut out)?;

        let bytes = self.write(&folders, &out)?;
        if let Some(md5) = out.str("partial_md5_checksum") {
            self.folders.remember(&md5, &self.path);
        }
        self.base = out.clone();
        self.table = out;
        self.disk = Some(bytes);
        self.last_read = Some(SystemTime::now());
        self.moved_at = None;
        self.changed_at = None;
        self.dirty = false;
        Ok(if merged {
            Saved::Merged
        } else {
            Saved::Written
        })
    }

    /// What KOReader expects every file to have
    fn complete(&self, out: &mut Table) -> Result<()> {
        out.set("doc_path", Some(self.path.as_str().into()));
        // In Kashkol's store the fingerprint follows a replaced file, so that
        // the book is still known if it is moved after that
        if self.folders.store.is_some() || out.get("partial_md5_checksum").is_none() {
            let md5 = folders::partial_md5(Path::new(&self.path))?;
            set_fingerprint(out, md5);
        }
        let mut summary = out.table("summary").cloned().unwrap_or_default();
        if summary.get("status").is_none() {
            summary.set("status", Some("reading".into()));
            out.set("summary", Some(summary.into()));
        }
        Ok(())
    }

    fn write(&self, folders: &Folders, out: &Table) -> Result<Vec<u8>> {
        let mut failure = None;
        for folder in folders.for_writing(self.folders.preferred) {
            let file = folder.join(folders::file_name(&self.path));
            let bytes = lua::file(&file.to_string_lossy(), out);
            match write_in(folder, &file, &bytes) {
                Ok(()) => return Ok(bytes),
                Err(e) => failure = failure.or(Some(e)),
            }
        }
        Err(failure.unwrap_or_else(|| Error::BookMissing(PathBuf::from(&self.path))))
    }
}

fn write_in(folder: &Path, file: &Path, bytes: &[u8]) -> Result<()> {
    fs::create_dir_all(folder).context("create", folder)?;
    let existing = match safe::read(file, lua::MAX_BYTES)? {
        Some(old) if lua::parse(&old).is_none_or(|t| t.is_empty()) => Existing::SetAside,
        _ => Existing::Backup,
    };
    safe::write(file, bytes, existing)
}

fn position_of(table: &Table) -> Table {
    let mut t = Table::default();
    for name in ["last_xpointer", "last_page", "percent_finished"] {
        t.set(name, table.get(name).cloned());
    }
    t
}

#[cfg(test)]
#[path = "book_tests.rs"]
mod tests;
