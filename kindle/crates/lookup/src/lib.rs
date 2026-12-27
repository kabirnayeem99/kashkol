//! Dictionary lookup for a selected word, in the process that asks.
//!
//! Dictionaries are StarDict ones, searched by the engine in `engine/`, whose
//! results are those of `sdcv` as KOReader runs it. Nothing is read until
//! the first lookup, and [`Dictionaries::release`] gives it all back.

mod clean;
mod markup;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kashkol_sdcv_engine::library::{Hit, Library};
use kashkol_sdcv_engine::{Host, base_forms};

pub use clean::clean;
pub use markup::{Block, Kind, Script, Span, blocks};

/// Warnings kept until `problems` is asked for.
const MAX_PROBLEMS: usize = 100;

/// The language of the book, whose dictionaries answer first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Bengali,
    Urdu,
    Other,
}

impl Language {
    /// From a book's language tag, such as `en-GB`, `bn` or `urd`.
    pub fn from_tag(tag: &str) -> Self {
        let first = tag.split(['-', '_']).next().unwrap_or_default();
        match first.to_ascii_lowercase().as_str() {
            "en" | "eng" | "english" => Self::English,
            "bn" | "ben" | "bengali" => Self::Bengali,
            "ur" | "urd" | "urdu" => Self::Urdu,
            _ => Self::Other,
        }
    }

    /// The language of a dictionary's headwords, taken to be the one its name
    /// gives first: "Urdu-English" has Urdu headwords.
    fn of_dictionary(name: &str) -> Self {
        let name = name.to_lowercase();
        [
            ("english", Self::English),
            ("bengali", Self::Bengali),
            ("bangla", Self::Bengali),
            ("বাংলা", Self::Bengali),
            ("urdu", Self::Urdu),
            ("اردو", Self::Urdu),
        ]
        .into_iter()
        .filter_map(|(word, language)| Some((name.find(word)?, language)))
        .min_by_key(|&(at, _)| at)
        .map_or(Self::Other, |(_, language)| language)
    }
}

/// One dictionary's article.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub headword: String,
    pub dictionary: String,
    pub blocks: Vec<Block>,
}

/// How the entries of a lookup were found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// The word itself, a synonym, or another case or English ending of it.
    Direct,
    /// This likely dictionary form of an Urdu word.
    BaseForm(String),
    /// The closest headwords, which were asked for.
    Close,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// What was looked up, after cleaning.
    pub word: String,
    pub how: How,
}

/// Stops a lookup from another thread. Use a new one for each lookup.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Relaxed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled;

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the lookup was cancelled")
    }
}

impl std::error::Error for Cancelled {}

#[derive(Default)]
struct App {
    cancel: Mutex<Cancel>,
    problems: Mutex<Vec<String>>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Host for App {
    fn warn(&self, message: fmt::Arguments<'_>) {
        let mut problems = locked(&self.problems);
        if problems.len() < MAX_PROBLEMS {
            problems.push(message.to_string());
        }
    }

    fn stop(&self) -> bool {
        locked(&self.cancel).is_cancelled()
    }
}

/// The dictionaries under one folder.
pub struct Dictionaries {
    folder: PathBuf,
    /// The dictionaries found, with what has been opened of them.
    library: Option<Library>,
    app: Arc<App>,
    used: Option<Instant>,
}

fn name(library: &Library, at: usize) -> String {
    String::from_utf8_lossy(library.name(at)).into_owned()
}

impl Dictionaries {
    /// Costs nothing: no file is touched.
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            library: None,
            app: Arc::new(App::default()),
            used: None,
        }
    }

    fn take_library(&mut self) -> Library {
        self.library.take().unwrap_or_else(|| {
            let host: Arc<dyn Host> = self.app.clone();
            Library::plan(&self.folder, None, true, host)
        })
    }

    /// The names of the dictionaries, from their `.ifo` files.
    pub fn names(&mut self) -> Vec<String> {
        *locked(&self.app.cancel) = Cancel::default();
        let library = self.take_library();
        let names = (0..library.len()).map(|at| name(&library, at)).collect();
        self.library = Some(library);
        names
    }

    /// What has gone wrong with dictionary files since the last call.
    pub fn problems(&mut self) -> Vec<String> {
        std::mem::take(&mut locked(&self.app.problems))
    }

    /// Closes every file and frees every index and buffer, for when memory is
    /// low. The next lookup reads them again.
    pub fn release(&mut self) {
        self.library = None;
        self.used = None;
    }

    /// Releases if nothing was looked up for `idle`; says whether it did.
    pub fn release_if_idle(&mut self, idle: Duration) -> bool {
        let release = self.used.is_some_and(|used| used.elapsed() >= idle);
        if release {
            self.release();
        }
        release
    }

    /// Looks up the selected text, passing each entry to `found` as soon as it
    /// is read: the book language's dictionaries first. If nothing is found,
    /// Urdu base forms are tried, and then, only if `close_words`, the closest
    /// headwords (which reads every index through).
    pub fn lookup(
        &mut self,
        selected: &str,
        language: Language,
        close_words: bool,
        cancel: &Cancel,
        mut found: impl FnMut(Entry),
    ) -> Result<Outcome, Cancelled> {
        *locked(&self.app.cancel) = cancel.clone();
        let word = clean(selected);
        let mut library = self.take_library();
        let mut order: Vec<usize> = (0..library.len()).collect();
        order.sort_by_key(|&at| Language::of_dictionary(&name(&library, at)) != language);
        let how = if word.is_empty() {
            How::Nothing
        } else {
            search(&mut library, &word, &order, close_words, cancel, &mut found)
        };
        self.library = Some(library);
        self.used = Some(Instant::now());
        if cancel.is_cancelled() {
            return Err(Cancelled);
        }
        Ok(Outcome { word, how })
    }
}

fn search(
    library: &mut Library,
    word: &str,
    order: &[usize],
    close_words: bool,
    cancel: &Cancel,
    found: &mut impl FnMut(Entry),
) -> How {
    let mut any = false;
    for &at in order {
        let hits = library.find_in(at, word.as_bytes());
        any |= emit(library, hits, cancel, found);
    }
    if any {
        return How::Direct;
    }
    if base_forms::has_arabic(word.as_bytes()) {
        for guess in base_forms::guesses(word.as_bytes()) {
            for &at in order {
                let hits = library.find_in(at, &guess);
                any |= emit(library, hits, cancel, found);
            }
            if any {
                return How::BaseForm(String::from_utf8_lossy(&guess).into_owned());
            }
        }
    }
    if close_words && !cancel.is_cancelled() {
        let hits = library.close_words_in(word.as_bytes(), order);
        if emit(library, hits, cancel, found) {
            return How::Close;
        }
    }
    How::Nothing
}

/// Reads and passes on the articles; says whether there was any.
fn emit(
    library: &mut Library,
    hits: Vec<Hit>,
    cancel: &Cancel,
    found: &mut impl FnMut(Entry),
) -> bool {
    let mut any = false;
    for hit in hits {
        if cancel.is_cancelled() {
            break;
        }
        let Some((headword, fields)) = library.article(hit) else {
            continue;
        };
        let fields = fields.iter().map(|(kind, text)| (*kind, text.as_slice()));
        found(Entry {
            headword: String::from_utf8_lossy(&headword).into_owned(),
            dictionary: name(library, hit.0),
            blocks: blocks(fields),
        });
        any = true;
    }
    any
}
