//! Time per page while one book is open, by KOReader's rules. Turning a page
//! touches memory only.

use kashkol_reading_data::Progress;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::{Book, Error, Settings, Statistics, merge};

/// Page turns after which a write is due, as in KOReader.
const PAGES_PER_FLUSH: u32 = 50;
/// Visits kept while writing fails; beyond this the oldest are lost.
const MAX_VISITS: usize = 5000;

#[derive(Clone, Copy, Debug)]
struct Visit {
    page: u32,
    start: i64,
    duration: u32,
}

/// One open book. All times are Unix seconds.
pub struct Session {
    book: Book,
    settings: Settings,
    id: Option<i64>,
    /// Whether `id` and the database's totals have been read.
    loaded: bool,
    pages: u32,
    /// Highlights and notes, if the reader counts them.
    annotations: Option<(u32, u32)>,
    /// The last one is the page now shown.
    visits: Vec<Visit>,
    turns: u32,
    written: i64,
    /// Capped totals in the database.
    read_pages: i64,
    read_seconds: i64,
    /// What the database does not have yet.
    new_pages: i64,
    new_seconds: i64,
    /// Different pages that are timed, up to [`PAGES_FOR_PACE`] of them.
    timed: Vec<u32>,
    /// Seconds for the whole book by its other records, while its own say
    /// too little.
    borrowed: Option<f64>,
    paused: Option<i64>,
    paused_page: Option<u32>,
    frozen: bool,
}

/// Page count and time of a book, each distinct page capped.
fn capped_totals(
    db: &rusqlite::Connection,
    id: i64,
    max_seconds: u32,
) -> rusqlite::Result<(i64, i64)> {
    db.prepare_cached(
        "SELECT count(*), ifnull(sum(durations), 0) FROM (
             SELECT min(sum(duration), ?1) AS durations FROM page_stat
             WHERE id_book = ?2 GROUP BY page)",
    )?
    .query_row(params![max_seconds, id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })
}

/// The book's row after visits have been added to it.
pub(crate) fn write_totals(
    tx: &rusqlite::Connection,
    id: i64,
    pages: u32,
    now: i64,
    (highlights, notes): (Option<u32>, Option<u32>),
) -> rusqlite::Result<()> {
    // First, as the view rescales by it.
    tx.prepare_cached("UPDATE book SET pages = ?1 WHERE id = ?2")?
        .execute(params![pages, id])?;
    tx.prepare_cached(
        "UPDATE book SET last_open = ?1,
             highlights = ifnull(?2, highlights), notes = ifnull(?3, notes),
             (total_read_pages, total_read_time) =
                 (SELECT count(DISTINCT page), sum(duration) FROM page_stat
                  WHERE id_book = ?4)
         WHERE id = ?4",
    )?
    .execute(params![now, highlights, notes, id])?;
    Ok(())
}

/// Fewer pages than this say too little about how fast a book is read.
const PAGES_FOR_PACE: usize = 20;

/// The first [`PAGES_FOR_PACE`] different pages of a record that are timed.
fn timed_pages(db: &Connection, id: i64) -> rusqlite::Result<Vec<u32>> {
    db.prepare_cached("SELECT DISTINCT page FROM page_stat WHERE id_book = ?1 LIMIT ?2")?
        .query_map(params![id, PAGES_FOR_PACE as i64], |row| row.get(0))?
        .collect()
}

/// Seconds for the whole book as told by its other records: those with its
/// title and authors and another fingerprint, which KOReader made when the file
/// changed. Nothing if they too say too little. Only reads.
fn seconds_elsewhere(
    db: &Connection,
    title: &str,
    authors: &str,
    md5: &str,
    max_seconds: u32,
) -> rusqlite::Result<Option<f64>> {
    // Older KOReader versions stored some with a trailing zero.
    let (title, authors) = (title.trim_end_matches('\0'), authors.trim_end_matches('\0'));
    let records = db
        .prepare_cached(
            "SELECT id, pages FROM book
             WHERE title IN (?1, ?2) AND authors IN (?3, ?4) AND md5 <> ?5 AND pages > 0",
        )?
        .query_map(
            params![
                title,
                format!("{title}\0"),
                authors,
                format!("{authors}\0"),
                md5
            ],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // Each record counts its pages in its own layout: add up parts of the book.
    let (mut pages, mut seconds, mut part) = (0, 0, 0.0);
    for (id, layout) in records {
        let (read, spent) = capped_totals(db, id, max_seconds)?;
        pages += read;
        seconds += spent;
        part += read as f64 / layout as f64;
    }
    Ok((pages >= PAGES_FOR_PACE as i64).then_some(seconds as f64 / part))
}

impl Statistics {
    /// Starts recording a book with `pages` pages in its present layout.
    /// Touches no file.
    pub fn start(&self, book: Book, pages: u32, now: i64) -> Session {
        Session {
            book,
            settings: self.settings,
            id: None,
            loaded: false,
            pages,
            annotations: None,
            visits: Vec::new(),
            turns: 0,
            written: now,
            read_pages: 0,
            read_seconds: 0,
            new_pages: 0,
            new_seconds: 0,
            timed: Vec::new(),
            borrowed: None,
            paused: None,
            paused_page: None,
            frozen: false,
        }
    }

    /// Average seconds per page: KOReader's estimate, half the maximum before
    /// anything is read. The first call reads the book's totals.
    pub fn seconds_per_page(&mut self, session: &mut Session) -> Result<f64, Error> {
        if !session.loaded {
            let loaded = self.load(session);
            self.release();
            loaded?;
        }
        Ok(session.average())
    }

    fn load(&self, session: &mut Session) -> Result<(), Error> {
        let db = self.db()?;
        session.id = session.book.find(db)?;
        if let Some(id) = session.id {
            (session.read_pages, session.read_seconds) =
                capped_totals(db, id, session.settings.max_seconds)?;
            for page in timed_pages(db, id)? {
                session.time(page);
            }
        }
        session.borrow(db)?;
        session.loaded = true;
        Ok(())
    }

    /// Seconds per page to tell the time left by. Measured, once 20 different
    /// pages of the book are timed; until then as its other records have it
    /// (the same book before its file changed), if those have as many; else
    /// nothing. The first call reads what it needs.
    pub fn pace(&mut self, session: &mut Session) -> Result<Option<f64>, Error> {
        let seconds = self.seconds_per_page(session)?;
        if session.timed.len() >= PAGES_FOR_PACE {
            return Ok(Some(seconds));
        }
        let pages = f64::from(session.pages);
        Ok(session
            .borrowed
            .filter(|_| session.pages > 0)
            .map(|book| book / pages))
    }

    /// The page, counted from 1, that was read last in a record that is not
    /// open, in its own layout. None if no page was.
    pub fn last_page_of(&self, id: i64) -> Result<Option<u32>, Error> {
        let mut query = self.db()?.prepare_cached(
            "SELECT page FROM page_stat WHERE id_book = ?1
             ORDER BY start_time DESC, page DESC LIMIT 1",
        )?;
        Ok(query.query_row([id], |row| row.get(0)).optional()?)
    }

    /// [`Statistics::pace`] of a record that is not open, in its own layout.
    pub fn pace_of(&self, id: i64) -> Result<Option<f64>, Error> {
        /// The column of the record's page count.
        const PAGES: usize = 3;
        let db = self.db()?;
        let max_seconds = self.settings.max_seconds;
        let (read, seconds) = capped_totals(db, id, max_seconds)?;
        if read >= PAGES_FOR_PACE as i64 {
            return Ok(Some(seconds as f64 / read as f64));
        }
        let record = db
            .prepare_cached(
                "SELECT ifnull(title, ''), ifnull(authors, ''), ifnull(md5, ''), ifnull(pages, 0)
                 FROM book WHERE id = ?1",
            )?
            .query_row([id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, u32>(PAGES)?,
                ))
            })
            .optional()?;
        let Some((title, authors, md5, pages)) = record.filter(|r| r.3 > 0) else {
            return Ok(None);
        };
        let book = seconds_elsewhere(db, &title, &authors, &md5, max_seconds)?;
        Ok(book.map(|book| book / f64::from(pages)))
    }

    /// Time left in the book whose file has the checksum `md5`, `progress`
    /// into it, by the record it was last read under.
    pub fn left_of(&self, md5: &str, progress: Progress) -> Result<Option<u64>, Error> {
        let record = self
            .db()?
            .prepare_cached(
                "SELECT id, ifnull(pages, 0) FROM book WHERE md5 = ?1
                 ORDER BY last_open DESC, id DESC LIMIT 1",
            )?
            .query_row([md5], |row| Ok((row.get(0)?, row.get::<_, u32>(1)?)))
            .optional()?;
        // An old file of a book whose entries were made one.
        let record = match (record, merge::entry_of(self.db()?, md5)?) {
            (None, Some(id)) => self
                .db()?
                .query_row(
                    "SELECT id, ifnull(pages, 0) FROM book WHERE id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get::<_, u32>(1)?)),
                )
                .optional()?,
            (record, _) => record,
        };
        let Some((id, pages)) = record else {
            return Ok(None);
        };
        let whole = Progress::FULL.0;
        let left = f64::from(pages) * f64::from(whole - progress.0.min(whole)) / f64::from(whole);
        Ok(self.pace_of(id)?.map(|pace| (left * pace).round() as u64))
    }

    /// Time left for `pages` pages: those left in the chapter or in the book.
    pub fn time_left(&mut self, session: &mut Session, pages: u32) -> Result<u64, Error> {
        Ok((f64::from(pages) * self.seconds_per_page(session)?).round() as u64)
    }

    /// Writes what the session holds, in one transaction, and closes the
    /// database. On an error nothing is written and the session keeps it all
    /// for the next try. On leaving a book: [`Session::close`], then this.
    pub fn flush(&mut self, session: &mut Session, now: i64) -> Result<(), Error> {
        let written = self.write(session, now);
        self.release();
        written
    }

    fn write(&mut self, session: &mut Session, now: i64) -> Result<(), Error> {
        if session.frozen || self.is_read_only()? {
            return Ok(());
        }
        let Some(open) = self.open.get_mut() else {
            return Ok(());
        };
        let tx = open
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Looked up again: KOReader may have removed or added the row.
        let id = match session.book.find(&tx)? {
            Some(id) => id,
            None => session.book.insert(
                &tx,
                session.pages,
                now,
                session.annotations.unwrap_or_default(),
            )?,
        };
        {
            let mut insert =
                tx.prepare_cached("INSERT OR IGNORE INTO page_stat_data VALUES(?, ?, ?, ?, ?)")?;
            for visit in session.visits.iter().filter(|v| v.duration > 0) {
                insert.execute(params![
                    id,
                    visit.page,
                    visit.start,
                    visit.duration,
                    session.pages
                ])?;
            }
        }
        write_totals(&tx, id, session.pages, now, session.annotations.unzip())?;
        let (read_pages, read_seconds) = capped_totals(&tx, id, session.settings.max_seconds)?;
        let timed = timed_pages(&tx, id)?;
        // Read here if nothing has asked before, as `load` will not run after.
        if !session.loaded && timed.len() < PAGES_FOR_PACE {
            session.borrow(&tx)?;
        }
        tx.commit()?;

        session.id = Some(id);
        session.loaded = true;
        session.read_pages = read_pages;
        session.read_seconds = read_seconds;
        session.timed = timed;
        session.new_pages = 0;
        session.new_seconds = 0;
        session.turns = 0;
        session.written = now;
        // The page still shown keeps the time it was turned to.
        let current = session.visits.pop().filter(|v| v.duration == 0);
        session.visits.clear();
        session.visits.extend(current);
        Ok(())
    }
}

impl Session {
    /// The row in `book`, once it has been looked for and there is one.
    pub fn book_id(&self) -> Option<i64> {
        self.id
    }

    fn time(&mut self, page: u32) {
        if self.timed.len() < PAGES_FOR_PACE && !self.timed.contains(&page) {
            self.timed.push(page);
        }
    }

    fn borrow(&mut self, db: &Connection) -> rusqlite::Result<()> {
        if self.timed.len() < PAGES_FOR_PACE {
            let max_seconds = self.settings.max_seconds;
            let (title, authors) = (&self.book.title, self.book.authors_stored());
            self.borrowed = seconds_elsewhere(db, title, authors, &self.book.md5, max_seconds)?;
        }
        Ok(())
    }

    pub fn set_annotations(&mut self, highlights: u32, notes: u32) {
        self.annotations = Some((highlights, notes));
    }

    /// Stops all recording, for KOReader's "freeze statistics of finished
    /// books".
    pub fn freeze(&mut self) {
        self.frozen = true;
        self.visits.clear();
    }

    /// Adds the time on the page shown to it. Says whether that page is new.
    fn leave(&mut self, now: i64) {
        let Some((current, earlier)) = self.visits.split_last_mut() else {
            return;
        };
        let Settings {
            min_seconds,
            max_seconds,
            ..
        } = self.settings;
        let spent = now.saturating_sub(current.start);
        if spent < i64::from(min_seconds) || current.duration != 0 {
            return;
        }
        current.duration = u32::try_from(spent).unwrap_or(u32::MAX).min(max_seconds);
        self.new_seconds += i64::from(current.duration);
        if !earlier.iter().any(|v| v.page == current.page) {
            self.new_pages += 1;
        }
        let page = current.page;
        self.time(page);
    }

    fn show(&mut self, page: u32, now: i64) {
        if self.visits.len() == MAX_VISITS {
            self.visits.remove(0);
        }
        self.visits.push(Visit {
            page,
            start: now,
            duration: 0,
        });
    }

    /// The reader shows `page` (counted from 1); a page only drawn in advance
    /// is not to be told of. Returns `true` when a flush
    /// is due, to be done after the page is drawn.
    #[must_use]
    pub fn turn(&mut self, page: u32, now: i64) -> bool {
        if self.frozen {
            return false;
        }
        if self.paused.is_some() {
            self.paused_page = Some(page);
            return false;
        }
        if self.visits.last().is_some_and(|v| v.page == page) {
            return false;
        }
        if !self.visits.is_empty() {
            self.turns += 1;
        }
        self.leave(now);
        self.show(page, now);
        self.flush_due(now)
    }

    /// Whether enough pages or time have gone by since the last write.
    pub fn flush_due(&self, now: i64) -> bool {
        self.turns >= PAGES_PER_FLUSH
            || now - self.written >= i64::from(self.settings.flush_seconds)
    }

    /// Reading stops (sleep, a menu): flush first when going to sleep.
    pub fn pause(&mut self, now: i64) {
        self.paused.get_or_insert(now);
    }

    pub fn resume(&mut self, now: i64) {
        let Some(since) = self.paused.take() else {
            return;
        };
        if let Some(current) = self.visits.last_mut() {
            current.start += now - since;
        }
        if let Some(page) = self.paused_page.take() {
            // The caller asks `flush_due` at its next turn.
            let _ = self.turn(page, now);
        }
    }

    /// The layout changed to `pages` pages. Flush just before calling this, so
    /// that what was read is stored with the old page count.
    pub fn set_pages(&mut self, pages: u32) {
        self.pages = pages;
    }

    /// Ends the last page's time; flush afterwards.
    pub fn close(&mut self, now: i64) {
        if self.paused.is_none() {
            self.leave(now);
        }
    }

    fn average(&self) -> f64 {
        let pages = self.read_pages + self.new_pages;
        if pages > 0 {
            (self.read_seconds + self.new_seconds) as f64 / pages as f64
        } else {
            f64::from(self.settings.max_seconds / 2)
        }
    }
}
