mod hardcover;
mod reader;
mod search;
mod types;
mod web;

pub use hardcover::*;
use kashkol_core::book_tools::{find_k2pdfopt, Cancel, ResizeOptions};
use kashkol_core::epub::ModifyOptions;
use kashkol_core::library::{Library, SearchQuery, BOOK_FORMATS};
use kashkol_core::{
    write_problem, DeviceListener, DeviceService, DeviceSettings, Proposals, Tools,
};
pub use reader::*;
pub use search::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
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
pub trait DeviceObserver: Send + Sync {
    fn device_changed(&self, state: DeviceState);
    fn library_changed(&self);
}

struct Listener(Arc<dyn DeviceObserver>);

impl DeviceListener for Listener {
    fn device_changed(&self, state: kashkol_core::DeviceState) {
        self.0.device_changed(state.into());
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
pub struct Kashkol {
    library: Library,
    tools: Tools,
    proposals: Proposals,
    device: Mutex<Option<DeviceService>>,
    web: Mutex<Option<kashkol_web::WebServer>>,
}

impl Kashkol {
    fn device(&self) -> MutexGuard<'_, Option<DeviceService>> {
        self.device.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn with_device(
        &self,
        f: impl FnOnce(&DeviceService) -> kashkol_core::Result<()>,
    ) -> Result<()> {
        let device = self.device();
        let service = device.as_ref().ok_or(kashkol_core::Error::NotConnected)?;
        Ok(f(service)?)
    }
}

#[uniffi::export]
impl Kashkol {
    #[uniffi::constructor]
    pub fn open(folder: String) -> Result<Self> {
        let folder = PathBuf::from(folder);
        let library = if folder.join(".library").join("library.db").exists() {
            Library::open(folder)?
        } else {
            Library::create(folder)?
        };
        Ok(Self {
            tools: Tools::new(library.clone()),
            proposals: Proposals::new(library.clone()),
            library,
            device: Mutex::default(),
            web: Mutex::default(),
        })
    }

    pub fn search(&self, text: String, sort: SortField, descending: bool) -> Result<Vec<Book>> {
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

    pub fn facet(&self, facet: Facet) -> Result<Vec<FacetCount>> {
        let counts = self.library.facet(facet.into())?;
        Ok(counts.into_iter().map(FacetCount::from).collect())
    }

    pub fn highlights(&self, book_id: i64) -> Result<Vec<Highlight>> {
        let highlights = self.library.highlights(book_id)?;
        Ok(highlights.into_iter().map(Highlight::from).collect())
    }

    pub fn places(&self, book_id: i64, format: String) -> Result<Places> {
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

    pub fn custom_fields(&self, book_id: i64) -> Result<Vec<CustomField>> {
        let book = self.library.book(book_id)?;
        let columns = self.library.custom_columns()?;
        Ok(custom_fields(&book, &columns))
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

    pub fn rescan(&self) -> Result<RescanSummary> {
        Ok(self.library.rescan()?.into())
    }

    pub fn update(&self, id: i64, update: BookUpdate) -> Result<Book> {
        Ok(self.library.update(id, update.into())?.into())
    }

    pub fn set_reading(&self, id: i64, status: ReadingStatus) -> Result<Book> {
        let mut state = self.library.book(id)?.reading;
        state.status = status.into();
        Ok(self.library.set_reading_state(id, state)?.into())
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
    ) -> Result<ImportSummary> {
        let report = self.library.import_calibre(
            PathBuf::from(folder),
            Default::default(),
            Box::new(move |p| observer.import_progress(p.done, p.total, p.title)),
        )?;
        Ok(report.into())
    }

    pub fn modify_epub(&self, book_id: i64, enabled: Vec<String>) -> Result<ModifySummary> {
        let options = modify_options(&enabled)?;
        Ok(self.tools.modify_epub(book_id, options)?.into())
    }

    pub fn restore_originals(&self, book_id: i64) -> Result<u32> {
        Ok(self.tools.restore_originals(book_id)?)
    }

    /// Writes the library's cover and details into the book's EPUB, keeping
    /// the first original. Nothing for a book without one. An error says in
    /// plain words why the file was left.
    pub fn write_into_epub(&self, book_id: i64) -> Result<Option<ModifySummary>> {
        let done = self
            .tools
            .embed_details(book_id, true)
            .map_err(|e| failed(write_problem(&e).0))?;
        Ok(done.map(|done| ModifySummary {
            changed: !done.changes.is_empty(),
            changes: done.changes,
            warnings: done.warnings,
        }))
    }

    /// What `write_into_epub` would do
    pub fn preview_epub(&self, book_id: i64) -> Result<Option<EpubPreview>> {
        let done = self
            .tools
            .embed_details(book_id, false)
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

    pub fn check(&self, book_id: i64) -> Result<Vec<Finding>> {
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
        let options = ResizeOptions {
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
        options: K2Options,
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

    pub fn proposals(&self) -> Result<Vec<Proposal>> {
        let mut ans = Vec::new();
        for proposal in self.proposals.list()? {
            let book = self.library.book_by_uuid(proposal.book_uuid.clone())?;
            ans.push(types::proposal(proposal, book));
        }
        Ok(ans)
    }

    pub fn accept_proposal(&self, id: String) -> Result<()> {
        self.proposals.accept(&id)?;
        Ok(())
    }

    pub fn reject_proposal(&self, id: String) -> Result<()> {
        Ok(self.proposals.reject(&id)?)
    }

    pub fn start_device(
        &self,
        port: Option<u16>,
        password: String,
        observer: Arc<dyn DeviceObserver>,
    ) -> Result<()> {
        let mut device = self.device();
        *device = None;
        *device = Some(DeviceService::start(
            self.library.clone(),
            DeviceSettings { port, password },
            Arc::new(Listener(observer)),
        )?);
        Ok(())
    }

    /// Instead of the wireless connection, as there is one device at a time
    pub fn start_ssh(&self, settings: SshSettings, observer: Arc<dyn DeviceObserver>) {
        let mut device = self.device();
        *device = None;
        let backups = settings.backups.clone().into();
        *device = Some(DeviceService::start_ssh(
            self.library.clone(),
            settings.into(),
            backups,
            Arc::new(Listener(observer)),
        ));
    }

    pub fn stop_device(&self) {
        *self.device() = None;
    }

    pub fn send_to_device(&self, book_ids: Vec<i64>) -> Result<()> {
        self.with_device(|d| d.send_books(book_ids))
    }

    pub fn delete_from_device(&self, paths: Vec<String>) -> Result<()> {
        self.with_device(|d| d.delete_books(paths))
    }

    /// Takes over what Kashkol and KOReader noted about books on a Kindle that
    /// is a disk at `root`. Nothing on it is changed.
    pub fn sync_ereader(&self, root: String) -> Result<SyncSummary> {
        let root = PathBuf::from(root);
        Ok(kashkol_core::sync_disk(&self.library, &root)?.into())
    }

    pub fn sync_reading(&self) -> Result<()> {
        self.with_device(DeviceService::sync_reading)
    }

    /// Only over SSH
    pub fn back_up_device(&self) -> Result<()> {
        self.with_device(DeviceService::back_up)
    }

    pub fn eject_device(&self) -> Result<()> {
        self.with_device(DeviceService::eject)
    }
}

fn modify_options(enabled: &[String]) -> Result<ModifyOptions> {
    let known = modify_actions();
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
pub fn modify_actions() -> Vec<ModifyAction> {
    MODIFY_ACTIONS
        .iter()
        .map(|(key, title, group)| ModifyAction {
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
    fn every_modify_action_has_a_switch() {
        let all: Vec<String> = modify_actions().into_iter().map(|a| a.key).collect();
        assert_eq!(all.len(), 22);
        assert_eq!(modify_options(&all).unwrap(), ModifyOptions::default());
        assert_eq!(modify_options(&[]).unwrap(), ModifyOptions::none());
        let one = modify_options(&["strip_kobo".into()]).unwrap();
        assert_eq!(
            one,
            ModifyOptions {
                strip_kobo: true,
                ..ModifyOptions::none()
            }
        );
        assert!(modify_options(&["nonsense".into()]).is_err());
    }
}
