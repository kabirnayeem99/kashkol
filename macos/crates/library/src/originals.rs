use crate::error::{Error, IoContext, Result};
use crate::fsops::{self, Fingerprint, Staged, Undo};
use crate::library::{file_name, now, Library};
use crate::model::Book;
use crate::store::{self, FileRow};
use book_files::format;
use rusqlite::Transaction;
use std::fs;
use std::path::PathBuf;

impl Library {
    pub fn replace_file(&self, file_id: i64, new_contents: PathBuf) -> Result<Book> {
        let _lock = self.lock()?;
        let file = store::file_by_id(&self.db(), file_id)?;
        let new_name = file_name(&new_contents)?;
        if !format::is_noted_as(&new_name, &file.format) {
            return Err(Error::WrongFormat {
                expected: file.format,
                found: format::format_of(&new_name),
            });
        }
        let staged = Staged::copy_of(&new_contents, &self.tmp_dir())?;
        let print = Fingerprint::of(staged.path())?;
        let mut old = Staged::copy_of(&self.root().join(&file.name), &self.tmp_dir())?;
        let old_hash = Fingerprint::of(old.path())?.sha256;
        if print.sha256 == old_hash {
            return self.book(file.book_id);
        }
        if file.original.is_some() {
            return self.replace_contents(&file, staged, &print, |_| Ok(()));
        }

        // Kept and recorded before the file changes, so that a crash in between
        // can't separate a replaced file from its original
        let kept_name = format!("{file_id}-{old_hash}.{}", file.format);
        let kept = self.originals_dir().join(&kept_name);
        old.place(&kept)?;
        fsops::sync(&self.originals_dir())?;
        self.write(|tx| store::set_original(tx, file_id, Some((&kept_name, &old_hash))))?;
        let result = self.replace_contents(&file, staged, &print, |_| Ok(()));
        if result.is_err() {
            let forgotten = self.write(|tx| store::set_original(tx, file_id, None));
            if forgotten.is_ok() {
                let _ = fs::remove_file(&kept);
            }
        }
        result
    }

    pub fn restore_original(&self, file_id: i64) -> Result<Book> {
        let _lock = self.lock()?;
        let file = store::file_by_id(&self.db(), file_id)?;
        let Some(name) = &file.original else {
            return Err(Error::NoOriginal(file_id));
        };
        let kept = self.originals_dir().join(name);
        let staged = Staged::copy_of(&kept, &self.tmp_dir())?;
        let print = Fingerprint::of(staged.path())?;
        let book = self.replace_contents(&file, staged, &print, |tx| {
            store::set_original(tx, file_id, None)
        })?;
        fs::remove_file(&kept).context("remove", &kept)?;
        Ok(book)
    }

    fn replace_contents(
        &self,
        file: &FileRow,
        mut staged: Staged,
        print: &Fingerprint,
        also: impl FnOnce(&Transaction) -> Result<()>,
    ) -> Result<Book> {
        let target = self.root().join(&file.name);
        let mut undo = Undo::default();
        if fsops::exists(&target)? {
            let old = Staged::copy_of(&target, &self.tmp_dir())?;
            undo.put_back(old, target.clone());
        } else {
            undo.remove(target.clone());
        }
        staged.place_over(&target)?;
        let print = self.after_put(&file.name, print)?;
        self.write(|tx| {
            store::update_file(tx, file.id, &file.name, &print)?;
            store::touch(tx, file.book_id, now())?;
            also(tx)
        })?;
        undo.keep();
        self.book(file.book_id)
    }
}
