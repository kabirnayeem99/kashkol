//! Keeps the last few books open, as a page of a book brings many requests

use kashkol_epub::{EpubError, WebBook};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

const KEPT: usize = 3;

#[derive(Default)]
pub(crate) struct OpenBooks(Mutex<Vec<(String, Arc<Mutex<WebBook>>)>>);

impl OpenBooks {
    /// `key` changes when the file does
    pub fn open(&self, path: &Path, key: &str) -> Result<Arc<Mutex<WebBook>>, EpubError> {
        let list = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, view)) = list().iter().find(|(k, _)| k == key) {
            return Ok(view.clone());
        }
        let view = Arc::new(Mutex::new(WebBook::open(path)?));
        let mut list = list();
        list.truncate(KEPT - 1);
        list.insert(0, (key.to_owned(), view.clone()));
        Ok(view)
    }
}
