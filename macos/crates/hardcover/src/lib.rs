//! Reading status on hardcover.app, for those who switch it on: signing in with
//! OAuth, matching books, and sending what changed. Nothing here runs, asks or
//! reads anything while it is off or has no client id.

mod api;
mod http;
mod oauth;
mod send;

pub use api::Candidate;
pub use oauth::{TokenStore, Tokens};
pub use send::{Sent, Unclear};

use kashkol_library::{EditionId, HardcoverId, Library, ReadingStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

/// The app's public id at Hardcover. While it is empty, there is no feature.
pub const CLIENT_ID: &str = "";

/// What the app may do, and no more
pub const SCOPES: &str =
    "read:me:content read:catalog:search read:catalog:data read:library write:library";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub client_id: String,
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub graphql: String,
    pub issuer: String,
}

impl Config {
    pub fn hardcover() -> Self {
        let api = "https://api.hardcover.app";
        Self {
            client_id: CLIENT_ID.into(),
            authorize: "https://hardcover.app/oauth2/authorize".into(),
            token: format!("{api}/oauth2/token"),
            revoke: format!("{api}/oauth2/revoke"),
            graphql: format!("{api}/v1/graphql"),
            issuer: api.into(),
        }
    }

    pub fn available(&self) -> bool {
        !self.client_id.is_empty()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Sign in to Hardcover again")]
    SignInAgain,
    #[error("Hardcover cannot be reached now")]
    Later,
    #[error("Signing in did not work: {0}")]
    SignIn(String),
    #[error(transparent)]
    Library(#[from] kashkol_library::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What is known without asking Hardcover
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Status {
    pub on: bool,
    /// Signed in, as far as the library knows
    pub connected: bool,
    /// Books linked to one at Hardcover
    pub linked: u32,
    /// Books whose changes are still to be sent
    pub waiting: u32,
    /// Books that need the user's choice
    pub unclear: u32,
    /// Books finished before that can still be sent
    pub finished_before: u32,
}

pub struct Hardcover<S> {
    config: Config,
    library: Library,
    store: S,
    /// One run at a time; another asked meanwhile follows it
    running: Mutex<()>,
    again: AtomicBool,
    /// Switched off or signed out: a run under way ends
    stop: AtomicBool,
    cancelled: AtomicBool,
    /// Nothing is sent before this, after Hardcover said to wait
    not_before: Mutex<(Option<Instant>, u32)>,
}

impl<S: TokenStore> Hardcover<S> {
    pub fn new(config: Config, library: Library, store: S) -> Self {
        Self {
            config,
            library,
            store,
            running: Mutex::new(()),
            again: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            not_before: Mutex::new((None, 0)),
        }
    }

    pub fn store(&self) -> &S {
        &self.store
    }

    pub fn set_on(&self, on: bool) -> Result<()> {
        self.stop.store(!on, Ordering::SeqCst);
        if self.config.available() {
            self.library.set_hardcover(on)?;
        }
        Ok(())
    }

    pub fn is_signed_in(&self) -> bool {
        self.config.available() && self.store.load().is_some()
    }

    /// Opens the browser through `open` and waits for the user to agree there
    pub fn sign_in(&self, open: &dyn Fn(&str)) -> Result<()> {
        if !self.config.available() {
            return Ok(());
        }
        self.cancelled.store(false, Ordering::SeqCst);
        let tokens = oauth::sign_in(&self.config, open, &self.cancelled)?;
        self.stop.store(false, Ordering::SeqCst);
        self.store.save(&tokens);
        self.library.set_hardcover_connected(true)?;
        *lock(&self.not_before) = (None, 0);
        Ok(())
    }

    /// Ends a sign-in that waits for the browser
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Takes the access back at Hardcover, as far as it can be reached, and
    /// forgets it here
    pub fn sign_out(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(tokens) = self.store.load() {
            oauth::revoke(&self.config, &tokens);
        }
        self.store.delete();
        // Only what agents are told, so a failure to note it does not matter
        let _ = self.library.set_hardcover_connected(false);
    }

    pub fn status(&self) -> Result<Status> {
        status(&self.library)
    }

    /// Sends books finished before sending was switched on, too
    pub fn send_finished_too(&self) -> Result<()> {
        Ok(self.library.set_hardcover_backfill(true)?)
    }

    /// Books that may be one of several at Hardcover, for the user to choose
    pub fn books_to_choose(&self) -> Result<Vec<Unclear>> {
        send::books_to_choose(&self.library)
    }

    /// Links a book to the chosen one, or with `None` to none of them
    pub fn choose(&self, book_id: i64, choice: Choice) -> Result<()> {
        link_book(&self.library, book_id, choice)
    }

    pub fn leave_out(&self, book_id: i64) -> Result<()> {
        let mut row = self.library.hardcover_link(book_id)?.unwrap_or_default();
        row.left_out = true;
        row.candidates = None;
        Ok(self.library.set_hardcover_link(book_id, &row)?)
    }

    /// Sends what changed since the last time. It asks and sends nothing while
    /// switched off or signed out. Blocks, and waits where Hardcover asks to,
    /// so it belongs on a thread of low priority.
    pub fn send(&self) -> Result<Sent> {
        if !self.config.available() {
            return Ok(Sent::default());
        }
        let Ok(_running) = self.running.try_lock() else {
            self.again.store(true, Ordering::SeqCst);
            return Ok(Sent::default());
        };
        let mut all = Sent::default();
        loop {
            self.again.store(false, Ordering::SeqCst);
            let sent = send::run(self)?;
            all.books += sent.books;
            all.unclear = sent.unclear;
            if !self.again.load(Ordering::SeqCst) {
                return Ok(all);
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The status, from the library alone
pub fn status(library: &Library) -> Result<Status> {
    let Some(since) = library.hardcover_since()? else {
        return Ok(Status::default());
    };
    let backfill = library.hardcover_backfill()?;
    let mut status = Status {
        on: true,
        connected: library.hardcover_connected()?,
        ..Status::default()
    };
    for entry in library.hardcover_books()? {
        let link = entry.link.clone().unwrap_or_default();
        if link.left_out {
            continue;
        }
        if link.book.is_some() {
            status.linked += 1;
        }
        if link.candidates.as_deref().is_some_and(|c| c != "[]") && link.book.is_none() {
            status.unclear += 1;
        } else if send::is_due(&entry, &since, backfill) && link.candidates.is_none() {
            status.waiting += 1;
        }
        status.finished_before += u32::from(send::finished_before(&entry, &since));
    }
    Ok(status)
}

/// The books that wait for the user's choice, from the library alone
pub fn books_to_choose(library: &Library) -> Result<Vec<Unclear>> {
    send::books_to_choose(library)
}

/// Links a book to one at Hardcover, or with `None` to none
pub fn link_book(library: &Library, book_id: i64, choice: Choice) -> Result<()> {
    let mut row = library.hardcover_link(book_id)?.unwrap_or_default();
    match choice {
        Some((book, edition)) => {
            (row.book, row.edition) = (Some(book), edition);
            row.candidates = None;
            row.left_out = false;
        }
        // Not asked for again
        None => row.candidates = Some("[]".into()),
    }
    Ok(library.set_hardcover_link(book_id, &row)?)
}

/// The book at Hardcover, with the edition if one is known
pub type Found = (HardcoverId, Option<EditionId>);

/// `None` is "none of these"
pub type Choice = Option<Found>;

/// The status ids of a book at Hardcover
mod there {
    pub const READING: i64 = 2;
    pub const READ: i64 = 3;
    pub const PAUSED: i64 = 4;
    pub const DID_NOT_FINISH: i64 = 5;
    pub const IGNORED: i64 = 6;
}

/// The status as it is named at Hardcover
fn status_id(status: ReadingStatus) -> i64 {
    if status == ReadingStatus::Finished {
        there::READ
    } else {
        there::READING
    }
}
