//! Keeps the last few books open, as a page of a book brings many requests

use kashkol_epub::{EpubError, EpubView};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

const KEPT: usize = 3;

#[derive(Default)]
pub(crate) struct Books(Mutex<Vec<(String, Arc<Mutex<EpubView>>)>>);

impl Books {
    /// `key` changes when the file does
    pub fn open(&self, path: &Path, key: &str) -> Result<Arc<Mutex<EpubView>>, EpubError> {
        let list = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, view)) = list().iter().find(|(k, _)| k == key) {
            return Ok(view.clone());
        }
        let view = Arc::new(Mutex::new(EpubView::open(path)?));
        let mut list = list();
        list.truncate(KEPT - 1);
        list.insert(0, (key.to_owned(), view.clone()));
        Ok(view)
    }
}
