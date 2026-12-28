//! Where the card's answers come from: [`Services`], or a test.

use kashkol_services::lookup::{Article as DictionaryArticle, How, Language};
use kashkol_services::wiki::{Article, Error, Search, Summary};
use kashkol_services::{Task, Token, Workers};
use std::sync::Arc;

/// An answer on its way.
pub trait Pending<T> {
    fn try_take(&self) -> Option<T>;

    /// Stops the work and returns once it has ended.
    fn stop(self: Box<Self>);
}

impl<R, T: Token> Pending<R> for Task<R, T> {
    fn try_take(&self) -> Option<R> {
        Task::try_take(self)
    }

    fn stop(self: Box<Self>) {
        self.cancel();
        let _ = self.wait();
    }
}

/// What the dictionaries say of a word.
pub struct Meanings {
    pub entries: Vec<DictionaryArticle>,
    pub how: How,
}

type Answer<T> = Box<dyn Pending<T>>;

pub trait Source {
    fn lookup(&self, word: String, language: Language) -> Answer<Meanings>;
    fn search(&self, word: String, book_language: String) -> Answer<Result<Search, Error>>;
    fn summary(&self, language: String, title: String) -> Answer<Result<Summary, Error>>;
    fn article(&self, language: String, title: String) -> Answer<Result<Arc<Article>, Error>>;
}

/// Each job frees what it opened or cached before it ends.
impl Source for Workers {
    fn lookup(&self, word: String, language: Language) -> Answer<Meanings> {
        Box::new(self.dictionary.run(move |dictionaries, cancel| {
            let mut entries = Vec::new();
            let request = dictionaries.lookup(&word, language, false, cancel, |entry| {
                entries.push(entry);
            });
            dictionaries.release();
            Meanings {
                entries,
                how: request.map_or(How::Nothing, |o| o.how),
            }
        }))
    }

    fn search(&self, word: String, book_language: String) -> Answer<Result<Search, Error>> {
        Box::new(self.wikipedia.run(move |wikipedia, cancel| {
            let answer = wikipedia.search(&word, &book_language, cancel);
            wikipedia.clear_cache();
            answer
        }))
    }

    fn summary(&self, language: String, title: String) -> Answer<Result<Summary, Error>> {
        Box::new(self.wikipedia.run(move |wikipedia, cancel| {
            let answer = wikipedia.summary(&language, &title, cancel);
            wikipedia.clear_cache();
            answer
        }))
    }

    fn article(&self, language: String, title: String) -> Answer<Result<Arc<Article>, Error>> {
        Box::new(self.wikipedia.run(move |wikipedia, cancel| {
            let answer = wikipedia.article(&language, &title, cancel);
            wikipedia.clear_cache();
            answer
        }))
    }
}

/// A job that is stopped when dropped.
pub(crate) struct Job<T>(Option<Answer<T>>);

impl<T> Job<T> {
    pub(crate) fn new(pending: Answer<T>) -> Self {
        Self(Some(pending))
    }

    pub(crate) fn try_take(&mut self) -> Option<T> {
        let answer = self.0.as_ref()?.try_take()?;
        self.0 = None;
        Some(answer)
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        if let Some(pending) = self.0.take() {
            pending.stop();
        }
    }
}
