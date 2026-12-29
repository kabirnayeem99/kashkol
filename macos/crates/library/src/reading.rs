use crate::deleted;
use crate::error::{Error, Result};
use crate::library::{now, Library};
use crate::model::{
    date_prefix, Book, Highlight, MadeBy, NewHighlight, Place, ReadingStatus, ReadingSummary,
    SavedPlaces,
};
use crate::store;
use crate::values::Progress;

impl Library {
    /// What the person chose on the Mac. A changed status is noted as chosen
    /// today.
    pub fn set_reading_summary(&self, id: i64, summary: ReadingSummary) -> Result<Book> {
        self.save_reading_summary(id, summary, true)
    }

    /// What was found on the e-reader
    pub fn set_ereader_reading_summary(&self, id: i64, summary: ReadingSummary) -> Result<Book> {
        self.save_reading_summary(id, summary, false)
    }

    /// The day the reading status was last chosen on the Mac, `YYYY-MM-DD`
    pub fn status_chosen(&self, id: i64) -> Result<Option<String>> {
        store::status_chosen(&self.db(), id)
    }

    fn save_reading_summary(&self, id: i64, summary: ReadingSummary, chosen: bool) -> Result<Book> {
        if summary.progress.is_some_and(|p| !p.is_valid()) {
            return Err(Error::invalid("percent", "must be from 0 to 100"));
        }
        if summary.koreader_stars.is_some_and(|r| !r.is_valid()) {
            return Err(Error::invalid("reading rating", "must be from 1 to 5"));
        }
        if let Some(date) = &summary.last_read {
            if date_prefix(date).is_none() {
                return Err(Error::invalid("last read", "must be a date, YYYY-MM-DD"));
            }
        }
        let _lock = self.lock()?;
        self.write(|tx| {
            let now = now();
            store::touch(tx, id, now)?;
            let changed = store::read_reading(tx, id)?.status != summary.status;
            store::write_reading(tx, id, &summary)?;
            if chosen && changed {
                store::set_status_chosen(tx, id, &today(tx, now)?)?;
            }
            Ok(())
        })?;
        self.book(id)
    }

    pub fn places(&self, book_id: i64, format: String) -> Result<SavedPlaces> {
        let db = self.db();
        store::read_details(&db, book_id)?;
        let mut all = store::all_places(&db, book_id)?;
        Ok(all.remove(&format.to_lowercase()).unwrap_or_default())
    }

    pub fn was_read_on_mac(&self, book_id: i64) -> Result<bool> {
        let all = store::all_places(&self.db(), book_id)?;
        Ok(all.values().any(|p| p.mac.is_some()))
    }

    pub fn save_place(&self, book_id: i64, format: String, place: Place) -> Result<Book> {
        if place.xpointer.is_none() && place.page.is_none() {
            return Err(Error::invalid("place", "needs an xpointer or a page"));
        }
        let (format, mut place) = check_place(&format, place)?;
        place.updated_at = now();
        let _lock = self.lock()?;
        self.write(|tx| {
            store::read_details(tx, book_id)?;
            store::write_place(tx, book_id, &format, MadeBy::Mac, &place)?;
            let mut state = store::read_reading(tx, book_id)?;
            state.progress = place.progress.or(state.progress);
            state.last_read = Some(today(tx, place.updated_at)?);
            if state.status == ReadingStatus::Unread {
                state.status = ReadingStatus::Reading;
            }
            store::write_reading(tx, book_id, &state)
        })?;
        self.book(book_id)
    }

    pub fn save_koreader_place(&self, book_id: i64, format: String, place: Place) -> Result<bool> {
        self.save_ereader_places(book_id, format, Some(place), None, false)
    }

    /// The places KOReader and Kashkol have on the e-reader. That of the one
    /// read last, Kashkol if `kashkol_last`, counts as found the latest. True
    /// if either moved. A place at the very beginning does not replace one
    /// further on.
    pub fn save_ereader_places(
        &self,
        book_id: i64,
        format: String,
        koreader: Option<Place>,
        kashkol: Option<Place>,
        kashkol_last: bool,
    ) -> Result<bool> {
        let koreader = koreader.map(|p| check_place(&format, p)).transpose()?;
        let kashkol = kashkol.map(|p| check_place(&format, p)).transpose()?;
        let format = format.to_lowercase();
        let _lock = self.lock()?;
        self.write(|tx| {
            store::read_details(tx, book_id)?;
            let mut moved = false;
            let mut found = [None, None];
            // Which were told of this time, and which of those moved
            let told = [koreader.is_some(), kashkol.is_some()];
            let mut new_place = [false; 2];
            let both = [
                (MadeBy::Koreader, koreader.clone()),
                (MadeBy::Kashkol, kashkol.clone()),
            ];
            for (i, (source, place)) in both.into_iter().enumerate() {
                let old = store::place(tx, book_id, &format, source)?;
                let new = place.map(|(_, p)| p).filter(|p| {
                    // Unknown is not further on than any known place
                    let further = |p: &Place| p.progress.is_some_and(|at| at > Progress::NONE);
                    further(p) || !old.as_ref().is_some_and(further)
                });
                found[i] = match new {
                    Some(mut place) => {
                        let same = old.as_ref().filter(|old| old.is_same_place(&place));
                        new_place[i] = same.is_none();
                        moved |= new_place[i];
                        place.progress = place.progress.or(same.and_then(|old| old.progress));
                        place.updated_at = same.map_or_else(now, |old| old.updated_at);
                        Some((source, place, old))
                    }
                    None => old.clone().map(|o| (source, o.clone(), Some(o))),
                };
            }
            let [mut koreader, mut own] = found;
            // Which of two that differ was read last is told by the e-reader,
            // not by when the Mac found them
            if let (Some(koreader), Some(own)) = (&mut koreader, &mut own) {
                let kashkol_is_last = match told {
                    [true, true] => Some(kashkol_last),
                    _ if new_place[0] != new_place[1] => Some(new_place[1]),
                    _ => None,
                };
                if let Some(kashkol_is_last) = kashkol_is_last {
                    if !koreader.1.is_same_place(&own.1) {
                        let (last, first) = if kashkol_is_last {
                            (own, koreader)
                        } else {
                            (koreader, own)
                        };
                        last.1.updated_at = last.1.updated_at.max(first.1.updated_at + 1);
                    }
                }
            }
            for (source, place, old) in [koreader, own].into_iter().flatten() {
                if old.as_ref() != Some(&place) {
                    store::write_place(tx, book_id, &format, source, &place)?;
                }
            }
            Ok(moved)
        })
    }

    pub fn highlights(&self, book_id: i64) -> Result<Vec<Highlight>> {
        let db = self.db();
        store::read_details(&db, book_id)?;
        store::read_highlights(&db, book_id)
    }

    pub fn set_highlights(&self, book_id: i64, highlights: Vec<Highlight>) -> Result<bool> {
        self.take_ereader_highlights(book_id, Some(highlights), None, None)
    }

    /// Takes over the highlights of the e-reader, each reading app's where they are
    /// given: KOReader's, Kashkol's, and those that were deleted in Kashkol.
    /// Those of the Mac stay. True if the highlights changed.
    pub fn take_ereader_highlights(
        &self,
        book_id: i64,
        koreader: Option<Vec<Highlight>>,
        kashkol: Option<Vec<Highlight>>,
        deleted: Option<Vec<Highlight>>,
    ) -> Result<bool> {
        let _lock = self.lock()?;
        self.write(|tx| {
            store::read_details(tx, book_id)?;
            let mut old = store::read_highlights(tx, book_id)?;
            let mac: Vec<Highlight> = old
                .iter()
                .filter(|h| h.source == MadeBy::Mac)
                .cloned()
                .collect();
            old.retain(|h| h.source != MadeBy::Mac);
            let of = |source| old.iter().filter(move |h| h.source == source).cloned();
            let gone = match &deleted {
                Some(gone) => gone.clone(),
                None => store::read_deleted(tx, book_id)?,
            };
            let none_of =
                |list: &[Highlight], h: &Highlight| !list.iter().any(|o| o.is_same_place(h));
            let here = deleted::read(tx, book_id)?;
            let marked = |source| move |h| Highlight { source, ..h };
            let own: Vec<Highlight> = kashkol
                .unwrap_or_else(|| of(MadeBy::Kashkol).collect())
                .into_iter()
                .filter(|h| none_of(&mac, h) && !here.holds_back(h))
                .map(marked(MadeBy::Kashkol))
                .collect();
            let mut new: Vec<Highlight> = koreader
                .unwrap_or_else(|| of(MadeBy::Koreader).collect())
                .into_iter()
                .filter(|h| none_of(&mac, h) && none_of(&own, h) && none_of(&gone, h))
                .filter(|h| !here.holds_back(h))
                .map(marked(MadeBy::Koreader))
                .collect();
            new.extend(own);
            if deleted.is_some() {
                store::write_deleted(tx, book_id, &gone)?;
            }
            // In the order they are read back: by reading app, then as they came
            new.sort_by_key(|h| h.source == MadeBy::Kashkol);
            old.sort_by_key(|h| h.source == MadeBy::Kashkol);
            let same = |(old, new): (&Highlight, &Highlight)| {
                *old == Highlight {
                    id: old.id,
                    ..new.clone()
                }
            };
            if old.len() == new.len() && old.iter().zip(&new).all(same) {
                return Ok(false);
            }
            for h in &old {
                store::delete_highlight(tx, h.id)?;
            }
            for h in &new {
                store::insert_highlight(tx, book_id, h)?;
            }
            store::touch(tx, book_id, now())?;
            Ok(true)
        })
    }

    pub fn add_highlight(&self, book_id: i64, new: NewHighlight) -> Result<Highlight> {
        let mut highlight = Highlight {
            id: 0,
            source: MadeBy::Mac,
            text: new.text,
            note: filled(new.note),
            chapter: filled(new.chapter),
            page: new.page,
            created: None,
            start: filled(new.start),
            end: filled(new.end),
            rects: filled(new.rects),
            color: filled(new.color),
            style: None,
        };
        if highlight.start.is_some() != highlight.end.is_some() {
            return Err(Error::invalid("highlight", "needs both a start and an end"));
        }
        if highlight.start.is_none() && highlight.page.is_none() {
            return Err(Error::invalid(
                "highlight",
                "needs a start and an end, or a page",
            ));
        }
        if let Some(rects) = &highlight.rects {
            if let Err(e) = serde_json::from_str::<Vec<serde_json::Value>>(rects) {
                return Err(Error::invalid("rects", format!("not a JSON list: {e}")));
            }
        }
        let _lock = self.lock()?;
        self.write(|tx| {
            let now = now();
            store::touch(tx, book_id, now)?;
            highlight.created = Some(store::local_time(tx, now)?);
            deleted::forget(tx, book_id, &highlight)?;
            highlight.id = store::insert_highlight(tx, book_id, &highlight)?;
            Ok(())
        })?;
        Ok(highlight)
    }

    pub fn update_highlight(
        &self,
        id: i64,
        note: Option<String>,
        color: Option<String>,
    ) -> Result<Highlight> {
        let _lock = self.lock()?;
        self.write(|tx| {
            let (book_id, before) = store::highlight(tx, id)?;
            let mut after = before.clone();
            if note.is_some() {
                after.note = filled(note);
            }
            if color.is_some() {
                after.color = filled(color);
            }
            if after != before {
                after.source = MadeBy::Mac;
                store::update_highlight(tx, &after)?;
                store::touch(tx, book_id, now())?;
            }
            Ok(after)
        })
    }

    pub fn delete_highlight(&self, id: i64) -> Result<()> {
        let _lock = self.lock()?;
        self.write(|tx| {
            let (book_id, old) = store::highlight(tx, id)?;
            store::delete_highlight(tx, id)?;
            let now = now();
            deleted::remember(tx, book_id, &old, &store::local_time(tx, now)?)?;
            store::touch(tx, book_id, now)
        })
    }
}

/// The local day of `time`, `YYYY-MM-DD`
fn today(conn: &rusqlite::Connection, time: i64) -> Result<String> {
    let mut day = store::local_time(conn, time)?;
    day.truncate("YYYY-MM-DD".len());
    Ok(day)
}

fn filled(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.trim().is_empty())
}

fn check_place(format: &str, place: Place) -> Result<(String, Place)> {
    if format.is_empty() {
        return Err(Error::invalid("format", "can't be empty"));
    }
    if place.progress.is_some_and(|p| !p.is_valid()) {
        return Err(Error::invalid("percent", "must be from 0 to 100"));
    }
    if place.page == Some(0) {
        return Err(Error::invalid("page", "pages start from 1"));
    }
    Ok((format.to_lowercase(), place))
}
