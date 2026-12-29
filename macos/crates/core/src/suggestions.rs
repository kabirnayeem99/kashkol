//! Changes suggested by AI agents. They are files in the library, so that the
//! MCP server, which is another process, never edits a book itself: only the
//! app applies them, after the user agrees.

use crate::{Error, Result};
use kashkol_library::{Book, DetailsChange, EditionId, HardcoverId, Library};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const FOLDER: &str = "proposals";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub id: String,
    /// Unix seconds
    pub created_at: u64,
    pub book_id: i64,
    pub book_uuid: String,
    pub book_title: String,
    pub update: DetailsChange,
    /// Which book of hardcover.app this one is, instead of an update
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardcover: Option<HardcoverChoice>,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardcoverChoice {
    pub book: HardcoverId,
    pub edition: Option<EditionId>,
}

#[derive(Clone)]
pub struct Suggestions {
    library: Library,
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

impl Suggestions {
    pub fn new(library: Library) -> Self {
        Self { library }
    }

    fn folder(&self) -> PathBuf {
        self.library.folder().join(".library").join(FOLDER)
    }

    fn path(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
            return Err(Error::SuggestionNotFound);
        }
        Ok(self.folder().join(format!("{id}.json")))
    }

    pub fn add(&self, book_id: i64, update: DetailsChange, reason: String) -> Result<Suggestion> {
        if update == DetailsChange::default() {
            return Err(Error::EmptySuggestion);
        }
        self.put(book_id, update, None, reason)
    }

    pub fn add_hardcover(
        &self,
        book_id: i64,
        choice: HardcoverChoice,
        reason: String,
    ) -> Result<Suggestion> {
        self.put(book_id, DetailsChange::default(), Some(choice), reason)
    }

    fn put(
        &self,
        book_id: i64,
        update: DetailsChange,
        hardcover: Option<HardcoverChoice>,
        reason: String,
    ) -> Result<Suggestion> {
        let book = self.library.book(book_id)?;
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let suggestion = Suggestion {
            id: format!(
                "{}-{}-{}",
                now.as_millis(),
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ),
            created_at: now.as_secs(),
            book_id,
            book_uuid: book.uuid,
            book_title: book.title,
            update,
            hardcover,
            reason,
        };
        let path = self.path(&suggestion.id)?;
        let folder = self.folder();
        fs::create_dir_all(&folder).map_err(io(&folder))?;
        let json =
            serde_json::to_vec_pretty(&suggestion).map_err(|e| Error::DamagedSuggestion {
                path: path.clone(),
                reason: e.to_string(),
            })?;
        let part = path.with_extension("part");
        fs::File::create(&part)
            .and_then(|mut f| f.write_all(&json).and_then(|()| f.sync_all()))
            .and_then(|()| fs::rename(&part, &path))
            .map_err(io(&path))?;
        Ok(suggestion)
    }

    pub fn list(&self) -> Result<Vec<Suggestion>> {
        let folder = self.folder();
        let entries = match fs::read_dir(&folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries.map_err(io(&folder))?,
        };
        let mut ans = Vec::new();
        for entry in entries {
            let path = entry.map_err(io(&folder))?.path();
            if path.extension().is_some_and(|e| e == "json") {
                match read(&path) {
                    Err(Error::SuggestionNotFound) => {}
                    suggestion => ans.push(suggestion?),
                }
            }
        }
        ans.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        Ok(ans)
    }

    pub fn accept(&self, id: &str) -> Result<Book> {
        let path = self.path(id)?;
        let suggestion = read(&path)?;
        let book = self
            .library
            .book_by_uuid(suggestion.book_uuid)?
            .ok_or(kashkol_library::Error::BookNotFound(suggestion.book_id))?;
        let book = match suggestion.hardcover {
            Some(choice) => {
                let choice = Some((choice.book, choice.edition));
                kashkol_hardcover::link_book(&self.library, book.id, choice)?;
                book
            }
            None => self.library.update(book.id, suggestion.update)?,
        };
        fs::remove_file(&path).map_err(io(&path))?;
        Ok(book)
    }

    pub fn reject(&self, id: &str) -> Result<()> {
        let path = self.path(id)?;
        match fs::remove_file(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => Err(Error::SuggestionNotFound),
            ans => ans.map_err(io(&path)),
        }
    }
}

fn read(path: &Path) -> Result<Suggestion> {
    let json = match fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(Error::SuggestionNotFound),
        json => json.map_err(io(path))?,
    };
    serde_json::from_slice(&json).map_err(|e| Error::DamagedSuggestion {
        path: path.to_owned(),
        reason: e.to_string(),
    })
}
