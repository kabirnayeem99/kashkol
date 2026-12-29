use super::read::{self, path_inside, CalibreBook, CalibreFormat};
use super::{
    snapshot, ImportOptions, ImportPhase, ImportProgress, ImportProgressFn, ImportReport, SkipKind,
    SkippedItem,
};
use crate::error::{Error, IoContext, Result};
use crate::fsops::{exists, Fingerprint, Staged, Undo, WriteLock};
use crate::library::{now, Library};
use crate::model::CustomColumn;
use crate::store::{self, NewBook};
use book_files::format;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

impl Library {
    pub fn import_calibre(
        &self,
        calibre_folder: PathBuf,
        options: ImportOptions,
        mut progress: ImportProgressFn,
    ) -> Result<ImportReport> {
        let mut report = ImportReport::default();
        let mut tell = |phase, done: usize, total: usize, title: &str| {
            progress(ImportProgress {
                phase,
                done: done as u32,
                total: total as u32,
                title: title.to_owned(),
            })
        };
        if !tell(ImportPhase::ReadingDatabase, 0, 0, "") {
            report.cancelled = true;
            return Ok(report);
        }
        let contents = {
            let snapshot = snapshot::take(&calibre_folder)?;
            read::read(&snapshot.conn, &mut report.skipped)?
        };
        let total = contents.books.len();
        report.books_found = total as u32;
        let columns = self.import_columns(&contents.columns, &mut report)?;
        let mut import = CalibreImport {
            library: self,
            calibre: &calibre_folder,
            options,
            columns,
            report,
        };
        for (done, book) in contents.books.iter().enumerate() {
            if !tell(ImportPhase::CopyingBooks, done, total, &book.details.title) {
                import.report.cancelled = true;
                return Ok(import.report);
            }
            match import.book(book) {
                Ok(()) => {}
                Err(
                    e @ (Error::Io { .. } | Error::FileChanging(_) | Error::InvalidValue { .. }),
                ) => {
                    import.skip(book, None, SkipKind::Failed, e.to_string());
                }
                Err(e) => return Err(e),
            }
        }
        tell(ImportPhase::CopyingBooks, total, total, "");
        Ok(import.report)
    }

    fn import_columns(
        &self,
        columns: &[CustomColumn],
        report: &mut ImportReport,
    ) -> Result<HashMap<String, i64>> {
        let _lock = self.lock()?;
        self.write(|tx| {
            let mut ids = HashMap::new();
            let existing = store::custom_columns(tx)?;
            for column in columns {
                let id = match existing.iter().find(|(_, c)| c.label == column.label) {
                    None => store::insert_custom_column(tx, column)?,
                    Some((id, known))
                        if known.datatype == column.datatype
                            && known.is_multiple == column.is_multiple =>
                    {
                        *id
                    }
                    Some((_, known)) => {
                        report.skipped.push(SkippedItem {
                            calibre_id: 0,
                            title: column.label.clone(),
                            format: None,
                            kind: SkipKind::CustomColumn,
                            reason: format!(
                                "there is a column of this name with another type, {}",
                                known.datatype
                            ),
                        });
                        continue;
                    }
                };
                ids.insert(column.label.clone(), id);
                report.custom_columns += 1;
            }
            Ok(ids)
        })
    }
}

struct CalibreImport<'a> {
    library: &'a Library,
    calibre: &'a Path,
    options: ImportOptions,
    columns: HashMap<String, i64>,
    report: ImportReport,
}

struct Copied {
    format: String,
    staged: Staged,
    print: Fingerprint,
}

#[derive(Clone, Copy, PartialEq)]
enum ImportTarget {
    New,
    Imported(i64),
    Matched(i64),
}

impl ImportTarget {
    fn id(self) -> Option<i64> {
        match self {
            ImportTarget::New => None,
            ImportTarget::Imported(id) | ImportTarget::Matched(id) => Some(id),
        }
    }
}

impl CalibreImport<'_> {
    fn skip(&mut self, book: &CalibreBook, format: Option<&str>, kind: SkipKind, reason: String) {
        self.report.skipped.push(SkippedItem {
            calibre_id: book.id,
            title: book.details.title.clone(),
            format: format.map(str::to_owned),
            kind,
            reason,
        });
    }

    fn book(&mut self, book: &CalibreBook) -> Result<()> {
        let library = self.library;
        let lock = library.lock()?;
        let imported = store::book_id_by(&library.db(), "calibre_uuid", &book.uuid)?;
        let mut target = imported.map_or(ImportTarget::New, ImportTarget::Imported);
        if target == ImportTarget::New && !self.options.include_deleted {
            let deleted = is_deleted(&library.db(), &book.uuid)?;
            if deleted {
                let reason = "deleted in Kashkol after an earlier import".to_owned();
                self.skip(book, None, SkipKind::DeletedInKashkol, reason);
                return Ok(());
            }
        }

        let copies = self.copy_formats(book, &mut target, &lock)?;
        if target == ImportTarget::New && copies.is_empty() {
            let reason = if book.formats.is_empty() {
                "it has no files in calibre"
            } else {
                "none of its files could be imported"
            };
            self.skip(book, None, SkipKind::NoFiles, reason.to_owned());
            return Ok(());
        }
        let files_copied = copies.len() as u32;
        let cover_copied = self.save(book, target, copies)?;
        self.report.files_copied += files_copied;
        self.report.covers_copied += u32::from(cover_copied);
        match target {
            ImportTarget::New => self.report.books_imported += 1,
            ImportTarget::Imported(_) => self.report.books_already_imported += 1,
            ImportTarget::Matched(_) => self.report.books_matched += 1,
        }
        Ok(())
    }

    fn copy_formats(
        &mut self,
        book: &CalibreBook,
        target: &mut ImportTarget,
        lock: &WriteLock,
    ) -> Result<Vec<Copied>> {
        let library = self.library;
        let mut copies: Vec<Copied> = Vec::new();
        for format in &book.formats {
            let name = Some(format.format.as_str());
            if format.format.starts_with("ORIGINAL_") && !self.options.calibre_backup_formats {
                let reason = "a backup calibre made when converting".to_owned();
                self.skip(book, name, SkipKind::OriginalFormat, reason);
                continue;
            }
            let ext = format.format.to_lowercase();
            if !format::is_library_format(ext.strip_prefix("original_").unwrap_or(&ext)) {
                let reason = "not an ebook format Kashkol handles".to_owned();
                self.skip(book, name, SkipKind::UnsupportedFormat, reason);
                continue;
            }
            if self.has_format(*target, &ext)? {
                continue;
            }
            let Some(source) = self.find(book, format)? else {
                let reason = "calibre lists it but the file is not there".to_owned();
                self.skip(book, name, SkipKind::FileMissing, reason);
                continue;
            };
            let copied = Staged::copy_of(&source, &library.tmp_dir())
                .and_then(|staged| Ok((Fingerprint::of(staged.path())?, staged)));
            let (print, mut staged) = match copied {
                Ok(copied) => copied,
                Err(e) => {
                    self.skip(book, name, SkipKind::Failed, e.to_string());
                    continue;
                }
            };
            if copies.iter().any(|c| c.print.sha256 == print.sha256) {
                let reason = "same contents as another format of this book".to_owned();
                self.skip(book, name, SkipKind::Duplicate, reason);
                continue;
            }
            let known = store::file_by_hash(&library.db(), &print.sha256)?;
            if let Some(known) = known {
                let from_calibre = has_calibre_uuid(&library.db(), known.book_id)?;
                if *target == ImportTarget::New && !from_calibre {
                    *target = ImportTarget::Matched(known.book_id);
                }
                if *target != ImportTarget::Matched(known.book_id) {
                    let reason = format!("same contents as {}", known.name);
                    self.skip(book, name, SkipKind::Duplicate, reason);
                } else if known.missing {
                    library.bring_back_missing_file(lock, &known, &mut staged, &print)?;
                    self.report.files_copied += 1;
                }
                continue;
            }
            copies.push(Copied {
                format: ext,
                staged,
                print,
            });
        }
        if let ImportTarget::Matched(_) = target {
            let mut lacking = Vec::new();
            for copy in copies {
                if self.has_format(*target, &copy.format)? {
                    let reason = "the matching book has another file of this format".to_owned();
                    let format = copy.format.to_uppercase();
                    self.skip(book, Some(&format), SkipKind::Duplicate, reason);
                } else {
                    lacking.push(copy);
                }
            }
            copies = lacking;
        }
        Ok(copies)
    }

    fn has_format(&self, target: ImportTarget, ext: &str) -> Result<bool> {
        let Some(id) = target.id() else {
            return Ok(false);
        };
        let files = store::book_files(&self.library.db(), id)?;
        Ok(files.iter().any(|f| f.format == ext))
    }

    fn find(&self, book: &CalibreBook, format: &CalibreFormat) -> Result<Option<PathBuf>> {
        let Some(path) = path_inside(self.calibre, &book.folder, &format.file_name) else {
            return Ok(None);
        };
        if path.is_file() {
            return Ok(Some(path));
        }
        let Some(dir) = path.parent().filter(|dir| dir.is_dir()) else {
            return Ok(None);
        };
        let wanted = format.format.to_lowercase();
        let mut candidates = Vec::new();
        for entry in fs::read_dir(dir).context("read", dir)? {
            let path = entry.context("read", dir)?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let fits = !name.starts_with('.') && format::last_ending(&name).1 == wanted;
            if fits && path.is_file() {
                candidates.push(path);
            }
        }
        candidates.sort();
        Ok(candidates.into_iter().next())
    }

    fn save(
        &mut self,
        book: &CalibreBook,
        target: ImportTarget,
        copies: Vec<Copied>,
    ) -> Result<bool> {
        let library = self.library;
        let current = target.id().map(|id| library.book(id)).transpose()?;
        let (title, authors) = match &current {
            Some(b) => (&b.title, &b.authors),
            None => (&book.details.title, &book.details.authors),
        };
        let mut undo = Undo::default();
        let mut files = Vec::new();
        for mut copy in copies {
            let name = library.put_in_folder(
                &mut copy.staged,
                &copy.print,
                &copy.format,
                title,
                authors,
                target.id(),
                &mut undo,
            )?;
            let print = library.after_put(&name, &copy.print)?;
            files.push((name, print));
        }

        let uuid = match &current {
            Some(b) => b.uuid.clone(),
            None => self.uuid_for(book)?,
        };
        let wants_cover = match (&current, target) {
            (_, ImportTarget::Imported(_)) => false,
            (Some(b), _) => b.cover.is_none(),
            (None, _) => true,
        };
        let cover = if wants_cover {
            self.cover(book, &uuid, &mut undo)?
        } else {
            None
        };

        let columns = &self.columns;
        library.write(|tx| {
            let id = match target {
                ImportTarget::New => store::insert_book(
                    tx,
                    &NewBook {
                        uuid: &uuid,
                        calibre_uuid: Some(&book.uuid),
                        details: &book.details,
                        cover: cover.as_deref(),
                        added_at: book.added_at.unwrap_or_else(now),
                    },
                )?,
                ImportTarget::Imported(id) => id,
                ImportTarget::Matched(id) => {
                    let mut details = store::read_details(tx, id)?;
                    details.fill_from(book.details.clone());
                    store::write_details(tx, id, &details, now())?;
                    tx.execute(
                        "UPDATE books SET calibre_uuid = ?2, cover = coalesce(cover, ?3)
                         WHERE id = ?1",
                        params![id, book.uuid, cover],
                    )?;
                    id
                }
            };
            for (name, print) in &files {
                store::insert_file(tx, id, name, print)?;
            }
            if let ImportTarget::Imported(_) = target {
                if !files.is_empty() {
                    store::touch(tx, id, now())?;
                }
                return Ok(());
            }
            let taken: HashSet<&String> = current.iter().flat_map(|b| b.custom.keys()).collect();
            for (label, value) in &book.custom {
                if let Some(column) = columns.get(label).filter(|_| !taken.contains(label)) {
                    store::set_custom_value(tx, id, *column, Some(value))?;
                }
            }
            tx.execute(
                "DELETE FROM deleted_calibre_books WHERE calibre_uuid = ?1",
                [&book.uuid],
            )?;
            Ok(())
        })?;
        undo.keep();
        Ok(cover.is_some())
    }

    fn uuid_for(&self, book: &CalibreBook) -> Result<String> {
        let valid = Uuid::parse_str(&book.uuid).is_ok();
        if valid && store::book_id_by(&self.library.db(), "uuid", &book.uuid)?.is_none() {
            return Ok(book.uuid.clone());
        }
        Ok(Uuid::new_v4().to_string())
    }

    fn cover(&mut self, book: &CalibreBook, uuid: &str, undo: &mut Undo) -> Result<Option<String>> {
        if !book.has_cover {
            return Ok(None);
        }
        let read = match path_inside(self.calibre, &book.folder, "cover.jpg") {
            Some(path) if exists(&path)? => fs::read(&path).context("read", &path),
            _ => Err(Error::invalid("cover", "the file is not there")),
        };
        let stored = read.and_then(|image| self.library.store_cover(uuid, &image, undo));
        match stored {
            Ok(name) => Ok(Some(name)),
            Err(e) => {
                self.skip(book, None, SkipKind::Cover, e.to_string());
                Ok(None)
            }
        }
    }
}

fn is_deleted(conn: &Connection, calibre_uuid: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM deleted_calibre_books WHERE calibre_uuid = ?1")?
        .query_row([calibre_uuid], |_| Ok(()))
        .optional()?
        .is_some())
}

fn has_calibre_uuid(conn: &Connection, book_id: i64) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT calibre_uuid IS NOT NULL FROM books WHERE id = ?1")?
        .query_row([book_id], |r| r.get(0))?)
}
