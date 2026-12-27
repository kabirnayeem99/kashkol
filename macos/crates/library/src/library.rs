use crate::epub;
use crate::error::{Error, IoContext, Result};
use crate::fsops::{self, Fingerprint, Staged, Undo, WriteLock};
use crate::fulltext;
use crate::model::{
    date_prefix, AddKind, AddOutcome, Book, BookUpdate, CustomColumn, CustomValue, DeletedBook,
    Facet, FacetCount, Metadata, RescanReport, SearchPage, SearchQuery,
};
use crate::store::{self, FileRow, NewBook};
use crate::{names, rescan, schema, search};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const DATA_DIR: &str = ".library";

pub(crate) fn covers_dir(root: &Path) -> PathBuf {
    root.join(DATA_DIR).join("covers")
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[derive(Clone)]
pub struct Library {
    inner: Arc<Inner>,
}

struct Inner {
    root: PathBuf,
    db: Mutex<Connection>,
    untracked: Mutex<HashMap<String, Fingerprint>>,
    search: fulltext::Index,
}

impl Library {
    pub fn create(folder: PathBuf) -> Result<Library> {
        refuse_calibre(&folder)?;
        if folder.join(DATA_DIR).join("library.db").exists() {
            return Err(Error::AlreadyALibrary(folder));
        }
        let data = folder.join(DATA_DIR);
        fs::create_dir_all(&data).context("create", &data)?;
        Self::open_in(folder)
    }

    pub fn open(folder: PathBuf) -> Result<Library> {
        refuse_calibre(&folder)?;
        if !folder.join(DATA_DIR).join("library.db").is_file() {
            return Err(Error::NotALibrary(folder));
        }
        Self::open_in(folder)
    }

    fn open_in(folder: PathBuf) -> Result<Library> {
        let root = folder.canonicalize().context("open", &folder)?;
        refuse_calibre(&root)?;
        let data = root.join(DATA_DIR);
        for name in ["covers", "originals", "tmp", "trash"] {
            let dir = data.join(name);
            fs::create_dir_all(&dir).context("create", &dir)?;
        }
        let _lock = WriteLock::acquire(&data.join("lock"))?;
        // Only the holder of the lock uses this folder, so anything in it was
        // left by a crash
        let tmp = data.join("tmp");
        for entry in fs::read_dir(&tmp).context("read", &tmp)? {
            let path = entry.context("read", &tmp)?.path();
            fs::remove_file(&path).context("remove", &path)?;
        }
        let mut db = Connection::open(data.join("library.db"))?;
        schema::configure(&db)?;
        schema::migrate(&mut db)?;
        Ok(Library {
            inner: Arc::new(Inner {
                root,
                db: Mutex::new(db),
                untracked: Mutex::default(),
                search: fulltext::Index::default(),
            }),
        })
    }

    pub fn folder(&self) -> PathBuf {
        self.inner.root.clone()
    }

    /// Made with the library and never changes, for devices that remember
    /// which library they were connected to
    pub fn uuid(&self) -> Result<String> {
        let db = self.db();
        Ok(db.query_row(
            "SELECT value FROM meta WHERE key = 'library_uuid'",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn book(&self, id: i64) -> Result<Book> {
        store::read_book(&self.db(), self.root(), id)
    }

    pub fn book_by_uuid(&self, uuid: String) -> Result<Option<Book>> {
        let db = self.db();
        store::book_id_by(&db, "uuid", &uuid)?
            .map(|id| store::read_book(&db, self.root(), id))
            .transpose()
    }

    pub fn book_by_file_name(&self, name: String) -> Result<Option<Book>> {
        let db = self.db();
        store::file_by_name(&db, &name)?
            .map(|file| store::read_book(&db, self.root(), file.book_id))
            .transpose()
    }

    pub fn book_by_title(&self, title: &str, authors: &[String]) -> Result<Option<Book>> {
        let db = self.db();
        search::by_title(&db, title, authors)?
            .map(|id| store::read_book(&db, self.root(), id))
            .transpose()
    }

    pub fn search(&self, query: SearchQuery) -> Result<SearchPage> {
        search::run(&self.db(), self.root(), &query)
    }

    /// The books that have exactly this author, tag, series or language
    pub fn books_with(&self, facet: Facet, value: &str, query: SearchQuery) -> Result<SearchPage> {
        search::with(&self.db(), self.root(), &query, Some((facet, value)))
    }

    pub fn facet(&self, facet: Facet) -> Result<Vec<FacetCount>> {
        search::facet(&self.db(), facet)
    }

    pub fn duplicates(&self) -> Result<Vec<Vec<i64>>> {
        search::duplicates(&self.db())
    }

    pub fn custom_columns(&self) -> Result<Vec<CustomColumn>> {
        let columns = store::custom_columns(&self.db())?;
        Ok(columns.into_iter().map(|(_, column)| column).collect())
    }

    pub fn add(&self, file: PathBuf) -> Result<AddOutcome> {
        let lock = self.lock()?;
        self.add_to(&lock, file, None)
    }

    pub fn add_format(&self, book_id: i64, file: PathBuf) -> Result<AddOutcome> {
        let lock = self.lock()?;
        self.book(book_id)?;
        self.add_to(&lock, file, Some(book_id))
    }

    fn add_to(&self, lock: &WriteLock, file: PathBuf, book: Option<i64>) -> Result<AddOutcome> {
        let name = file_name(&file)?;
        let (stem, format) = names::split_ext(&name);
        if !names::is_book_format(&format) {
            return Err(Error::UnsupportedFormat(file));
        }
        let of_same_format = match book {
            Some(id) => {
                let files = store::book_files(&self.db(), id)?;
                files.into_iter().find(|f| f.format == format)
            }
            None => None,
        };
        let format_exists = |book_id| Error::FormatExists {
            book_id,
            format: format.clone(),
        };
        if let Some(taken) = of_same_format.as_ref().filter(|f| !f.missing) {
            return Err(format_exists(taken.book_id));
        }

        let parent = file.parent().and_then(|p| p.canonicalize().ok());
        let in_library = parent.as_deref() == Some(self.root());
        let mut staged = None;
        let print = if in_library {
            Fingerprint::of(&file)?
        } else {
            let copy = staged.insert(Staged::copy_of(&file, &self.tmp_dir())?);
            Fingerprint::of(copy.path())?
        };
        if let Some(taken) = of_same_format {
            let known = store::file_by_hash(&self.db(), &print.sha256)?;
            if known.is_none_or(|k| k.id != taken.id) {
                return Err(format_exists(taken.book_id));
            }
        }
        let Some(mut staged) = staged else {
            return self.adopt(lock, &name, &print, book);
        };

        let by_hash = store::file_by_hash(&self.db(), &print.sha256)?;
        if let Some(known) = by_hash {
            if self.is_gone(&known)? {
                return self.restore(lock, &known, &mut staged, &print);
            }
            return Ok(AddOutcome {
                book_id: known.book_id,
                kind: AddKind::Duplicate,
                file_name: known.name,
                warning: None,
            });
        }

        let details = describe(staged.path(), stem, &format);
        let mut undo = Undo::default();
        let existing = match book {
            Some(id) => Some(id),
            None => self.book_lacking_format(&details.meta, &format)?,
        };
        let (title, authors) = match existing {
            Some(id) => {
                let meta = store::read_metadata(&self.db(), id)?;
                (meta.title, meta.authors)
            }
            None => (details.meta.title.clone(), details.meta.authors.clone()),
        };
        let placed = self.place(
            &mut staged,
            &print,
            &format,
            &title,
            &authors,
            existing,
            &mut undo,
        )?;
        let outcome = self.record(&placed, &print, details, existing)?;
        undo.keep();
        Ok(outcome)
    }

    fn is_gone(&self, file: &FileRow) -> Result<bool> {
        Ok(file.missing || !fsops::exists(&self.root().join(&file.name))?)
    }

    pub(crate) fn adopt(
        &self,
        _lock: &WriteLock,
        name: &str,
        print: &Fingerprint,
        book: Option<i64>,
    ) -> Result<AddOutcome> {
        let by_name = store::file_by_name(&self.db(), name)?;
        if let Some(known) = by_name {
            if known.missing || known.print.sha256 != print.sha256 {
                self.write(|tx| store::update_file(tx, known.id, name, print))?;
            }
            return Ok(AddOutcome {
                book_id: known.book_id,
                kind: if known.missing {
                    AddKind::Restored
                } else {
                    AddKind::Duplicate
                },
                file_name: name.to_owned(),
                warning: None,
            });
        }
        let by_hash = store::file_by_hash(&self.db(), &print.sha256)?;
        if let Some(known) = by_hash {
            let (kind, file_name) = if self.is_gone(&known)? {
                self.write(|tx| store::update_file(tx, known.id, name, print))?;
                (AddKind::Restored, name.to_owned())
            } else {
                (AddKind::Duplicate, known.name)
            };
            return Ok(AddOutcome {
                book_id: known.book_id,
                kind,
                file_name,
                warning: None,
            });
        }
        let (stem, format) = names::split_ext(name);
        let details = describe(&self.root().join(name), stem, &format);
        let same_stem = store::files_by_stem(&self.db(), name)?;
        let existing = match (book, same_stem.first()) {
            (Some(id), _) => Some(id),
            (None, Some(sibling)) if same_stem.iter().all(|f| f.format != format) => {
                Some(sibling.book_id)
            }
            _ => self.book_lacking_format(&details.meta, &format)?,
        };
        self.record(name, print, details, existing)
    }

    pub(crate) fn restore(
        &self,
        _lock: &WriteLock,
        known: &FileRow,
        staged: &mut Staged,
        print: &Fingerprint,
    ) -> Result<AddOutcome> {
        let mut undo = Undo::default();
        let old = self.root().join(&known.name);
        let name = if staged.place(&old)? {
            undo.remove(old);
            known.name.clone()
        } else {
            let meta = store::read_metadata(&self.db(), known.book_id)?;
            self.place(
                staged,
                print,
                &known.format,
                &meta.title,
                &meta.authors,
                Some(known.book_id),
                &mut undo,
            )?
        };
        let print = self.after_placing(&name, print)?;
        self.write(|tx| store::update_file(tx, known.id, &name, &print))?;
        undo.keep();
        Ok(AddOutcome {
            book_id: known.book_id,
            kind: AddKind::Restored,
            file_name: name,
            warning: None,
        })
    }

    fn book_lacking_format(&self, meta: &Metadata, format: &str) -> Result<Option<i64>> {
        if meta.authors.is_empty() {
            return Ok(None);
        }
        search::same_book(&self.db(), meta, format)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn place(
        &self,
        staged: &mut Staged,
        print: &Fingerprint,
        format: &str,
        title: &str,
        authors: &[String],
        book: Option<i64>,
        undo: &mut Undo,
    ) -> Result<String> {
        let on_disk = self.names_on_disk()?;
        for copy in 1.. {
            let stem = names::book_stem(title, authors, format, copy);
            let name = format!("{stem}.{format}");
            if self.stem_belongs_to_another(&name, book)? {
                continue;
            }
            let target = self.root().join(&name);
            if on_disk.contains(&names::key(&name)) {
                let untracked = store::file_by_name(&self.db(), &name)?.is_none();
                let same = || Fingerprint::of(&target).map(|p| p.sha256 == print.sha256);
                if untracked && same()? {
                    return Ok(name);
                }
                continue;
            }
            if staged.place(&target)? {
                undo.remove(target);
                return Ok(name);
            }
        }
        Err(Error::invalid("title", "no free file name"))
    }

    /// Files of different books never share a stem, so that the stem tells
    /// which formats belong together
    fn stem_belongs_to_another(&self, name: &str, book: Option<i64>) -> Result<bool> {
        let files = store::files_by_stem(&self.db(), name)?;
        Ok(files
            .iter()
            .any(|f| Some(f.book_id) != book || (f.missing && f.key == names::key(name))))
    }

    fn names_on_disk(&self) -> Result<HashSet<String>> {
        let entries = fs::read_dir(self.root()).context("read", self.root())?;
        entries
            .map(|entry| {
                let entry = entry.context("read", self.root())?;
                Ok(names::key(&entry.file_name().to_string_lossy()))
            })
            .collect()
    }

    /// Makes the new name durable. A move can change the time stamp that the
    /// next rescan compares with.
    pub(crate) fn after_placing(&self, name: &str, print: &Fingerprint) -> Result<Fingerprint> {
        fsops::sync(self.root())?;
        Ok(Fingerprint {
            sha256: print.sha256.clone(),
            stamp: fsops::Stamp::of(&self.root().join(name))?,
        })
    }

    fn record(
        &self,
        name: &str,
        print: &Fingerprint,
        details: Details,
        existing: Option<i64>,
    ) -> Result<AddOutcome> {
        let print = self.after_placing(name, print)?;
        let mut warning = details.warning;
        let (book_id, kind) = match existing {
            Some(id) => {
                self.write(|tx| {
                    store::insert_file(tx, id, name, &print)?;
                    store::touch(tx, id, now())
                })?;
                (id, AddKind::NewFormat)
            }
            None => {
                let uuid = Uuid::new_v4().to_string();
                let mut undo = Undo::default();
                let cover = match details.cover {
                    Some(bytes) => match self.store_cover(&uuid, &bytes, &mut undo) {
                        Ok(cover) => Some(cover),
                        Err(e @ Error::InvalidValue { .. }) => {
                            warning.get_or_insert(e.to_string());
                            None
                        }
                        Err(e) => return Err(e),
                    },
                    None => None,
                };
                let id = self.write(|tx| {
                    let id = store::insert_book(
                        tx,
                        &NewBook {
                            uuid: &uuid,
                            calibre_uuid: None,
                            meta: &details.meta,
                            cover: cover.as_deref(),
                            added_at: now(),
                        },
                    )?;
                    store::insert_file(tx, id, name, &print)?;
                    Ok(id)
                })?;
                undo.keep();
                (id, AddKind::NewBook)
            }
        };
        Ok(AddOutcome {
            book_id,
            kind,
            file_name: name.to_owned(),
            warning,
        })
    }

    pub fn rescan(&self) -> Result<RescanReport> {
        rescan::run(self)
    }

    pub fn update(&self, id: i64, update: BookUpdate) -> Result<Book> {
        let _lock = self.lock()?;
        let before = store::read_metadata(&self.db(), id)?;
        let meta = apply(before.clone(), update)?;
        let mut undo = Undo::default();
        let mut renamed = Vec::new();
        if meta.title != before.title || meta.authors != before.authors {
            renamed = self.rename_files(id, &meta, &mut undo)?;
        }
        self.write(|tx| {
            store::write_metadata(tx, id, &meta, now())?;
            for (file, name) in &renamed {
                store::release_name(tx, file.id)?;
                store::update_file(tx, file.id, name, &file.print)?;
            }
            Ok(())
        })?;
        undo.keep();
        self.book(id)
    }

    fn rename_files(
        &self,
        id: i64,
        meta: &Metadata,
        undo: &mut Undo,
    ) -> Result<Vec<(FileRow, String)>> {
        let mut files = store::book_files(&self.db(), id)?;
        files.retain(|f| !f.missing);
        let Some(longest) = files.iter().map(|f| &f.format).max_by_key(|f| f.len()) else {
            return Ok(Vec::new());
        };
        let own: HashSet<&str> = files.iter().map(|f| f.key.as_str()).collect();
        let on_disk = self.names_on_disk()?;
        let mut stem = String::new();
        for copy in 1.. {
            stem = names::book_stem(&meta.title, &meta.authors, longest, copy);
            let mut free = true;
            for file in &files {
                let name = format!("{stem}.{}", file.format);
                let key = names::key(&name);
                let taken = on_disk.contains(&key) && !own.contains(key.as_str());
                free &= !taken && !self.stem_belongs_to_another(&name, Some(id))?;
            }
            if free {
                break;
            }
        }
        let mut renamed: Vec<(FileRow, String)> = Vec::new();
        for file in files {
            let name = format!("{stem}.{}", file.format);
            if name == file.name {
                continue;
            }
            let (from, to) = (self.root().join(&file.name), self.root().join(&name));
            if names::key(&name) == file.key {
                fs::rename(&from, &to).context("rename", &from)?;
            } else if !fsops::rename_new(&from, &to)? {
                return Err(Error::Io {
                    action: "rename".to_owned(),
                    path: from,
                    source: std::io::ErrorKind::AlreadyExists.into(),
                });
            }
            undo.move_back(to, from);
            renamed.push((file, name));
        }
        if !renamed.is_empty() {
            fsops::sync(self.root())?;
        }
        Ok(renamed)
    }

    pub fn set_cover(&self, id: i64, image: Option<Vec<u8>>) -> Result<Book> {
        let _lock = self.lock()?;
        let before = self.book(id)?;
        let mut undo = Undo::default();
        let cover = image
            .map(|bytes| self.store_cover(&before.uuid, &bytes, &mut undo))
            .transpose()?;
        self.write(|tx| {
            tx.execute(
                "UPDATE books SET cover = ?2 WHERE id = ?1",
                rusqlite::params![id, cover],
            )?;
            store::touch(tx, id, now())
        })?;
        undo.keep();
        let after = self.book(id)?;
        if let Some(old) = before.cover.filter(|old| after.cover.as_ref() != Some(old)) {
            if fsops::exists(&old)? {
                let folder = self.new_trash_folder(&before.uuid)?;
                fsops::rename_new(&old, &folder.join(file_name(&old)?))?;
            }
        }
        Ok(after)
    }

    /// Writes a cover file and returns its name. The name depends on the
    /// contents, so a new cover never overwrites the one the database refers to.
    pub(crate) fn store_cover(&self, uuid: &str, image: &[u8], undo: &mut Undo) -> Result<String> {
        use sha2::{Digest, Sha256};
        let ext = match image {
            [0xFF, 0xD8, 0xFF, ..] => "jpg",
            [0x89, b'P', b'N', b'G', ..] => "png",
            [b'G', b'I', b'F', b'8', ..] => "gif",
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
            _ => {
                return Err(Error::invalid(
                    "cover",
                    "not a JPEG, PNG, GIF or WebP image",
                ))
            }
        };
        let hash = fsops::hex(&Sha256::digest(image)[..6]);
        let name = format!("{uuid}-{hash}.{ext}");
        let dir = covers_dir(self.root());
        let target = dir.join(&name);
        if Staged::containing(image, &self.tmp_dir())?.place(&target)? {
            undo.remove(target);
        }
        fsops::sync(&dir)?;
        Ok(name)
    }

    pub fn set_custom_value(
        &self,
        id: i64,
        label: String,
        value: Option<CustomValue>,
    ) -> Result<Book> {
        let _lock = self.lock()?;
        let columns = store::custom_columns(&self.db())?;
        let (column_id, column) = columns
            .into_iter()
            .find(|(_, c)| c.label == label)
            .ok_or(Error::ColumnNotFound(label))?;
        if let Some(value) = &value {
            check_custom_value(&column, value)?;
        }
        self.write(|tx| {
            store::touch(tx, id, now())?;
            store::set_custom_value(tx, id, column_id, value.as_ref())
        })?;
        self.book(id)
    }

    pub fn set_statistics(&self, id: i64, pages: Option<u32>, words: Option<u64>) -> Result<Book> {
        let _lock = self.lock()?;
        self.write(|tx| {
            store::touch(tx, id, now())?;
            tx.execute(
                "UPDATE books SET pages = ?2, words = ?3 WHERE id = ?1",
                rusqlite::params![id, pages, words],
            )?;
            Ok(())
        })?;
        self.book(id)
    }

    pub fn delete(&self, id: i64) -> Result<DeletedBook> {
        let _lock = self.lock()?;
        let book = self.book(id)?;
        let highlights = store::read_highlights(&self.db(), id)?;
        let places = store::all_places(&self.db(), id)?;
        let folder = self.new_trash_folder(&book.uuid)?;
        let record =
            serde_json::json!({ "book": book, "highlights": highlights, "places": places });
        let json =
            serde_json::to_vec_pretty(&record).map_err(|e| Error::DamagedData(e.to_string()))?;
        Staged::containing(&json, &self.tmp_dir())?.place(&folder.join("book.json"))?;

        let mut undo = Undo::default();
        let mut moves = Vec::new();
        for from in book.files.iter().map(|f| &f.path).chain(&book.cover) {
            moves.push((from.clone(), folder.join(file_name(from)?)));
        }
        let kept = folder.join("originals");
        for file in store::book_files(&self.db(), id)? {
            if let Some(original) = &file.original {
                if moves.iter().all(|(_, to)| to.parent() != Some(&kept)) {
                    fs::create_dir(&kept).context("create", &kept)?;
                }
                moves.push((self.originals_dir().join(original), kept.join(&file.name)));
            }
        }
        for (from, to) in moves {
            if !fsops::exists(&from)? {
                continue;
            }
            if fsops::rename_new(&from, &to)? {
                undo.move_back(to, from);
            } else {
                return Err(Error::Io {
                    action: "move to the trash".to_owned(),
                    path: from,
                    source: std::io::ErrorKind::AlreadyExists.into(),
                });
            }
        }
        if fsops::exists(&kept)? {
            fsops::sync(&kept)?;
        }
        fsops::sync(&folder)?;
        fsops::sync(self.root())?;
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO deleted_calibre_books (calibre_uuid, deleted_at)
                 SELECT calibre_uuid, ?2 FROM books WHERE id = ?1 AND calibre_uuid IS NOT NULL",
                [id, now()],
            )?;
            tx.execute("DELETE FROM books WHERE id = ?1", [id])?;
            Ok(())
        })?;
        undo.keep();
        Ok(DeletedBook {
            book_id: id,
            title: book.title,
            trash_folder: folder,
        })
    }

    fn new_trash_folder(&self, uuid: &str) -> Result<PathBuf> {
        let trash = self.data_dir().join("trash");
        for n in 0.. {
            let folder = trash.join(format!("{}-{n}-{uuid}", now()));
            match fs::create_dir(&folder) {
                Ok(()) => {
                    fsops::sync(&trash)?;
                    return Ok(folder);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e).context("create", &folder),
            }
        }
        Err(Error::Busy)
    }

    pub(crate) fn search_index(&self) -> &fulltext::Index {
        &self.inner.search
    }

    pub(crate) fn root(&self) -> &Path {
        &self.inner.root
    }

    pub(crate) fn data_dir(&self) -> PathBuf {
        self.root().join(DATA_DIR)
    }

    pub(crate) fn tmp_dir(&self) -> PathBuf {
        self.data_dir().join("tmp")
    }

    pub(crate) fn originals_dir(&self) -> PathBuf {
        self.data_dir().join("originals")
    }

    pub(crate) fn lock(&self) -> Result<WriteLock> {
        WriteLock::acquire(&self.data_dir().join("lock"))
    }

    pub(crate) fn db(&self) -> MutexGuard<'_, Connection> {
        self.inner.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn untracked(&self) -> MutexGuard<'_, HashMap<String, Fingerprint>> {
        self.inner
            .untracked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn write<T>(&self, work: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut db = self.db();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = work(&tx)?;
        tx.commit()?;
        Ok(value)
    }
}

/// Kashkol must never write into a calibre library, whatever folder it is
/// given. Links are followed, also when the last part does not exist yet.
fn refuse_calibre(folder: &Path) -> Result<()> {
    let absolute = std::path::absolute(folder).context("open", folder)?;
    let real = absolute.ancestors().find_map(|dir| dir.canonicalize().ok());
    let found = absolute
        .ancestors()
        .chain(real.iter().flat_map(|dir| dir.ancestors()))
        .find(|dir| dir.join("metadata.db").exists());
    match found {
        Some(dir) => Err(Error::InsideCalibreLibrary(dir.to_owned())),
        None => Ok(()),
    }
}

pub(crate) fn file_name(path: &Path) -> Result<String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| Error::UnsupportedFormat(path.to_owned()))
}

struct Details {
    meta: Metadata,
    cover: Option<Vec<u8>>,
    warning: Option<String>,
}

fn describe(path: &Path, stem: &str, format: &str) -> Details {
    let (title, authors) = names::parse_stem(stem);
    let mut from_name = Metadata {
        title,
        authors,
        ..Metadata::default()
    };
    from_name.tidy();
    if from_name.title.is_empty() {
        from_name.title = "Untitled".to_owned();
    }
    if !matches!(format, "epub" | "kepub") {
        return Details {
            meta: from_name,
            cover: None,
            warning: None,
        };
    }
    match epub::read(path) {
        Ok(info) => {
            let mut meta = info.meta;
            meta.fill_from(from_name);
            Details {
                meta,
                cover: info.cover,
                warning: info.cover_problem.map(|e| format!("no cover: {e}")),
            }
        }
        Err(e) => Details {
            meta: from_name,
            cover: None,
            warning: Some(format!("metadata taken from the file name: {e}")),
        },
    }
}

fn apply(mut meta: Metadata, update: BookUpdate) -> Result<Metadata> {
    fn set<T>(field: &mut T, value: Option<T>) {
        if let Some(value) = value {
            *field = value;
        }
    }
    if update.rating.is_some_and(|r| r > 10) {
        return Err(Error::invalid("rating", "must be from 0 to 10 half stars"));
    }
    if update.series_index.is_some_and(|i| !i.is_finite()) {
        return Err(Error::invalid("series index", "must be a number"));
    }
    if let Some(date) = update.pubdate.as_deref().map(str::trim) {
        if !date.is_empty() && date_prefix(date).as_deref() != Some(date) {
            return Err(Error::invalid(
                "pubdate",
                "must be YYYY, YYYY-MM or YYYY-MM-DD",
            ));
        }
    }
    set(&mut meta.title, update.title);
    set(&mut meta.authors, update.authors);
    set(&mut meta.tags, update.tags);
    set(&mut meta.languages, update.languages);
    set(&mut meta.identifiers, update.identifiers);
    set(&mut meta.series, update.series.map(Some));
    set(&mut meta.series_index, update.series_index.map(Some));
    set(&mut meta.rating, update.rating.map(Some));
    set(&mut meta.publisher, update.publisher.map(Some));
    set(&mut meta.pubdate, update.pubdate.map(Some));
    set(&mut meta.description, update.description.map(Some));
    meta.tidy();
    if meta.title.is_empty() {
        return Err(Error::invalid("title", "can't be empty"));
    }
    Ok(meta)
}

fn check_custom_value(column: &CustomColumn, value: &CustomValue) -> Result<()> {
    let fits = match (column.datatype.as_str(), value) {
        ("text", CustomValue::List(_)) => column.is_multiple,
        ("text", CustomValue::Text(_)) => !column.is_multiple,
        ("comments" | "enumeration", CustomValue::Text(_))
        | ("int", CustomValue::Integer(_))
        | ("bool", CustomValue::Bool(_))
        | ("series", CustomValue::Series { .. }) => true,
        ("float", CustomValue::Float(f)) => f.is_finite(),
        ("rating", CustomValue::Integer(r)) => (0..=10).contains(r),
        ("datetime", CustomValue::Date(d)) => date_prefix(d).is_some(),
        _ => false,
    };
    if fits {
        Ok(())
    } else {
        Err(Error::invalid(
            &column.label,
            format!(
                "the value does not fit a column of type {}",
                column.datatype
            ),
        ))
    }
}
