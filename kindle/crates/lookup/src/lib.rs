//! Dictionary lookup for a selected word, in the process that asks.
//!
//! Dictionaries are StarDict ones, searched by the engine in `engine/`, whose
//! results are those of `sdcv` as KOReader runs it. Nothing is read until
//! the first lookup, and [`Dictionaries::release`] gives it all back.

mod choice;
mod clean;
mod markup;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kashkol_sdcv_engine::dictionary_set::{DictionarySet, Hit};
use kashkol_sdcv_engine::{Host, base_forms};

pub use choice::{Choice, Listed, listed};
pub use clean::clean;
pub use markup::{Block, Kind, Script, Span, blocks};

/// Warnings kept until `problems` is asked for.
const MAX_PROBLEMS: usize = 100;

/// The language of the book, whose dictionaries answer first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Bangla,
    Urdu,
    Other,
}

impl Language {
    /// From a book's language tag, such as `en-GB`, `bn` or `urd`.
    pub fn from_tag(tag: &str) -> Self {
        let first = tag.split(['-', '_']).next().unwrap_or_default();
        match first.to_ascii_lowercase().as_str() {
            "en" | "eng" | "english" => Self::English,
            "bn" | "ben" | "bengali" => Self::Bangla,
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
            ("bengali", Self::Bangla),
            ("bangla", Self::Bangla),
            ("বাংলা", Self::Bangla),
            ("urdu", Self::Urdu),
            ("اردو", Self::Urdu),
        ]
        .into_iter()
        .filter_map(|(word, language)| Some((name.find(word)?, language)))
        .min_by_key(|&(at, _)| at)
        .map_or(Self::Other, |(_, language)| language)
    }
}

/// One dictionary's article for a word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Article {
    pub headword: String,
    pub dictionary: String,
    pub blocks: Vec<Block>,
}

/// How the articles of a lookup were found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// The word itself, a synonym, or another case or English ending of it.
    Direct,
    /// This likely dictionary form of an Urdu word.
    BaseForm(String),
    /// The closest headwords, which were asked for.
    Close,
    Nothing,
    /// There are dictionaries, and every one is switched off.
    AllOff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookupResult {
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
    set: Option<DictionarySet>,
    app: Arc<App>,
    used: Option<Instant>,
    choice: Choice,
}

fn name(set: &DictionarySet, at: usize) -> String {
    String::from_utf8_lossy(set.name(at)).into_owned()
}

impl Dictionaries {
    /// Costs nothing: no file is touched.
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            set: None,
            app: Arc::new(App::default()),
            used: None,
            choice: Choice::default(),
        }
    }

    /// Which dictionaries the lookups from now on ask, and how. What is off is
    /// never opened.
    pub fn choose(&mut self, choice: Choice) {
        if choice != self.choice {
            // One now off is closed.
            self.set = None;
            self.choice = choice;
        }
    }

    fn take_set(&mut self) -> DictionarySet {
        self.set.take().unwrap_or_else(|| {
            let host: Arc<dyn Host> = self.app.clone();
            DictionarySet::plan(&self.folder, None, true, host)
        })
    }

    /// The names of the dictionaries, from their `.ifo` files.
    pub fn names(&mut self) -> Vec<String> {
        *locked(&self.app.cancel) = Cancel::default();
        let set = self.take_set();
        let names = (0..set.len()).map(|at| name(&set, at)).collect();
        self.set = Some(set);
        names
    }

    /// What has gone wrong with dictionary files since the last call.
    pub fn problems(&mut self) -> Vec<String> {
        std::mem::take(&mut locked(&self.app.problems))
    }

    /// Closes every file and frees every index and buffer, for when memory is
    /// low. The next lookup reads them again.
    pub fn release(&mut self) {
        self.set = None;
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

    /// Looks up the selected text, passing each article to `found` as soon as it
    /// is read: the book language's dictionaries first. If nothing is found,
    /// Urdu base forms are tried, and then, only if `close_words`, the closest
    /// headwords (which reads every index through).
    pub fn lookup(
        &mut self,
        selected: &str,
        language: Language,
        close_words: bool,
        cancel: &Cancel,
        mut found: impl FnMut(Article),
    ) -> Result<LookupResult, Cancelled> {
        *locked(&self.app.cancel) = cancel.clone();
        let word = clean(selected);
        let mut set = self.take_set();
        let names: Vec<String> = (0..set.len()).map(|at| name(&set, at)).collect();
        let order = choice::order(&names, &self.choice, language);
        set.set_endings(self.choice.base_forms);
        let how = if word.is_empty() {
            How::Nothing
        } else if order.is_empty() && !names.is_empty() {
            How::AllOff
        } else {
            let asked = Asked {
                order: &order,
                base_forms: self.choice.base_forms,
                close_words,
            };
            search(&mut set, &word, &asked, cancel, &mut found)
        };
        self.set = Some(set);
        self.used = Some(Instant::now());
        if cancel.is_cancelled() {
            return Err(Cancelled);
        }
        Ok(LookupResult { word, how })
    }
}

/// What a search goes through.
struct Asked<'a> {
    order: &'a [usize],
    base_forms: bool,
    close_words: bool,
}

fn search(
    set: &mut DictionarySet,
    word: &str,
    asked: &Asked<'_>,
    cancel: &Cancel,
    found: &mut impl FnMut(Article),
) -> How {
    let order = asked.order;
    let mut any = false;
    for &at in order {
        let hits = set.find_in(at, word.as_bytes());
        any |= emit(set, hits, cancel, found);
    }
    if any {
        return How::Direct;
    }
    if asked.base_forms && base_forms::has_arabic(word.as_bytes()) {
        for guess in base_forms::guesses(word.as_bytes()) {
            for &at in order {
                let hits = set.find_in(at, &guess);
                any |= emit(set, hits, cancel, found);
            }
            if any {
                return How::BaseForm(String::from_utf8_lossy(&guess).into_owned());
            }
        }
    }
    if asked.close_words && !cancel.is_cancelled() {
        let hits = set.close_words_in(word.as_bytes(), order);
        if emit(set, hits, cancel, found) {
            return How::Close;
        }
    }
    How::Nothing
}

/// Reads and passes on the articles; says whether there was any.
fn emit(
    set: &mut DictionarySet,
    hits: Vec<Hit>,
    cancel: &Cancel,
    found: &mut impl FnMut(Article),
) -> bool {
    let mut any = false;
    for hit in hits {
        if cancel.is_cancelled() {
            break;
        }
        let Some((headword, fields)) = set.article(hit) else {
            continue;
        };
        let fields = fields.iter().map(|(kind, text)| (*kind, text.as_slice()));
        found(Article {
            headword: String::from_utf8_lossy(&headword).into_owned(),
            dictionary: name(set, hit.0),
            blocks: blocks(fields),
        });
        any = true;
    }
    any
}
