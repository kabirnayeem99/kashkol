mod books;
mod hardcover;
mod reader;
mod search;
mod suggestion;
mod types;
mod web;

pub use books::*;
pub use hardcover::*;
use kashkol_core::book_tools::{find_k2pdfopt, Cancel, CoverSizeOptions};
use kashkol_core::epub::CleanUpOptions;
use kashkol_core::library::{Library, SearchQuery, BOOK_FORMATS};
use kashkol_core::{
    write_problem, BookTools, EReaderListener, EReaderService, Suggestions, WirelessSettings,
};
pub use reader::*;
pub use search::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
pub use suggestion::{FieldChange, Suggestion};
pub use types::*;
pub use web::WebState;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum KashkolError {
    #[error("{message}")]
    Failed { message: String },
    #[error("cancelled")]
    Cancelled,
}

type Result<T> = std::result::Result<T, KashkolError>;

fn failed(e: impl std::fmt::Display) -> KashkolError {
    KashkolError::Failed {
        message: e.to_string(),
    }
}

impl From<kashkol_core::Error> for KashkolError {
    fn from(e: kashkol_core::Error) -> Self {
        match e {
            kashkol_core::Error::Tool(kashkol_core::book_tools::Error::Cancelled) => {
                Self::Cancelled
            }
            e => failed(e),
        }
    }
}

impl From<kashkol_core::library::Error> for KashkolError {
    fn from(e: kashkol_core::library::Error) -> Self {
        failed(e)
    }
}

#[uniffi::export(with_foreign)]
pub trait EReaderObserver: Send + Sync {
    fn ereader_changed(&self, state: ConnectionState);
    fn library_changed(&self);
}

struct EReaderForwarder(Arc<dyn EReaderObserver>);

impl EReaderListener for EReaderForwarder {
    fn ereader_changed(&self, state: kashkol_core::ConnectionState) {
        self.0.ereader_changed(state.into());
    }

    fn library_changed(&self) {
        self.0.library_changed();
    }
}

#[uniffi::export(with_foreign)]
pub trait ImportObserver: Send + Sync {
    fn import_progress(&self, done: u32, total: u32, title: String) -> bool;
}

#[derive(uniffi::Object, Default)]
pub struct CancelToken(Cancel);

#[uniffi::export]
impl CancelToken {
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.cancel();
    }
}

#[derive(uniffi::Object)]
pub struct LibraryCore {
    library: Library,
    tools: BookTools,
    suggestions: Suggestions,
    ereader: Mutex<Option<EReaderService>>,
    web: Mutex<Option<kashkol_web::WebServer>>,
}

impl LibraryCore {
    fn ereader(&self) -> MutexGuard<'_, Option<EReaderService>> {
        self.ereader.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn with_ereader(
        &self,
        f: impl FnOnce(&EReaderService) -> kashkol_core::Result<()>,
    ) -> Result<()> {
        let ereader = self.ereader();
        let service = ereader.as_ref().ok_or(kashkol_core::Error::NotConnected)?;
        Ok(f(service)?)
    }
}

#[uniffi::export]
impl LibraryCore {
    #[uniffi::constructor]
    pub fn open(folder: String) -> Result<Self> {
        let folder = PathBuf::from(folder);
        let library = if folder.join(".library").join("library.db").exists() {
            Library::open(folder)?
        } else {
            Library::create(folder)?
        };
        Ok(Self {
            tools: BookTools::new(library.clone()),
            suggestions: Suggestions::new(library.clone()),
            library,
            ereader: Mutex::default(),
            web: Mutex::default(),
        })
    }

    pub fn search(&self, text: String, sort: SortBy, descending: bool) -> Result<Vec<Book>> {
        let page = self.library.search(SearchQuery {
            text,
            sort: sort.into(),
            descending,
            offset: 0,
            limit: None,
        })?;
        Ok(page.books.into_iter().map(Book::from).collect())
    }

    pub fn book(&self, id: i64) -> Result<Book> {
        Ok(self.library.book(id)?.into())
    }

    pub fn groups(&self, group: BookGroup) -> Result<Vec<BookGroupCount>> {
        let counts = self.library.groups(group.into())?;
        Ok(counts.into_iter().map(BookGroupCount::from).collect())
    }

    pub fn highlights(&self, book_id: i64) -> Result<Vec<Highlight>> {
        let highlights = self.library.highlights(book_id)?;
        Ok(highlights.into_iter().map(Highlight::from).collect())
    }

    pub fn places(&self, book_id: i64, format: String) -> Result<SavedPlaces> {
        Ok(self.library.places(book_id, format)?.into())
    }

    pub fn save_place(&self, book_id: i64, format: String, place: Place) -> Result<Book> {
        Ok(self
            .library
            .save_place(book_id, format, place.into())?
            .into())
    }

    pub fn add_highlight(&self, book_id: i64, highlight: NewHighlight) -> Result<Highlight> {
        Ok(self
            .library
            .add_highlight(book_id, highlight.into())?
            .into())
    }

    pub fn update_highlight(
        &self,
        id: i64,
        note: Option<String>,
        color: Option<String>,
    ) -> Result<Highlight> {
        Ok(self.library.update_highlight(id, note, color)?.into())
    }

    pub fn delete_highlight(&self, id: i64) -> Result<()> {
        Ok(self.library.delete_highlight(id)?)
    }

    pub fn custom_column_values(&self, book_id: i64) -> Result<Vec<CustomColumnValue>> {
        let book = self.library.book(book_id)?;
        let columns = self.library.custom_columns()?;
        Ok(custom_column_values(&book, &columns))
    }

    pub fn add(&self, file: String) -> Result<AddResult> {
        Ok(self.library.add(PathBuf::from(file))?.into())
    }

    pub fn add_format(&self, book_id: i64, file: String) -> Result<AddResult> {
        Ok(self
            .library
            .add_format(book_id, PathBuf::from(file))?
            .into())
    }

    pub fn scan(&self) -> Result<ScanReport> {
        Ok(self.library.scan()?.into())
    }

    pub fn update(&self, id: i64, update: DetailsChange) -> Result<Book> {
        Ok(self.library.update(id, update.into())?.into())
    }

    pub fn set_reading_status(&self, id: i64, status: ReadingStatus) -> Result<Book> {
        let mut state = self.library.book(id)?.reading;
        state.status = status.into();
        Ok(self.library.set_reading_summary(id, state)?.into())
    }

    pub fn set_cover(&self, id: i64, image: Option<Vec<u8>>) -> Result<Book> {
        Ok(self.library.set_cover(id, image)?.into())
    }

    pub fn delete(&self, id: i64) -> Result<String> {
        Ok(path_string(&self.library.delete(id)?.trash_folder))
    }

    pub fn duplicates(&self) -> Result<Vec<Vec<i64>>> {
        Ok(self.library.duplicates()?)
    }

    pub fn import_calibre(
        &self,
        folder: String,
        observer: Arc<dyn ImportObserver>,
    ) -> Result<ImportReport> {
        let report = self.library.import_calibre(
            PathBuf::from(folder),
            Default::default(),
            Box::new(move |p| observer.import_progress(p.done, p.total, p.title)),
        )?;
        Ok(report.into())
    }

    pub fn clean_up_epub(&self, book_id: i64, enabled: Vec<String>) -> Result<CleanUpReport> {
        let options = clean_up_options(&enabled)?;
        Ok(self.tools.clean_up_epub(book_id, options)?.into())
    }

    pub fn restore_originals(&self, book_id: i64) -> Result<u32> {
        Ok(self.tools.restore_originals(book_id)?)
    }

    /// Writes the library's cover and details into the book's EPUB, keeping
    /// the first original. Nothing for a book without one. An error says in
    /// plain words why the file was left.
    pub fn write_details_into_epub(&self, book_id: i64) -> Result<Option<CleanUpReport>> {
        let done = self
            .tools
            .write_details_into_book(book_id, true)
            .map_err(|e| failed(write_problem(&e).0))?;
        Ok(done.map(|done| CleanUpReport {
            changed: !done.changes.is_empty(),
            changes: done.changes,
            warnings: done.warnings,
        }))
    }

    /// What `write_into_epub` would do
    pub fn preview_clean_up(&self, book_id: i64) -> Result<Option<EpubPreview>> {
        let done = self
            .tools
            .write_details_into_book(book_id, false)
            .map_err(|e| failed(write_problem(&e).0))?;
        Ok(done.map(|done| EpubPreview {
            changes: !done.changes.is_empty(),
            original_bytes: done.original_bytes,
        }))
    }

    pub fn mark_for_writing(&self, book_ids: Vec<i64>) {
        self.tools.mark_for_writing(&book_ids);
    }

    pub fn write_marked(&self) -> Vec<WriteProblem> {
        let problems = self.tools.write_marked().into_iter();
        problems
            .map(|p| WriteProblem {
                book_id: p.book_id,
                title: p.title,
                reason: p.reason,
            })
            .collect()
    }

    pub fn check_book(&self, book_id: i64) -> Result<Vec<Finding>> {
        let findings = self.tools.check(book_id)?;
        Ok(findings.into_iter().map(Finding::from).collect())
    }

    pub fn count_pages(&self, book_id: i64) -> Result<Book> {
        Ok(self.tools.count_pages(book_id)?.into())
    }

    pub fn resize_cover(
        &self,
        book_id: i64,
        width: u32,
        height: u32,
        keep_aspect_ratio: bool,
        only_shrink: bool,
    ) -> Result<bool> {
        let options = CoverSizeOptions {
            width,
            height,
            keep_aspect_ratio,
            only_shrink,
        };
        Ok(self.tools.resize_cover(book_id, &options)?)
    }

    pub fn insert_pdf_cover(&self, book_id: i64) -> Result<Book> {
        Ok(self.tools.insert_pdf_cover(book_id)?.into())
    }

    pub fn k2pdfopt(
        &self,
        book_id: i64,
        program: String,
        options: ReflowOptions,
        cancel: Arc<CancelToken>,
    ) -> Result<Book> {
        let program = if program.is_empty() {
            find_k2pdfopt()
                .ok_or_else(|| failed("k2pdfopt is not installed, choose it in Settings"))?
        } else {
            PathBuf::from(program)
        };
        let book = self
            .tools
            .k2pdfopt(book_id, &program, &options.into(), &cancel.0)?;
        Ok(book.into())
    }

    pub fn suggestions(&self) -> Result<Vec<Suggestion>> {
        let mut ans = Vec::new();
        for suggested in self.suggestions.list()? {
            let book = self.library.book_by_uuid(suggested.book_uuid.clone())?;
            ans.push(suggestion::suggestion(suggested, book));
        }
        Ok(ans)
    }

    pub fn accept_suggestion(&self, id: String) -> Result<()> {
        self.suggestions.accept(&id)?;
        Ok(())
    }

    pub fn reject_suggestion(&self, id: String) -> Result<()> {
        Ok(self.suggestions.reject(&id)?)
    }

    pub fn start_wireless(
        &self,
        port: Option<u16>,
        password: String,
        observer: Arc<dyn EReaderObserver>,
    ) -> Result<()> {
        let mut ereader = self.ereader();
        *ereader = None;
        *ereader = Some(EReaderService::start(
            self.library.clone(),
            WirelessSettings { port, password },
            Arc::new(EReaderForwarder(observer)),
        )?);
        Ok(())
    }

    /// Instead of the wireless connection, as there is one e-reader at a time
    pub fn start_ssh(&self, settings: SshSettings, observer: Arc<dyn EReaderObserver>) {
        let mut ereader = self.ereader();
        *ereader = None;
        let backups = settings.backups.clone().into();
        *ereader = Some(EReaderService::start_ssh(
            self.library.clone(),
            settings.into(),
            backups,
            Arc::new(EReaderForwarder(observer)),
        ));
    }

    pub fn stop_ereader(&self) {
        *self.ereader() = None;
    }

    pub fn send_to_ereader(&self, book_ids: Vec<i64>) -> Result<()> {
        self.with_ereader(|d| d.send_books(book_ids))
    }

    pub fn remove_from_ereader(&self, paths: Vec<String>) -> Result<()> {
        self.with_ereader(|d| d.delete_books(paths))
    }

    /// The books at `paths` on an e-reader that is a disk at `root`. Nothing on
    /// it is changed.
    pub fn list_usb_books(&self, root: String, paths: Vec<String>) -> Result<Vec<EReaderListing>> {
        let books = kashkol_core::list_usb_books(&self.library, root.as_ref(), paths)?;
        Ok(books.into_iter().map(EReaderListing::from).collect())
    }

    /// Takes over what Kashkol and KOReader noted about books on a Kindle that
    /// is a disk at `root`. Nothing on it is changed.
    pub fn read_progress_from_usb(&self, root: String) -> Result<ProgressReport> {
        let root = PathBuf::from(root);
        Ok(kashkol_core::read_progress_from_usb(&self.library, &root)?.into())
    }

    pub fn read_progress(&self) -> Result<()> {
        self.with_ereader(EReaderService::read_progress)
    }

    /// Only over SSH
    pub fn back_up_ereader(&self) -> Result<()> {
        self.with_ereader(EReaderService::back_up)
    }

    pub fn eject_ereader(&self) -> Result<()> {
        self.with_ereader(EReaderService::eject)
    }
}

fn clean_up_options(enabled: &[String]) -> Result<CleanUpOptions> {
    let known = clean_up_actions();
    if let Some(key) = enabled.iter().find(|k| !known.iter().any(|a| a.key == **k)) {
        return Err(failed(format!("there is no action named {key}")));
    }
    let map: serde_json::Map<_, _> = known
        .into_iter()
        .map(|a| {
            let on = enabled.contains(&a.key);
            (a.key, on.into())
        })
        .collect();
    serde_json::from_value(map.into()).map_err(failed)
}

#[uniffi::export]
pub fn clean_up_actions() -> Vec<CleanUpAction> {
    CLEAN_UP_ACTIONS
        .iter()
        .map(|(key, title, group)| CleanUpAction {
            key: (*key).into(),
            title: (*title).into(),
            group: (*group).into(),
        })
        .collect()
}

#[uniffi::export]
pub fn book_formats() -> Vec<String> {
    BOOK_FORMATS.iter().map(|f| (*f).to_owned()).collect()
}

/// The cover inside the file of a book that is in no library
#[uniffi::export]
pub fn cover_in_file(path: String) -> Option<Vec<u8>> {
    kashkol_core::library::cover_in_file(path.as_ref())
}

#[uniffi::export]
pub fn installed_k2pdfopt() -> Option<String> {
    find_k2pdfopt().map(|p| path_string(&p))
}

/// Makes the key that Kashkol shows an e-reader, unless there is one, and
/// returns the public half
#[uniffi::export]
pub fn make_ssh_key(path: String) -> Result<String> {
    Ok(kashkol_core::make_ssh_key(path.as_ref())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_clean_up_action_has_a_switch() {
        let all: Vec<String> = clean_up_actions().into_iter().map(|a| a.key).collect();
        assert_eq!(all.len(), 22);
        assert_eq!(clean_up_options(&all).unwrap(), CleanUpOptions::default());
        assert_eq!(clean_up_options(&[]).unwrap(), CleanUpOptions::none());
        let one = clean_up_options(&["strip_kobo".into()]).unwrap();
        assert_eq!(
            one,
            CleanUpOptions {
                strip_kobo: true,
                ..CleanUpOptions::none()
            }
        );
        assert!(clean_up_options(&["nonsense".into()]).is_err());
    }
}
