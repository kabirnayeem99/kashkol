//! Reading that was noted down while the pages of its book could not yet be
//! counted, told once they can.

use rusqlite::{TransactionBehavior, params};

use crate::{Book, Error, Statistics, session};

/// What was in view from a time on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// A page, counted from 1.
    Page(u32),
    /// Nothing: sleep, a menu, or the book was closed.
    Hidden,
    /// The book was opened again. A page that was never seen to go has no
    /// end, and is not counted.
    Opened,
    /// A place that is no page any more. It ends the page before.
    Unknown,
}

/// One page for one length of time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visit {
    pub page: u32,
    pub start: i64,
    pub duration: u32,
}

/// The page still in view at the end of a log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unended {
    pub page: u32,
    pub start: i64,
    /// Since when it has been out of view.
    pub paused: Option<i64>,
}

impl Statistics {
    /// The visits in a log, by the rules a session counts by.
    pub fn visits(&self, log: &[(i64, Seen)]) -> (Vec<Visit>, Option<Unended>) {
        let settings = self.settings();
        let mut visits = Vec::new();
        let mut end = |current: Option<Unended>, at: i64| {
            if let Some(current) = current {
                let spent = at.saturating_sub(current.start);
                if spent >= i64::from(settings.min_seconds) {
                    visits.push(Visit {
                        page: current.page,
                        start: current.start,
                        duration: u32::try_from(spent)
                            .unwrap_or(u32::MAX)
                            .min(settings.max_seconds),
                    });
                }
            }
        };
        let mut current: Option<Unended> = None;
        for &(at, seen) in log {
            match seen {
                Seen::Page(page) => {
                    if let Some(shown) = &mut current
                        && let Some(since) = shown.paused.take()
                    {
                        shown.start += at - since;
                    }
                    if current.is_none_or(|c| c.page != page) {
                        end(current.take(), at);
                        current = Some(Unended {
                            page,
                            start: at,
                            paused: None,
                        });
                    }
                }
                Seen::Hidden => {
                    if let Some(shown) = &mut current {
                        shown.paused.get_or_insert(at);
                    }
                }
                Seen::Opened => {
                    if let Some(shown) = current.take()
                        && let Some(since) = shown.paused
                    {
                        end(Some(shown), since);
                    }
                }
                Seen::Unknown => {
                    let shown = current.take();
                    end(shown, shown.and_then(|c| c.paused).unwrap_or(at));
                }
            }
        }
        (visits, current)
    }

    /// Writes visits to a book of `pages` pages, in one transaction. One that
    /// starts at a time the book already has a visit at is left out, whatever
    /// its page: telling the same reading again, even after the book was laid
    /// out another way, adds nothing.
    pub fn record(
        &mut self,
        book: &Book,
        pages: u32,
        visits: &[Visit],
        now: i64,
    ) -> Result<(), Error> {
        let written = self.insert(book, pages, visits, now);
        self.release();
        written
    }

    fn insert(&self, book: &Book, pages: u32, visits: &[Visit], now: i64) -> Result<(), Error> {
        if visits.is_empty() {
            return Ok(());
        }
        // Said as an error, so that the caller keeps what it has.
        if self.is_read_only()? {
            return Err(Error::ReadOnly);
        }
        let tx = rusqlite::Transaction::new_unchecked(self.db()?, TransactionBehavior::Immediate)?;
        let id = match book.find(&tx)? {
            Some(id) => id,
            None => book.insert(&tx, pages, now, (0, 0))?,
        };
        {
            let mut insert = tx.prepare_cached(
                "INSERT OR IGNORE INTO page_stat_data SELECT ?1, ?2, ?3, ?4, ?5
                 WHERE NOT EXISTS (SELECT 1 FROM page_stat_data
                     WHERE id_book = ?1 AND start_time = ?3)",
            )?;
            for visit in visits {
                insert.execute(params![id, visit.page, visit.start, visit.duration, pages])?;
            }
        }
        session::write_totals(&tx, id, pages, now, (None, None))?;
        tx.commit()?;
        Ok(())
    }
}
