//! Reading status on hardcover.app. The app keeps the tokens in the keychain;
//! nothing else sees them.

use crate::{failed, LibraryCore, Result};
use kashkol_core::hardcover::{self, Config, Error, Hardcover, TokenStore, Tokens};
use kashkol_core::library::HardcoverId;
use std::sync::Arc;

/// One secret in the macOS keychain
#[uniffi::export(with_foreign)]
pub trait HardcoverKeychain: Send + Sync {
    fn load(&self) -> Option<String>;
    fn save(&self, secret: String);
    fn delete(&self);
}

#[uniffi::export(with_foreign)]
pub trait HardcoverBrowser: Send + Sync {
    fn show(&self, url: String);
}

struct HardcoverTokenStore(Arc<dyn HardcoverKeychain>);

impl TokenStore for HardcoverTokenStore {
    fn load(&self) -> Option<Tokens> {
        serde_json::from_str(&self.0.load()?).ok()
    }

    fn save(&self, tokens: &Tokens) {
        if let Ok(secret) = serde_json::to_string(tokens) {
            self.0.save(secret);
        }
    }

    fn delete(&self) {
        self.0.delete();
    }
}

#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct HardcoverStatus {
    pub signed_in: bool,
    pub linked: u32,
    pub waiting: u32,
    pub unclear: u32,
    pub finished_before: u32,
}

#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct HardcoverSent {
    pub books: u32,
    pub sign_in_again: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct HardcoverCandidate {
    pub book: i64,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct HardcoverUnclear {
    pub book_id: i64,
    pub title: String,
    pub authors: Vec<String>,
    pub candidates: Vec<HardcoverCandidate>,
}

/// False in a build without a client id: nothing of Hardcover is shown then
#[uniffi::export]
pub fn hardcover_available() -> bool {
    Config::hardcover().available()
}

#[derive(uniffi::Object)]
pub struct HardcoverService(Hardcover<HardcoverTokenStore>);

#[uniffi::export]
impl LibraryCore {
    /// Asked for only while switched on, or to switch on
    pub fn hardcover(&self, keychain: Arc<dyn HardcoverKeychain>) -> Arc<HardcoverService> {
        Arc::new(HardcoverService(Hardcover::new(
            Config::hardcover(),
            self.library.clone(),
            HardcoverTokenStore(keychain),
        )))
    }
}

#[uniffi::export]
impl HardcoverService {
    pub fn set_on(&self, on: bool) -> Result<()> {
        self.0.set_on(on).map_err(failed)
    }

    /// Waits for the browser, so not on the main thread
    pub fn sign_in(&self, browser: Arc<dyn HardcoverBrowser>) -> Result<()> {
        self.0
            .sign_in(&|url| browser.show(url.to_owned()))
            .map_err(failed)
    }

    pub fn cancel_sign_in(&self) {
        self.0.cancel();
    }

    pub fn sign_out(&self) {
        self.0.sign_out();
    }

    /// From the library alone
    pub fn status(&self) -> Result<HardcoverStatus> {
        let status = self.0.status().map_err(failed)?;
        Ok(HardcoverStatus {
            signed_in: status.connected,
            linked: status.linked,
            waiting: status.waiting,
            unclear: status.unclear,
            finished_before: status.finished_before,
        })
    }

    /// What cannot be sent now stays for another time, without an error
    pub fn send(&self) -> Result<HardcoverSent> {
        let (books, sign_in_again) = match self.0.send() {
            Ok(sent) => (sent.books, false),
            Err(Error::SignInAgain) => (0, true),
            Err(Error::Later) => (0, false),
            Err(e) => return Err(failed(e)),
        };
        Ok(HardcoverSent {
            books,
            sign_in_again,
        })
    }

    pub fn send_finished_too(&self) -> Result<()> {
        self.0.send_finished_too().map_err(failed)
    }

    pub fn books_to_choose(&self) -> Result<Vec<HardcoverUnclear>> {
        let candidate = |c: hardcover::Candidate| HardcoverCandidate {
            book: c.book.0,
            title: c.title,
            authors: c.authors,
            year: c.year,
        };
        Ok(self
            .0
            .books_to_choose()
            .map_err(failed)?
            .into_iter()
            .map(|u| HardcoverUnclear {
                book_id: u.book_id,
                title: u.title,
                authors: u.authors,
                candidates: u.candidates.into_iter().map(candidate).collect(),
            })
            .collect())
    }

    /// `book` of `None` is "None of these"
    pub fn choose(&self, book_id: i64, book: Option<i64>) -> Result<()> {
        let choice = book.map(|book| (HardcoverId(book), None));
        self.0.choose(book_id, choice).map_err(failed)
    }

    pub fn leave_out(&self, book_id: i64) -> Result<()> {
        self.0.leave_out(book_id).map_err(failed)
    }
}
