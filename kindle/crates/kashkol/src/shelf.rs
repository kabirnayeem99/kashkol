//! The library as it stands: the saved list, what is picked out of it and the
//! check for changes running behind the screen.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use kashkol_services::categories::Categories;
use reading_data::Locations;

use crate::catalog::{Book, Catalog, Control, Gate, Progress, Scan, ScanError, read_state};
use crate::view::{Filter, Item, Sort, categories, items};

/// The saved list's name in the data folder.
const INDEX: &str = "library.kki";
/// The time left in the book being read, as last worked out.
const LEFT: &str = "library.left";
/// The order chosen for the grid, beside it.
const ORDER: &str = "library.order";
const ORDERS: [(Sort, &str); 6] = [
    (Sort::Recent, "recent"),
    (Sort::Title, "title"),
    (Sort::Author, "author"),
    (Sort::Added, "added"),
    (Sort::Series, "series"),
    (Sort::Genres, "genres"),
];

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
    left: Option<String>,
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
        shelf.left = shelf
            .index
            .as_deref()
            .and_then(|i| std::fs::read_to_string(i.with_file_name(LEFT)).ok());
        let chosen = shelf
            .order_file()
            .and_then(|f| std::fs::read_to_string(f).ok());
        let chosen = ORDERS.iter().find(|o| chosen.as_deref() == Some(o.1));
        shelf.sort = chosen.map_or(Sort::Recent, |o| o.0);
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
                Ok(mut found) => {
                    shelf.recorded(&mut found.catalog);
                    shelf.set(found.catalog);
                    shelf.wanted = quick.then_some(false);
                }
                Err(_) => shelf.unavailable = true,
            }
        } else {
            shelf.catalog = catalog;
            // What was opened since the list was saved is in front at once.
            let mut catalog = std::mem::take(&mut shelf.catalog);
            shelf.recorded(&mut catalog);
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

    fn order_file(&self) -> Option<PathBuf> {
        Some(self.index.as_deref()?.with_file_name(ORDER))
    }

    /// Orders the grid anew, and so again after the next start.
    pub fn set_sort(&mut self, sort: Sort) {
        self.sort = sort;
        self.arrange();
        let word = ORDERS.iter().find(|o| o.0 == sort).map_or("", |o| o.1);
        if let Some(file) = self.order_file() {
            // Not kept only means choosing again.
            let new = file.with_extension("new");
            let _ = std::fs::write(&new, word).and_then(|()| std::fs::rename(&new, &file));
        }
    }

    /// The seconds left in the book at `book` (relative to the folder), as
    /// last told. Kept, so that the first picture has it.
    pub fn time_left(&self, book: &Path) -> Option<u64> {
        let (seconds, path) = self.left.as_deref()?.split_once('\t')?;
        (Path::new(path) == book).then(|| seconds.parse().ok())?
    }

    /// True if that changes what [`Shelf::time_left`] says.
    pub fn set_time_left(&mut self, book: &Path, seconds: Option<u64>) -> bool {
        if self.time_left(book) == seconds {
            return false;
        }
        self.left = seconds.map(|s| format!("{s}\t{}", book.display()));
        if let Some(index) = self.index.as_deref() {
            let file = index.with_file_name(LEFT);
            let new = file.with_extension("new");
            let text = self.left.as_deref().unwrap_or_default();
            // Not kept only means no time until it is told again.
            let _ = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, &file));
        }
        true
    }

    /// Puts into `catalog` when each book was last opened, from the record
    /// written as a book opens: it is newer than anything a check has found.
    /// No book is looked at.
    fn recorded(&self, catalog: &mut Catalog) {
        let Some(data) = self.data.as_deref() else {
            return;
        };
        let folder = self.folder.to_string_lossy();
        let folder = PathBuf::from(&*reading_data::canonical(&folder));
        let opened: HashMap<PathBuf, i64> = reading_data::history(data)
            .into_iter()
            .filter_map(|(book, time)| {
                let below = Path::new(&book).strip_prefix(&folder).ok()?;
                Some((below.to_owned(), time))
            })
            .collect();
        let again: HashSet<PathBuf> = reading_data::read_again(data)
            .into_iter()
            .filter_map(|book| Some(Path::new(&book).strip_prefix(&folder).ok()?.to_owned()))
            .collect();
        // The places of the books opened since the list was made, and of the
        // one opened last, which may have been saved after it.
        let last = opened.iter().max_by_key(|o| o.1).map(|o| o.0.clone());
        let own = Locations::own(data);
        let refresh = |book: &mut Book| {
            if let Some(file) = self.folder.join(&book.path).to_str() {
                read_state(&own, file, book);
            }
        };
        let mut refreshed = Vec::new();
        for (at, book) in catalog.books.iter_mut().enumerate() {
            book.opened = false;
            match opened.get(&book.path) {
                Some(&time) => {
                    if book.read != time || last.as_ref() == Some(&book.path) {
                        refresh(book);
                        refreshed.push(at);
                    }
                    book.read = time;
                    if book.progress == Progress::Unread {
                        book.progress = Progress::Reading;
                    }
                    book.opened = book.progress != Progress::Read || again.contains(&book.path);
                }
                // Never opened: after all that were, the newest first.
                None if book.progress == Progress::Unread => book.read = 0,
                None => {}
            }
        }
        // The book of the strip, if it is not the one opened last.
        if let Some(at) = catalog.current().filter(|at| !refreshed.contains(at)) {
            let book = &mut catalog.books[at];
            if opened.contains_key(&book.path) {
                refresh(book);
            }
        }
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
            book.opened &= progress != Progress::Read;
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
            let mut catalog = std::mem::take(&mut self.catalog);
            self.recorded(&mut catalog);
            self.catalog = catalog;
            self.arrange();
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
            Some(Ok(mut found)) => {
                self.unavailable = false;
                self.recorded(&mut found.catalog);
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

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::catalog::Book;

    /// Putting the record of openings into a saved list costs little, however
    /// long the list.
    #[test]
    fn a_start_with_5000_books_opens_none_and_stays_quick() {
        let data = std::env::temp_dir().join(format!("kashkol-order-{}", std::process::id()));
        std::fs::create_dir_all(data.join("store")).unwrap();
        // Books that are not there: nothing could be opened.
        let folder = data.join("nowhere");
        let books = (0..5000)
            .map(|i| Book {
                path: format!("{i:04}.epub").into(),
                title: format!("Book {i}").into(),
                modified: i,
                ..Book::default()
            })
            .collect();
        Catalog { books }.save(&data.join(INDEX)).unwrap();
        let entries: String = (0..500)
            .map(|i| {
                let file = folder.join(format!("{:04}.epub", i * 7));
                format!(
                    "[{}] = {{ [\"file\"] = \"{}\", [\"time\"] = {} }},\n",
                    i + 1,
                    file.display(),
                    9000 - i
                )
            })
            .collect();
        std::fs::write(
            data.join("store/history.lua"),
            format!("return {{\n{entries}}}\n"),
        )
        .unwrap();
        let count = AtomicUsize::new(0);
        let started = Instant::now();
        let shelf = Shelf::open(&folder, Some(data.clone()), None, &count, true);
        let took = started.elapsed();
        eprintln!("5000 books with 500 opened: start {took:?}");
        assert!(matches!(shelf.items.first(), Some(Item::Book(0))));
        assert!(matches!(shelf.items.get(1), Some(Item::Book(7))));
        assert!(took.as_millis() < 1500, "{took:?}");
        std::fs::remove_dir_all(data).unwrap();
    }
}
