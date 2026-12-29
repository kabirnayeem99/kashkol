use crate::{Error, Result};
use book_files::format::EPUB_INSIDE;
use kashkol_epub::{
    check_details, check_epub, clean_up_book, count_pages_and_words, CleanUpOptions, CleanUpReport,
    DetailsCheck, Finding,
};
use kashkol_library::{Book, BookFile, Library};
use kashkol_tools::{Cancel, CoverSizeOptions, ReflowOptions};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Clone)]
pub struct BookTools {
    pub(crate) library: Library,
    /// Books whose EPUB still has to be given their details
    pub(crate) marked: Arc<Mutex<BTreeSet<i64>>>,
    /// Held while a book's file is written or put back
    pub(crate) writing: Arc<Mutex<()>>,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct TempFolder(pub(crate) PathBuf);

impl TempFolder {
    pub(crate) fn new() -> Result<Self> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("kashkol-tool-{}-{n}", std::process::id()));
        fs::create_dir(&path).map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        Ok(Self(path))
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn find_file<'a>(book: &'a Book, format: &str) -> Option<&'a BookFile> {
    book.files.iter().find(|f| f.format == format && !f.missing)
}

fn file<'a>(book: &'a Book, format: &str) -> Result<&'a BookFile> {
    find_file(book, format).ok_or_else(|| Error::Missing {
        title: book.title.clone(),
        what: format!("{} file", format.to_uppercase()),
    })
}

fn cover(book: &Book) -> Result<Vec<u8>> {
    let path = book.cover.as_ref().ok_or_else(|| Error::Missing {
        title: book.title.clone(),
        what: "cover".into(),
    })?;
    fs::read(path).map_err(|source| Error::Io {
        path: path.clone(),
        source,
    })
}

impl BookTools {
    pub fn new(library: Library) -> Self {
        Self {
            library,
            marked: Arc::default(),
            writing: Arc::default(),
        }
    }

    pub fn clean_up_epub(&self, book_id: i64, options: CleanUpOptions) -> Result<CleanUpReport> {
        let book = self.library.book(book_id)?;
        let epub = file(&book, "epub")?;
        let temp = TempFolder::new()?;
        let output = temp.0.join("book.epub");
        let report = clean_up_book(epub.path.clone(), output.clone(), options)?;
        if report.changed {
            self.library.replace_file(epub.id, output)?;
        }
        Ok(report)
    }

    pub fn restore_originals(&self, book_id: i64) -> Result<u32> {
        let _writing = lock(&self.writing);
        // Or the next write would change it again
        lock(&self.marked).remove(&book_id);
        let book = self.library.book(book_id)?;
        let mut restored = 0;
        for file in book.files.iter().filter(|f| f.has_original) {
            self.library.restore_original(file.id)?;
            restored += 1;
        }
        Ok(restored)
    }

    pub fn check(&self, book_id: i64) -> Result<Vec<Finding>> {
        let book = self.library.book(book_id)?;
        let mut findings = check_details(DetailsCheck {
            title: book.title.clone(),
            authors: book.authors.clone(),
            tags: book.tags.clone(),
            series: book.series.clone(),
            series_index: book.series_index,
            languages: book.languages.clone(),
        });
        if let Some(epub) = book.best_file(&EPUB_INSIDE) {
            findings.extend(check_epub(epub.path.clone())?);
        }
        Ok(findings)
    }

    pub fn count_pages(&self, book_id: i64) -> Result<Book> {
        let book = self.library.book(book_id)?;
        let (pages, words) = if let Some(epub) = book.best_file(&EPUB_INSIDE) {
            let count = count_pages_and_words(epub.path.clone())?;
            (
                u32::try_from(count.pages).unwrap_or(u32::MAX),
                Some(count.words),
            )
        } else if let Some(pdf) = find_file(&book, "pdf") {
            (kashkol_tools::pdf_page_count(&pdf.path)?, None)
        } else {
            return Err(Error::Missing {
                title: book.title,
                what: "EPUB or PDF file".into(),
            });
        };
        Ok(self
            .library
            .set_page_and_word_count(book_id, Some(pages), words)?)
    }

    pub fn resize_cover(&self, book_id: i64, options: &CoverSizeOptions) -> Result<bool> {
        let book = self.library.book(book_id)?;
        let Some(resized) = kashkol_tools::resize_cover(&cover(&book)?, options)? else {
            return Ok(false);
        };
        self.library.set_cover(book_id, Some(resized))?;
        Ok(true)
    }

    pub fn insert_pdf_cover(&self, book_id: i64) -> Result<Book> {
        let book = self.library.book(book_id)?;
        let pdf = file(&book, "pdf")?;
        let image = cover(&book)?;
        let temp = TempFolder::new()?;
        let output = temp.0.join("book.pdf");
        kashkol_tools::insert_pdf_cover(&pdf.path, &image, &output)?;
        Ok(self.library.replace_file(pdf.id, output)?)
    }

    pub fn k2pdfopt(
        &self,
        book_id: i64,
        program: &Path,
        options: &ReflowOptions,
        cancel: &Cancel,
    ) -> Result<Book> {
        let book = self.library.book(book_id)?;
        let pdf = file(&book, "pdf")?;
        let temp = TempFolder::new()?;
        let output = temp.0.join("book.pdf");
        kashkol_tools::run_k2pdfopt(program, options, &pdf.path, &output, cancel)?;
        Ok(self.library.replace_file(pdf.id, output)?)
    }
}
