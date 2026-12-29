//! Sending what changed: what is there is read first, and nothing there goes
//! back. Hardcover's `api/guides/UpdatingABooksProgress.mdx`.

use crate::api::{self, Candidate, Failed};
use crate::{
    link_book, lock, oauth, status_id, there, Choice, Error, Hardcover, Result, TokenStore,
};
use kashkol_library::{
    Book, EditionId, HardcoverBook, HardcoverId, HardcoverLink, Library, Progress, ReadingStatus,
};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// The longest a run waits between two requests; a longer wait ends it
const MAX_WAIT: Duration = Duration::from_secs(65);
/// Failed waits grow to this at most
const MAX_BACKOFF: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sent {
    pub books: u32,
    pub unclear: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unclear {
    pub book_id: i64,
    pub title: String,
    pub authors: Vec<String>,
    pub candidates: Vec<Candidate>,
}

/// A book on its way is noted as being read, whatever else it is
fn sent_as(status: ReadingStatus) -> ReadingStatus {
    if status == ReadingStatus::Finished {
        ReadingStatus::Finished
    } else {
        ReadingStatus::Reading
    }
}

fn progress(entry: &HardcoverBook) -> Option<Progress> {
    entry.progress.map(Progress::rounded)
}

/// Finished before sending was switched on, and never sent
pub(crate) fn finished_before(entry: &HardcoverBook, since: &str) -> bool {
    let link = entry.link.clone().unwrap_or_default();
    let before = match link.seen_status {
        Some(seen) => seen == ReadingStatus::Finished,
        None => entry.last_read.as_deref().is_none_or(|day| day < since),
    };
    entry.status == ReadingStatus::Finished && !link.sent && !link.left_out && before
}

/// Whether there is something to send about this book
pub(crate) fn is_due(entry: &HardcoverBook, since: &str, backfill: bool) -> bool {
    let link = entry.link.clone().unwrap_or_default();
    if link.left_out {
        return false;
    }
    if backfill && finished_before(entry, since) {
        return true;
    }
    let read_since = entry.last_read.as_deref().is_some_and(|day| day >= since);
    match link.seen_status {
        Some(seen) => {
            let finished = entry.status == ReadingStatus::Finished;
            // A percentage means nothing once finished
            seen != sent_as(entry.status) || (!finished && link.seen_progress != progress(entry))
        }
        // New since then: an old book that only now came from an e-reader is not
        None => read_since,
    }
}

pub(crate) fn books_to_choose(library: &Library) -> Result<Vec<Unclear>> {
    let mut ans = Vec::new();
    for entry in library.hardcover_books()? {
        let Some(link) = entry.link.filter(|r| r.book.is_none() && !r.left_out) else {
            continue;
        };
        let candidates: Vec<Candidate> = link
            .candidates
            .as_deref()
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or_default();
        if !candidates.is_empty() {
            let book = library.book(entry.book_id)?;
            ans.push(Unclear {
                book_id: book.id,
                title: book.title,
                authors: book.authors,
                candidates,
            });
        }
    }
    Ok(ans)
}

fn isbn(book: &Book) -> Option<String> {
    let text = book.identifiers.get("isbn")?;
    let isbn: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, 'x' | 'X'))
        .collect::<String>()
        .to_uppercase();
    matches!(isbn.len(), 10 | 13).then_some(isbn)
}

fn number(book: &Book, kind: &str) -> Option<i64> {
    book.identifiers.get(kind)?.trim().parse().ok()
}

/// A run: the requests of one go share the token and the pace
struct SendRun<'a, S> {
    hardcover: &'a Hardcover<S>,
    token: String,
    refreshed: bool,
    wait: Duration,
}

impl<S: TokenStore> SendRun<'_, S> {
    fn new_token(&mut self) -> Result<()> {
        let store = &self.hardcover.store;
        let old = store.load().ok_or(Error::SignInAgain)?;
        match oauth::refresh(&self.hardcover.config, &old) {
            Ok(new) => {
                // Signed out meanwhile: the new pair goes too
                if self.hardcover.stop.load(Ordering::SeqCst) {
                    oauth::revoke(&self.hardcover.config, &new);
                    return Err(Error::Later);
                }
                store.save(&new);
                self.token = new.access;
                self.refreshed = true;
                Ok(())
            }
            Err(Error::SignInAgain) => {
                store.delete();
                self.hardcover.library.set_hardcover_connected(false)?;
                Err(Error::SignInAgain)
            }
            Err(e) => Err(e),
        }
    }

    fn ask(&mut self, query: &str, variables: Value) -> Result<Value> {
        // Waits as asked, in short steps, so that switching off ends it
        let until = Instant::now() + self.wait;
        loop {
            if self.hardcover.stop.load(Ordering::SeqCst) {
                return Err(Error::Later);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            if self.wait > MAX_WAIT {
                return Err(self.back_off(Some(self.wait)));
            }
            std::thread::sleep(left.min(Duration::from_millis(200)));
        }
        loop {
            match api::request(
                &self.hardcover.config,
                &self.token,
                query,
                variables.clone(),
            ) {
                Ok(answer) => {
                    self.wait = answer.wait;
                    *lock(&self.hardcover.not_before) = (None, 0);
                    return Ok(answer.data);
                }
                Err(Failed::Token) if !self.refreshed => self.new_token()?,
                Err(Failed::Token) => return Err(Error::SignInAgain),
                Err(Failed::Later(wait)) => return Err(self.back_off(wait)),
            }
        }
    }

    /// Nothing more for a while, longer each time
    fn back_off(&self, asked: Option<Duration>) -> Error {
        let mut not_before = lock(&self.hardcover.not_before);
        let grown = Duration::from_secs(30 << not_before.1.min(7)).min(MAX_BACKOFF);
        let wait = grown.max(asked.unwrap_or_default());
        *not_before = (Some(Instant::now() + wait), not_before.1 + 1);
        Error::Later
    }

    /// A mutation. Its answer may say that it did not work: false then
    fn change(&mut self, field: &str, query: &str, variables: Value) -> Result<bool> {
        let answer = self.ask(query, variables)?;
        Ok(answer[field].is_object() && answer[field]["error"].is_null())
    }

    fn edition(&mut self, query: &str, variables: Value) -> Result<Choice> {
        let found = self.ask(query, variables)?;
        let edition = &found["editions"][0];
        Ok(edition["book_id"]
            .as_i64()
            .map(|book| (HardcoverId(book), edition["id"].as_i64().map(EditionId))))
    }

    /// The book at Hardcover, by its identifiers only
    fn identify(&mut self, book: &Book) -> Result<Choice> {
        if let Some(isbn) = isbn(book) {
            let query = if isbn.len() == 13 {
                api::BY_ISBN13
            } else {
                api::BY_ISBN10
            };
            if let Some(found) = self.edition(query, json!({ "isbn": isbn }))? {
                return Ok(Some(found));
            }
        }
        if let Some(id) = number(book, "hardcover-edition") {
            if let Some(found) = self.edition(api::BY_EDITION, json!({ "id": id }))? {
                return Ok(Some(found));
            }
        }
        Ok(number(book, "hardcover-id").map(|book| (HardcoverId(book), None)))
    }

    /// Books it may be by its title and author
    fn suggest(&mut self, book: &Book) -> Result<Vec<Candidate>> {
        let author = book.authors.first().map_or("", String::as_str);
        let query = format!("{} {author}", book.title);
        let found = self.ask(api::SEARCH, json!({ "query": query.trim() }))?;
        let ids: Vec<i64> = found["search"]["ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_i64().or_else(|| id.as_str()?.parse().ok()))
            .take(5)
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let books = self.ask(api::BOOKS, json!({ "ids": ids }))?;
        Ok(api::candidates(&books, &ids))
    }

    fn pages(&mut self, edition: EditionId) -> Result<Option<i64>> {
        let found = self.ask(api::EDITION_PAGES, json!({ "id": edition }))?;
        Ok(found["editions"][0]["pages"].as_i64())
    }

    /// Brings Hardcover up to where the book is, never back. False if it
    /// refused, which may be so for this book only.
    fn update(
        &mut self,
        user: i64,
        entry: &HardcoverBook,
        row: &HardcoverLink,
        old: bool,
    ) -> Result<bool> {
        let Some(book) = row.book else {
            return Ok(false);
        };
        let want = status_id(entry.status);
        let variables = json!({ "user": user, "book": book });
        let there = self.ask(api::ENTRY, variables.clone())?;
        let there = there["user_books"].get(0).cloned();
        let status = there.as_ref().and_then(|b| b["status_id"].as_i64());
        // Read stays read and Ignored ignored; what the user put aside stays
        // so while it is only being read
        let leave = match status {
            Some(there::READ | there::IGNORED) => true,
            Some(there::PAUSED | there::DID_NOT_FINISH) => want == there::READING,
            _ => false,
        };
        if leave {
            return Ok(true);
        }
        let changed = status != Some(want);
        let done = match &there {
            None => {
                let mut object = json!({ "book_id": book, "status_id": want });
                if let Some(edition) = row.edition {
                    object["edition_id"] = edition.0.into();
                }
                self.change("insert_user_book", api::ADD, json!({ "object": object }))?
            }
            Some(there) if changed => {
                let variables = json!({ "id": there["id"], "status": want });
                self.change("update_user_book", api::SET_STATUS, variables)?
            }
            Some(_) => true,
        };
        // A read finished just now is dated the day the book was, if known.
        // Of an old book that is new there, the day it was begun is not.
        let date = want == there::READ && changed && (old || entry.last_read.is_some());
        if !done
            || !(date
                || want == there::READING && progress(entry).unwrap_or_default() > Progress::NONE)
        {
            return Ok(done);
        }
        // The read that the server began or finished
        let there = if changed {
            self.ask(api::ENTRY, variables)?["user_books"][0].clone()
        } else {
            there.unwrap_or_default()
        };
        let read = &there["user_book_reads"][0];
        let Some(id) = read["id"].as_i64() else {
            return Ok(true);
        };
        if date {
            let query = if status.is_none() {
                api::SET_DATES
            } else {
                api::SET_FINISHED
            };
            let variables = json!({ "id": id, "finished": entry.last_read });
            return self.change("update_user_book_read", query, variables);
        }
        if !read["finished_at"].is_null() {
            return Ok(true);
        }
        let pages = match read["edition"]["pages"].as_i64() {
            Some(pages) => Some(pages),
            None => match row
                .edition
                .or_else(|| there["edition_id"].as_i64().map(EditionId))
            {
                Some(edition) => self.pages(edition)?,
                None => None,
            },
        };
        // Without the edition's length there is no page to tell
        let Some(pages) = pages.filter(|p| *p > 1) else {
            return Ok(true);
        };
        // The last page would mark it as read, which only finishing does
        let page = progress(entry).unwrap_or_default().of_pages(pages);
        let page = page.clamp(0, pages - 1);
        if page <= read["progress_pages"].as_i64().unwrap_or(0) {
            return Ok(true);
        }
        let variables = json!({ "id": id, "pages": page });
        self.change("update_user_book_read", api::SET_PAGES, variables)
    }
}

pub(crate) fn run<S: TokenStore>(hardcover: &Hardcover<S>) -> Result<Sent> {
    let library = &hardcover.library;
    let Some(since) = library.hardcover_since()? else {
        return Ok(Sent::default());
    };
    if lock(&hardcover.not_before)
        .0
        .is_some_and(|until| Instant::now() < until)
    {
        return Ok(Sent::default());
    }
    let backfill = library.hardcover_backfill()?;
    let due: Vec<HardcoverBook> = library
        .hardcover_books()?
        .into_iter()
        .filter(|e| is_due(e, &since, backfill))
        .collect();
    if due.is_empty() {
        if backfill {
            library.set_hardcover_backfill(false)?;
        }
        return Ok(Sent::default());
    }
    let Some(tokens) = hardcover.store.load() else {
        return Ok(Sent::default());
    };
    let mut run = SendRun {
        hardcover,
        token: tokens.access,
        refreshed: false,
        wait: Duration::ZERO,
    };
    if tokens.expires_at <= oauth::now() + 60 {
        run.new_token()?;
    }
    let mut user = None;
    let mut sent = Sent::default();
    for entry in due {
        let book = library.book(entry.book_id)?;
        let mut link = entry.link.clone().unwrap_or_default();
        if link.book.is_none() {
            // Asked about before: only an id of Hardcover's can settle it now
            let asked = link.candidates.is_some();
            let identified = number(&book, "hardcover-edition").is_some()
                || number(&book, "hardcover-id").is_some();
            if asked && !identified {
                sent.unclear += u32::from(link.candidates.as_deref() != Some("[]"));
                continue;
            }
            match run.identify(&book)? {
                Some((found, edition)) => {
                    link_book(library, book.id, Some((found, edition)))?;
                    (link.book, link.edition, link.candidates) = (Some(found), edition, None);
                }
                None => {
                    if !asked {
                        let candidates = run.suggest(&book)?;
                        link.candidates = serde_json::to_string(&candidates).ok();
                        library.set_hardcover_link(book.id, &link)?;
                    }
                    sent.unclear += 1;
                    continue;
                }
            }
        }
        if user.is_none() {
            let me = run.ask(api::ME, json!({}))?;
            let me = me["me"][0]["id"]
                .as_i64()
                .or_else(|| me["me"]["id"].as_i64());
            user = Some(me.ok_or(Error::Later)?);
        }
        let old = backfill && finished_before(&entry, &since);
        if !run.update(user.unwrap_or_default(), &entry, &link, old)? {
            continue;
        }
        // As it is now: it may have been changed while it was being sent
        let mut row = library.hardcover_link(book.id)?.unwrap_or_default();
        row.seen_status = Some(sent_as(entry.status));
        row.seen_progress = progress(&entry);
        row.sent = true;
        library.set_hardcover_link(book.id, &row)?;
        sent.books += 1;
    }
    if backfill {
        library.set_hardcover_backfill(false)?;
    }
    Ok(sent)
}
