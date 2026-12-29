//! Writing the library's cover and details into the EPUB files themselves, so
//! that other reading apps see them without any file beside the book.

use crate::tools::{find_file, lock, TempFolder};
use crate::{BookTools, Error, Result};
use kashkol_epub::{write_details, EpubDetails, EpubError, NewCover};
use kashkol_library::{Book, SearchQuery};
use kashkol_tools::{convert_cover, cover_for_epub, cover_to_keep};
use serde::Serialize;
use std::fs;

/// What was, or in a dry run would be, written into one book.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WrittenDetails {
    pub book_id: i64,
    pub title: String,
    pub changes: Vec<String>,
    pub warnings: Vec<String>,
    /// Size of the first original that is kept from now on, and so of the disk
    /// space the change costs
    pub original_bytes: u64,
}

/// A book whose file could not be written. The library keeps the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteProblem {
    pub book_id: i64,
    pub title: String,
    pub reason: String,
}

/// Why a file could not be written, in plain words, and whether trying again
/// later can help.
pub fn write_problem(error: &Error) -> (String, bool) {
    use kashkol_library::Error as Library;
    let said = error.to_string();
    let has = |part: &str| said.contains(part);
    let (reason, again) = match error {
        Error::Epub(EpubError::DrmProtected { .. }) => (
            "It is copy protected, so its file was left as it is.",
            false,
        ),
        Error::Epub(
            EpubError::InvalidEpub { .. }
            | EpubError::NotAZip { .. }
            | EpubError::CorruptFile { .. }
            | EpubError::UnsafePath { .. }
            | EpubError::TooLarge { .. },
        ) => return (format!("Its file was left as it is: {said}."), false),
        Error::ReadOnly(_) => ("Its file is read-only.", true),
        Error::Library(Library::Busy) => ("The library was busy.", true),
        Error::Library(Library::FileChanging(_)) => {
            ("Another program is writing to its file.", true)
        }
        _ if has("No space left") || has("disk is full") => ("The disk is full.", true),
        _ if has("Permission denied") || has("not permitted") || has("Read-only file") => (
            "Its file or folder cannot be written to. It may be locked or read-only.",
            true,
        ),
        _ => return (format!("Its file could not be written: {said}."), true),
    };
    (reason.into(), again)
}

fn details(book: &Book) -> EpubDetails {
    EpubDetails {
        title: book.title.clone(),
        authors: book.authors.clone(),
        series: book.series.clone(),
        series_index: book.series_index,
        description: book.description.clone(),
        tags: book.tags.clone(),
        languages: book.languages.clone(),
        publisher: book.publisher.clone(),
        date: book.pubdate.clone(),
    }
}

impl BookTools {
    /// Writes a book's cover and details into its EPUB, or with `write` false
    /// only says what would change. The first original is kept in the library.
    /// None if the book has no EPUB.
    ///
    /// Places and highlights stay: no text and no page of the book changes.
    pub fn write_details_into_book(
        &self,
        book_id: i64,
        write: bool,
    ) -> Result<Option<WrittenDetails>> {
        if !write {
            return self.write_into_file(book_id, false);
        }
        let _writing = lock(&self.writing);
        // Before reading the book, so that an edit made from now on stays marked
        lock(&self.marked).remove(&book_id);
        let done = self.write_into_file(book_id, true);
        if done.as_ref().is_err_and(|e| write_problem(e).1) {
            lock(&self.marked).insert(book_id);
        }
        done
    }

    /// Notes books whose details or cover changed, for `write_marked`. Several
    /// edits of a book before that make one write.
    pub fn mark_for_writing(&self, book_ids: &[i64]) {
        lock(&self.marked).extend(book_ids);
    }

    /// Writes the marked books. One that cannot be written for now stays
    /// marked, and so is tried again with the next call.
    pub fn write_marked(&self) -> Vec<WriteProblem> {
        let ids: Vec<i64> = lock(&self.marked).iter().copied().collect();
        let mut problems = Vec::new();
        for book_id in ids {
            // Put back to its original meanwhile
            if !lock(&self.marked).contains(&book_id) {
                continue;
            }
            let Err(error) = self.write_details_into_book(book_id, true) else {
                continue;
            };
            let Ok(book) = self.library.book(book_id) else {
                lock(&self.marked).remove(&book_id);
                continue;
            };
            problems.push(WriteProblem {
                book_id,
                title: book.title,
                reason: write_problem(&error).0,
            });
        }
        problems
    }

    fn write_into_file(&self, book_id: i64, write: bool) -> Result<Option<WrittenDetails>> {
        let book = self.library.book(book_id)?;
        let Some(epub) = find_file(&book, "epub") else {
            return Ok(None);
        };
        let mut warnings = Vec::new();
        let library_cover = book.cover.as_ref().and_then(|path| fs::read(path).ok());
        let picture = library_cover
            .as_deref()
            .and_then(|data| match cover_for_epub(data) {
                Ok(picture) => Some(picture),
                Err(e) => {
                    warnings.push(format!("the library's cover cannot be used: {e}"));
                    None
                }
            });
        let convert = |media_type: &str| convert_cover(picture.as_deref()?, media_type);
        let keep = |inside: &[u8]| cover_to_keep(inside, picture.as_deref()?);
        let cover = picture.as_deref().map(|picture| NewCover {
            picture,
            convert: &convert,
            keep: &keep,
        });

        let temp = TempFolder::new()?;
        let output = temp.0.join("book.epub");
        let report = write_details(
            &epub.path,
            write.then_some(output.as_path()),
            &details(&book),
            cover.as_ref(),
        )?;
        let changed = report.changed();
        if write && changed {
            // Putting a new file in its place would get round this
            if fs::metadata(&epub.path).is_ok_and(|m| m.permissions().readonly()) {
                return Err(Error::ReadOnly(epub.path.clone()));
            }
            let after = self.library.replace_file(epub.id, output)?;
            if let Some(new) = after.files.iter().find(|f| f.id == epub.id) {
                self.library.keep_index(&epub.sha256, &new.sha256)?;
            }
        }
        warnings.extend(
            report
                .warnings
                .iter()
                .map(|w| format!("{}: {}", w.file, w.message)),
        );
        Ok(Some(WrittenDetails {
            book_id,
            title: book.title.clone(),
            changes: report.changes.into_iter().map(|c| c.description).collect(),
            warnings,
            original_bytes: if changed && !epub.has_original {
                epub.size
            } else {
                0
            },
        }))
    }

    /// `write_details_into_book` for every book, in the order of titles. A book that
    /// fails is passed on as its error and the others go on.
    pub fn write_all_details(
        &self,
        write: bool,
        mut each: impl FnMut(&Book, Result<Option<WrittenDetails>>),
    ) -> Result<()> {
        for book in self.library.search(SearchQuery::default())?.books {
            each(&book, self.write_details_into_book(book.id, write));
        }
        Ok(())
    }
}
