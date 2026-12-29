//! What is asked about a selected word: the word itself, the dictionaries to
//! ask and a way to the network that is shut while Wi-Fi is off.

use std::cell::Cell;
use std::sync::Arc;

use kashkol_services::Workers;
use kashkol_services::lookup::{Choice, Language};
use kashkol_services::wiki::{Article, Error, Search, Summary};
use word_card::{Meanings, Pending, Source};

/// The workers, which reach the network only while Wi-Fi is on.
pub(crate) struct Gated<'a> {
    pub(crate) workers: &'a Workers,
    pub(crate) wifi: bool,
}

struct Ready<T>(Cell<Option<T>>);

impl<T> Pending<T> for Ready<T> {
    fn try_take(&self) -> Option<T> {
        self.0.take()
    }

    fn stop(self: Box<Self>) {}
}

type Answer<T> = Box<dyn Pending<Result<T, Error>>>;

fn offline<T: 'static>() -> Answer<T> {
    Box::new(Ready(Cell::new(Some(Err(Error::NoInternet)))))
}

impl Source for Gated<'_> {
    fn lookup(&self, word: String, language: Language) -> Box<dyn Pending<Meanings>> {
        Source::lookup(self.workers, word, language)
    }

    fn search(&self, word: String, book_language: String) -> Answer<Search> {
        if !self.wifi {
            return offline();
        }
        Source::search(self.workers, word, book_language)
    }

    fn summary(&self, language: String, title: String) -> Answer<Summary> {
        if !self.wifi {
            return offline();
        }
        Source::summary(self.workers, language, title)
    }

    fn article(&self, language: String, title: String) -> Answer<Arc<Article>> {
        if !self.wifi {
            return offline();
        }
        Source::article(self.workers, language, title)
    }
}

/// The word without the punctuation around it. Letters are not looked at, so
/// that no sign of a Bangla or Urdu word is taken off.
pub(crate) fn word(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace() || c.is_ascii_punctuation() || "“”‘’«»—–…।॥۔،؛؟".contains(c)
    })
}

/// Has the chosen dictionaries asked. Jobs run in order: the lookup that
/// follows goes by this.
pub(crate) fn choose_dictionaries(workers: &Workers, choice: Choice) {
    drop(
        workers
            .dictionary
            .run(move |dictionaries, _| dictionaries.choose(choice)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_punctuation_is_taken_off_a_word() {
        assert_eq!(word("“universally,”"), "universally");
        assert_eq!(word("জানালার্।"), "জানালার্");
        assert_eq!(word("چڑیاں۔"), "چڑیاں");
        assert_eq!(word("—"), "");
    }
}
