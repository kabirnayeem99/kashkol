//! The library as it stands: the saved list, what is picked out of it and the
//! check for changes running behind the screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use kashkol_services::categories::Categories;

use crate::catalog::{Catalog, Control, Gate, Progress, Scan, ScanError};
use crate::view::{Filter, Item, Sort, categories, items};

/// The saved list's name in the data folder.
const INDEX: &str = "library.kki";

/// Sent to the screens when a check for changes has its answer.
pub struct Checked;

#[derive(Default)]
pub struct Shelf {
    folder: PathBuf,
    /// Kashkol's data folder.
    data: Option<PathBuf>,
    index: Option<PathBuf>,
    pub catalog: Catalog,
    pub categories: Categories,
    pub filter: Filter,
    pub sort: Sort,
    /// The folder stacks and books shown, in order.
    pub items: Vec<Item>,
    /// Counts the changes of `items`, so that a screen knows to draw again.
    pub version: u64,
    pub gate: Gate,
    scan: Option<Scan>,
    /// A check is wanted; true to read every book again.
    wanted: Option<bool>,
    /// The books folder could not be read at the last check.
    pub unavailable: bool,
    /// Date of the history of reading when it was last looked at.
    history: Option<std::time::SystemTime>,
}

impl Shelf {
    /// The saved list, to be checked later; or, with none, a first look at the
    /// folder now, counting the books into `seen`. A `quick` look opens no
    /// book and asks for the check that does.
    pub fn open(
        folder: &Path,
        data: Option<PathBuf>,
        cache: Option<&Path>,
        seen: &AtomicUsize,
        quick: bool,
    ) -> Shelf {
        let index = data.as_deref().or(cache).map(|d| d.join(INDEX));
        let catalog = index
            .as_deref()
            .map_or_else(Catalog::default, Catalog::load);
        let mut shelf = Shelf {
            folder: folder.to_owned(),
            data,
            index,
            wanted: (!catalog.books.is_empty()).then_some(false),
            ..Shelf::default()
        };
        shelf.history = shelf.history_date();
        if catalog.books.is_empty() {
            let count = Arc::new(AtomicUsize::new(0));
            let control = Control {
                seen: Some(count.clone()),
                names_only: quick,
                ..Control::default()
            };
            // The count is read by another thread while this one works.
            let found = std::thread::scope(|scope| {
                let scan = scope.spawn(|| {
                    crate::catalog::scan(
                        &shelf.folder,
                        shelf.data.as_deref(),
                        &Catalog::default(),
                        false,
                        &control,
                    )
                });
                while !scan.is_finished() {
                    seen.store(
                        count.load(std::sync::atomic::Ordering::Relaxed),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    std::thread::park_timeout(std::time::Duration::from_millis(5));
                }
                scan.join().unwrap_or(Err(ScanError::Cancelled))
            });
            seen.store(
                count.load(std::sync::atomic::Ordering::Relaxed),
                std::sync::atomic::Ordering::Relaxed,
            );
            match found {
                Ok(found) => {
                    shelf.set(found.catalog);
                    shelf.wanted = quick.then_some(false);
                }
                Err(_) => shelf.unavailable = true,
            }
        } else {
            shelf.catalog = catalog;
            shelf.categories = categories(&shelf.catalog);
            shelf.arrange();
        }
        shelf
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn path(&self, index: usize) -> Option<PathBuf> {
        Some(self.folder.join(&self.catalog.books.get(index)?.path))
    }

    /// Takes a new list and keeps it.
    fn set(&mut self, catalog: Catalog) {
        self.catalog = catalog;
        self.categories = categories(&self.catalog);
        self.arrange();
        if let Some(index) = &self.index {
            // Not kept only means looking through the folder again.
            let _ = index
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| self.catalog.save(index));
        }
    }

    /// Call after `filter` or `sort` changed.
    pub fn arrange(&mut self) {
        self.items = items(&self.catalog, &self.categories, &self.filter, self.sort);
        self.version += 1;
    }

    /// The book at `index` was marked: shown so at once.
    pub fn mark(&mut self, index: usize, progress: Progress) {
        if let Some(book) = self.catalog.books.get_mut(index) {
            book.progress = progress;
            if progress == Progress::Read {
                book.permille = 1000;
            }
            self.arrange();
            self.check(false);
        }
    }

    /// The book at `index` is gone.
    pub fn remove(&mut self, index: usize) {
        if index < self.catalog.books.len() {
            let mut catalog = std::mem::take(&mut self.catalog);
            catalog.books.remove(index);
            self.set(catalog);
            self.check(false);
        }
    }

    /// Asks for a check of the folder; `rebuild` reads every book again.
    pub fn check(&mut self, rebuild: bool) {
        self.wanted = Some(rebuild || self.wanted == Some(true));
    }

    fn history_date(&self) -> Option<std::time::SystemTime> {
        let file = self.data.as_deref()?.join("store/history.lua");
        std::fs::metadata(file).and_then(|m| m.modified()).ok()
    }

    /// Asks for a check if a book was opened since the last one.
    pub fn notice_reading(&mut self) {
        let date = self.history_date();
        if date != self.history {
            self.history = date;
            self.check(false);
        }
    }

    pub fn wants_check(&self) -> bool {
        self.wanted.is_some() && self.scan.is_none()
    }

    /// Starts the wanted check; `wake` is called when [`Shelf::take`] has an
    /// answer.
    pub fn start(&mut self, wake: impl FnOnce() + Send + 'static) {
        let Some(rebuild) = self.wanted.take() else {
            return;
        };
        self.scan = Some(Scan::start(
            self.folder.clone(),
            self.data.clone(),
            self.catalog.clone(),
            rebuild,
            self.gate.clone(),
            wake,
        ));
    }

    /// The running check, to show how far it is.
    pub fn control(&self) -> Option<Arc<Control>> {
        self.scan.as_ref().map(|s| s.control.clone())
    }

    /// Stops the running check and forgets a wanted one.
    pub fn cancel(&mut self) {
        self.scan = None;
        self.wanted = None;
    }

    /// Waits for a check that was asked for or started. For the tests.
    pub fn finish(&mut self) -> bool {
        if self.wants_check() {
            self.start(|| {});
        }
        let answer = self.scan.take().map(Scan::wait);
        self.apply(answer)
    }

    /// Takes the answer of the check, if there is one. True if the list
    /// changed.
    pub fn take(&mut self) -> bool {
        let answer = self.scan.as_ref().and_then(Scan::try_take);
        if answer.is_some() {
            self.scan = None;
        }
        self.apply(answer)
    }

    fn apply(&mut self, answer: Option<Result<crate::catalog::Scanned, ScanError>>) -> bool {
        match answer {
            Some(Ok(found)) => {
                self.unavailable = false;
                let changed = found.catalog != self.catalog;
                if changed {
                    self.set(found.catalog);
                }
                changed
            }
            Some(Err(ScanError::Unavailable)) => {
                self.unavailable = true;
                false
            }
            _ => false,
        }
    }
}
