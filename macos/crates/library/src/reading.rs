use crate::error::{Error, Result};
use crate::library::{now, Library};
use crate::model::{
    date_prefix, Book, Highlight, NewHighlight, Place, Places, ReadingState, ReadingStatus, Source,
};
use crate::store;

impl Library {
    pub fn set_reading_state(&self, id: i64, state: ReadingState) -> Result<Book> {
        if state.percent.is_some_and(|p| !(0.0..=100.0).contains(&p)) {
            return Err(Error::invalid("percent", "must be from 0 to 100"));
        }
        if state.rating.is_some_and(|r| !(1..=5).contains(&r)) {
            return Err(Error::invalid("reading rating", "must be from 1 to 5"));
        }
        if let Some(date) = &state.last_read {
            if date_prefix(date).is_none() {
                return Err(Error::invalid("last read", "must be a date, YYYY-MM-DD"));
            }
        }
        let _lock = self.lock()?;
        self.write(|tx| {
            store::touch(tx, id, now())?;
            store::write_reading(tx, id, &state)
        })?;
        self.book(id)
    }

    pub fn places(&self, book_id: i64, format: String) -> Result<Places> {
        let db = self.db();
        store::read_metadata(&db, book_id)?;
        let mut all = store::all_places(&db, book_id)?;
        Ok(all.remove(&format.to_lowercase()).unwrap_or_default())
    }

    pub fn was_read_on_mac(&self, book_id: i64) -> Result<bool> {
        let all = store::all_places(&self.db(), book_id)?;
        Ok(all.values().any(|p| p.mac.is_some()))
    }

    pub fn save_place(&self, book_id: i64, format: String, place: Place) -> Result<Book> {
        if place.place.is_none() && place.page.is_none() {
            return Err(Error::invalid("place", "needs an xpointer or a page"));
        }
        let (format, mut place) = check_place(&format, place)?;
        place.updated_at = now();
        let _lock = self.lock()?;
        self.write(|tx| {
            store::read_metadata(tx, book_id)?;
            store::write_place(tx, book_id, &format, Source::Mac, &place)?;
            let mut state = store::read_reading(tx, book_id)?;
            state.percent = Some(place.percent);
            let mut today = store::local_time(tx, place.updated_at)?;
            today.truncate("YYYY-MM-DD".len());
            state.last_read = Some(today);
            if state.status == ReadingStatus::Unread {
                state.status = ReadingStatus::Reading;
            }
            store::write_reading(tx, book_id, &state)
        })?;
        self.book(book_id)
    }

    pub fn save_device_place(&self, book_id: i64, format: String, place: Place) -> Result<bool> {
        let (format, mut place) = check_place(&format, place)?;
        let _lock = self.lock()?;
        self.write(|tx| {
            store::read_metadata(tx, book_id)?;
            let old = store::place(tx, book_id, &format, Source::Device)?;
            let same = old.as_ref().filter(|old| old.is_same_spot(&place));
            let moved = same.is_none();
            place.updated_at = same.map_or_else(now, |old| old.updated_at);
            if old.as_ref() != Some(&place) {
                store::write_place(tx, book_id, &format, Source::Device, &place)?;
            }
            Ok(moved)
        })
    }

    pub fn highlights(&self, book_id: i64) -> Result<Vec<Highlight>> {
        let db = self.db();
        store::read_metadata(&db, book_id)?;
        store::read_highlights(&db, book_id)
    }

    pub fn set_highlights(&self, book_id: i64, highlights: Vec<Highlight>) -> Result<bool> {
        let _lock = self.lock()?;
        self.write(|tx| {
            store::read_metadata(tx, book_id)?;
            let (mac, old): (Vec<_>, Vec<_>) = store::read_highlights(tx, book_id)?
                .into_iter()
                .partition(|h| h.source == Source::Mac);
            let new: Vec<Highlight> = highlights
                .into_iter()
                .filter(|h| !mac.iter().any(|m| m.is_same_spot(h)))
                .map(|h| Highlight {
                    source: Source::Device,
                    ..h
                })
                .collect();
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
            source: Source::Mac,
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
                after.source = Source::Mac;
                store::update_highlight(tx, &after)?;
                store::touch(tx, book_id, now())?;
            }
            Ok(after)
        })
    }

    pub fn delete_highlight(&self, id: i64) -> Result<()> {
        let _lock = self.lock()?;
        self.write(|tx| {
            let (book_id, _) = store::highlight(tx, id)?;
            store::delete_highlight(tx, id)?;
            store::touch(tx, book_id, now())
        })
    }
}

fn filled(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.trim().is_empty())
}

fn check_place(format: &str, place: Place) -> Result<(String, Place)> {
    if format.is_empty() {
        return Err(Error::invalid("format", "can't be empty"));
    }
    if !(0.0..=100.0).contains(&place.percent) {
        return Err(Error::invalid("percent", "must be from 0 to 100"));
    }
    if place.page == Some(0) {
        return Err(Error::invalid("page", "pages start from 1"));
    }
    Ok((format.to_lowercase(), place))
}
