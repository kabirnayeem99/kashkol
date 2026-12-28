use crate::identify::{identify, Fingerprints, Hashes};
use crate::Result;
use kashkol_koreader::{
    DeviceBook, KashkolBook, Link, ReadingState as DeviceState, ReadingStatus as DeviceStatus,
};
use kashkol_library::{Book, Highlight, Library, Place, ReadingState, ReadingStatus, Source};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SyncReport {
    pub updated: Vec<String>,
    pub unchanged: u32,
    pub without_progress: u32,
    pub unknown: u32,
    pub problems: Vec<(String, String)>,
}

pub fn find_book(library: &Library, on_device: &DeviceBook) -> Result<Option<Book>> {
    if let Some(uuid) = &on_device.uuid {
        if let Some(book) = library.book_by_uuid(uuid.clone())? {
            return Ok(Some(book));
        }
        // What calibre itself sent carries calibre's
        if let Some(book) = library.book_by_calibre_uuid(uuid)? {
            return Ok(Some(book));
        }
    }
    let name = on_device.path.rsplit('/').next().unwrap_or_default();
    if let Some(book) = library.book_by_file_name(name.to_owned())? {
        return Ok(Some(book));
    }
    Ok(library.book_by_title(&on_device.title, &on_device.authors)?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnMac {
    No,
    DeviceMoved,
    DeviceStale,
}

/// Of a status chosen on the Mac and one of the e-reader, the one set later
/// counts, by the day. On the same day the Mac's stays.
fn status(
    old: &ReadingState,
    new: &DeviceState,
    stale: bool,
    chosen: Option<&str>,
) -> ReadingStatus {
    if chosen.is_none() && stale && new.status_changed <= old.last_read {
        return old.status;
    }
    let Some(theirs) = new.status else {
        // KOReader sets none before the book is closed for the first time
        return match old.status {
            ReadingStatus::Unread if chosen.is_none() => ReadingStatus::Reading,
            kept => kept,
        };
    };
    if chosen.is_some_and(|day| new.status_changed.as_deref() <= Some(day)) {
        return old.status;
    }
    match theirs {
        DeviceStatus::Reading => ReadingStatus::Reading,
        DeviceStatus::Finished => ReadingStatus::Finished,
        DeviceStatus::OnHold => ReadingStatus::OnHold,
    }
}

fn merge(old: &ReadingState, new: &DeviceState, mac: OnMac, chosen: Option<&str>) -> ReadingState {
    let newer_date = new.status_changed > old.last_read;
    let stale = mac == OnMac::DeviceStale;
    // The very beginning, as of a book only just opened, undoes nothing
    let percent = new
        .percent
        .filter(|p| !stale && (*p > 0.0 || old.percent.is_none()));
    ReadingState {
        percent: percent.or(old.percent),
        status: status(old, new, stale, chosen),
        rating: new.rating.or(old.rating),
        review: new.review.clone().or_else(|| old.review.clone()),
        last_read: if mac == OnMac::No || newer_date {
            new.status_changed.clone().or_else(|| old.last_read.clone())
        } else {
            old.last_read.clone()
        },
    }
}

fn place(state: &DeviceState) -> Option<Place> {
    if state.xpointer.is_none() && state.page.is_none() && state.percent.is_none() {
        return None;
    }
    Some(Place {
        place: state.xpointer.clone(),
        page: state.page,
        percent: state.percent.unwrap_or_default(),
        dom_version: state.dom_version,
        updated_at: 0,
    })
}

fn highlight(h: kashkol_koreader::Highlight) -> Highlight {
    Highlight {
        id: 0,
        source: Source::Device,
        text: h.text,
        note: h.note,
        chapter: h.chapter,
        page: h.page,
        created: h.created,
        start: h.start,
        end: h.end,
        rects: (!h.boxes.is_empty()).then(|| serde_json::json!(h.boxes).to_string()),
        color: h.color,
        style: h.style,
    }
}

/// Whether `created`, a `YYYY-MM-DD HH:MM:SS` of the e-reader's own clock, is
/// more than a day before `time`, so that no time zone can tell otherwise
fn is_well_before(created: Option<&str>, time: i64) -> bool {
    let part = |from: usize, to: usize| created?.get(from..to)?.parse::<i64>().ok();
    let (Some(year), Some(month), Some(day)) = (part(0, 4), part(5, 7), part(8, 10)) else {
        return false;
    };
    // Days since 1970 of a date of our calendar
    let year = if month <= 2 { year - 1 } else { year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = year * 365 + year / 4 - year / 100 + year / 400 + of_year - 719_468;
    (days + 2) * 86_400 < time
}

/// The two readers' states of one book as one: the place of the one read last,
/// the status that was set last
fn united(koreader: &DeviceState, kashkol: &DeviceState, kashkol_last: bool) -> DeviceState {
    let (last, first) = if kashkol_last {
        (kashkol, koreader)
    } else {
        (koreader, kashkol)
    };
    let has_place = |s: &DeviceState| s.percent.is_some_and(|p| p > 0.0);
    let at = if has_place(last) || !has_place(first) {
        last
    } else {
        first
    };
    let marked = if first.status.is_some()
        && (last.status.is_none() || first.status_changed > last.status_changed)
    {
        first
    } else {
        last
    };
    DeviceState {
        percent: at.percent,
        xpointer: at.xpointer.clone(),
        page: at.page,
        dom_version: at.dom_version,
        status: marked.status,
        status_changed: marked.status_changed.clone(),
        rating: last.rating.or(first.rating),
        review: last.review.clone().or_else(|| first.review.clone()),
        ..DeviceState::default()
    }
}

/// The highlights of the two readers, for [`Library::set_reader_highlights`]:
/// KOReader's, Kashkol's own, and those deleted in Kashkol
struct Marks {
    koreader: Option<Vec<Highlight>>,
    kashkol: Option<Vec<Highlight>>,
    deleted: Option<Vec<Highlight>>,
}

fn marks(koreader: Option<&DeviceState>, kashkol: Option<&KashkolBook>) -> Marks {
    let list = |state: &DeviceState| -> Vec<Highlight> {
        state.highlights.iter().cloned().map(highlight).collect()
    };
    // Never lose highlights to a device on which the book was opened afresh
    let mut theirs = koreader.map(list).filter(|h| !h.is_empty());
    let Some(book) = kashkol.filter(|k| k.state.lists_highlights) else {
        return Marks {
            koreader: theirs,
            kashkol: None,
            deleted: None,
        };
    };
    let mut own = list(&book.state);
    let mut deleted = Vec::new();
    if let Some(theirs) = &mut theirs {
        // Kashkol took all of them over when it was set up, so one it no longer
        // has of that time was deleted there
        theirs.retain(|h| {
            let gone = !own.iter().any(|o| o.is_same_spot(h))
                && is_well_before(h.created.as_deref(), book.imported);
            if gone {
                deleted.push(h.clone());
            }
            !gone
        });
        // One that both have is KOReader's, unless it was changed in Kashkol
        theirs.retain(|h| {
            let edited = |o: &Highlight| {
                o.is_same_spot(h) && (&o.note, &o.color, &o.style) != (&h.note, &h.color, &h.style)
            };
            !(book.newer && own.iter().any(edited))
        });
        own.retain(|o| !theirs.iter().any(|h| h.is_same_spot(o)));
    }
    Marks {
        // What was found to be deleted is only told where KOReader was looked at
        deleted: theirs.is_some().then_some(deleted),
        koreader: theirs,
        kashkol: Some(own),
    }
}

/// Takes what KOReader and Kashkol noted about a book on the e-reader into the
/// library. True if anything there changed.
fn save(
    library: &Library,
    book_id: i64,
    path: &str,
    koreader: Option<&DeviceState>,
    kashkol: Option<&KashkolBook>,
) -> Result<bool> {
    let format = path
        .rsplit_once('.')
        .map_or("", |(_, ext)| ext)
        .to_lowercase();
    let places = library.places(book_id, format.clone())?;
    // A book just opened in Kashkol is where it was read to before
    let kashkol = kashkol.map(|book| {
        let mut book = book.clone();
        let at_the_start = !book.state.percent.is_some_and(|p| p > 0.0);
        if let Some(kept) = places.kashkol.as_ref().filter(|_| at_the_start) {
            book.state.percent = Some(kept.percent);
            book.state.xpointer = kept.place.clone();
            book.state.page = kept.page;
            book.state.dom_version = kept.dom_version;
        }
        book
    });
    let kashkol = kashkol.as_ref();
    let new = match (koreader, kashkol) {
        (Some(koreader), Some(k)) => united(koreader, &k.state, k.newer),
        (Some(state), None) => state.clone(),
        (None, Some(k)) => k.state.clone(),
        (None, None) => return Ok(false),
    };
    let old = library.book(book_id)?.reading;
    let theirs = koreader.and_then(place);
    // What is the same in both is KOReader's
    let own = kashkol.and_then(|k| place(&k.state)).filter(|own| {
        places.kashkol.is_some() || !theirs.as_ref().is_some_and(|t| t.is_same_spot(own))
    });
    // Whether the place shown was seen before, in either reader
    let seen = |place: &Place| {
        [&places.device, &places.kashkol]
            .into_iter()
            .flatten()
            .any(|known| known.is_same_spot(place))
    };
    let stale = place(&new).is_none_or(|p| seen(&p));
    let read_elsewhere =
        library.was_read_on_mac(book_id)? || (kashkol.is_none() && places.kashkol.is_some());
    let mac = match (read_elsewhere, stale) {
        (false, _) => OnMac::No,
        (true, false) => OnMac::DeviceMoved,
        (true, true) => OnMac::DeviceStale,
    };
    let chosen = library.status_chosen(book_id)?;
    let state = merge(&old, &new, mac, chosen.as_deref());
    let new_state = state != old;
    if new_state {
        library.set_synced_reading_state(book_id, state)?;
    }
    let marks = marks(koreader, kashkol);
    let new_highlights = (marks.koreader.is_some() || marks.kashkol.is_some())
        && library.set_reader_highlights(book_id, marks.koreader, marks.kashkol, marks.deleted)?;
    let moved = (theirs.is_some() || own.is_some())
        && library.save_reader_places(
            book_id,
            format,
            theirs,
            own,
            kashkol.is_some_and(|k| k.newer),
        )?;
    Ok(new_state || new_highlights || moved)
}

/// The book whose file, or a copy sent of it, the file at `path` is
fn by_contents(
    library: &Library,
    path: &Path,
    prints: &mut Option<Fingerprints>,
) -> Result<Option<Book>> {
    let Ok(md5) = kashkol_koreader::partial_md5_of(path) else {
        return Ok(None);
    };
    let prints = match prints {
        Some(prints) => prints,
        None => prints.insert(Fingerprints::read(library)?),
    };
    prints.book(library, &md5)
}

/// What KOReader and Kashkol noted about books on a Kindle that is a disk at
/// `root`, taken into the library. Nothing on the disk is changed.
pub fn sync_disk(library: &Library, root: &Path) -> Result<SyncReport> {
    let mut report = SyncReport::default();
    // Made when a book is not known by its name or title
    let mut prints = None;
    for disk in kashkol_koreader::read_disk(root) {
        let known = match find_book(library, &disk.book)? {
            Some(book) => Some(book),
            None => by_contents(library, &root.join(&disk.book.path), &mut prints)?,
        };
        let Some(book) = known else {
            report.unknown += 1;
            continue;
        };
        let saved = save(
            library,
            book.id,
            &disk.book.path,
            disk.koreader.as_ref(),
            disk.kashkol.as_ref(),
        );
        match saved {
            Ok(true) => report.updated.push(book.title),
            Ok(false) => report.unchanged += 1,
            Err(e) => report.problems.push((disk.book.path, e.to_string())),
        }
    }
    Ok(report)
}

/// Requests to send before waiting for the answers. KOReader looks for new
/// messages only every 50 ms, so asking one by one is slow.
pub(crate) const AT_ONCE: usize = 16;

pub fn sync_reading(
    library: &Library,
    device: &mut dyn Link,
    books: &[DeviceBook],
    hashes: &mut Hashes,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<SyncReport> {
    let mut report = SyncReport::default();
    let mut known = Vec::new();
    let found = identify(library, device, books, hashes)?;
    for (on_device, book) in books.iter().zip(found) {
        match book {
            Some(book) => known.push((book, on_device.path.as_str())),
            None => report.unknown += 1,
        }
    }
    let total = known.len();
    let mut done = 0;
    for books in known.chunks(AT_ONCE) {
        progress(done, total);
        let paths: Vec<&str> = books.iter().map(|(_, path)| *path).collect();
        let states = device.reading_states(&paths)?;
        let kashkol = device.kashkol_books(&paths)?;
        for (((book, path), state), kashkol) in books.iter().zip(states).zip(kashkol) {
            let saved = match state {
                Ok(None) if kashkol.is_none() => {
                    report.without_progress += 1;
                    continue;
                }
                Ok(state) => save(library, book.id, path, state.as_ref(), kashkol.as_ref())
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            match saved {
                Ok(true) => report.updated.push(book.title.clone()),
                Ok(false) => report.unchanged += 1,
                Err(e) => report.problems.push(((*path).to_owned(), e)),
            }
        }
        done += books.len();
    }
    Ok(report)
}

#[cfg(test)]
mod tests;
