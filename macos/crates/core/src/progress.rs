use crate::ereader::EReaderListing;
use crate::identify::{identify, Fingerprints, Hashes};
use crate::Result;
use kashkol_koreader::{EReaderBook, EReaderConnection, KashkolRecord, KoreaderStatus, Sidecar};
use kashkol_library::{
    title_and_authors, Book, Highlight, KoreaderStars, Library, MadeBy, Place, Progress,
    ReadingStatus, ReadingSummary,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProgressReport {
    pub updated: Vec<String>,
    pub unchanged: u32,
    pub without_progress: u32,
    pub unknown: u32,
    pub problems: Vec<(String, String)>,
}

pub fn library_book_for(library: &Library, on_ereader: &EReaderBook) -> Result<Option<Book>> {
    if let Some(uuid) = &on_ereader.uuid {
        if let Some(book) = library.book_by_uuid(uuid.clone())? {
            return Ok(Some(book));
        }
        // What calibre itself sent carries calibre's
        if let Some(book) = library.book_by_calibre_uuid(uuid)? {
            return Ok(Some(book));
        }
    }
    let name = on_ereader.path.rsplit('/').next().unwrap_or_default();
    if let Some(book) = library.book_by_file_name(name.to_owned())? {
        return Ok(Some(book));
    }
    Ok(library.book_by_title(&on_ereader.title, &on_ereader.authors)?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MacReading {
    No,
    EReaderMoved,
    EReaderStale,
}

/// Of a status chosen on the Mac and one of the e-reader, the one set later
/// counts, by the day. On the same day the Mac's stays.
fn status(old: &ReadingSummary, new: &Sidecar, stale: bool, chosen: Option<&str>) -> ReadingStatus {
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
        KoreaderStatus::Reading => ReadingStatus::Reading,
        KoreaderStatus::Finished => ReadingStatus::Finished,
        KoreaderStatus::SetAside => ReadingStatus::SetAside,
    }
}

fn merge_with_library(
    old: &ReadingSummary,
    new: &Sidecar,
    mac: MacReading,
    chosen: Option<&str>,
) -> ReadingSummary {
    let newer_date = new.status_changed > old.last_read;
    let stale = mac == MacReading::EReaderStale;
    // The very beginning, as of a book only just opened, undoes nothing
    let progress = new
        .progress
        .map(Progress)
        .filter(|p| !stale && (*p > Progress::NONE || old.progress.is_none()));
    ReadingSummary {
        progress: progress.or(old.progress),
        status: status(old, new, stale, chosen),
        koreader_stars: new.rating.map(KoreaderStars).or(old.koreader_stars),
        review: new.review.clone().or_else(|| old.review.clone()),
        last_read: if mac == MacReading::No || newer_date {
            new.status_changed.clone().or_else(|| old.last_read.clone())
        } else {
            old.last_read.clone()
        },
    }
}

fn place(sidecar: &Sidecar) -> Option<Place> {
    if sidecar.xpointer.is_none() && sidecar.page.is_none() && sidecar.progress.is_none() {
        return None;
    }
    Some(Place {
        xpointer: sidecar.xpointer.clone(),
        page: sidecar.page,
        progress: sidecar.progress.map(Progress).unwrap_or_default(),
        dom_version: sidecar.dom_version,
        updated_at: 0,
    })
}

fn highlight(h: kashkol_koreader::SidecarHighlight) -> Highlight {
    Highlight {
        id: 0,
        source: MadeBy::Koreader,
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

/// The two reading apps' states of one book as one: the place of the one read last,
/// the status that was set last
fn merge_two_readers(koreader: &Sidecar, kashkol: &Sidecar, kashkol_last: bool) -> Sidecar {
    let (last, first) = if kashkol_last {
        (kashkol, koreader)
    } else {
        (koreader, kashkol)
    };
    let has_place = |s: &Sidecar| s.progress.is_some_and(|p| p > 0.0);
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
    Sidecar {
        progress: at.progress,
        xpointer: at.xpointer.clone(),
        page: at.page,
        dom_version: at.dom_version,
        status: marked.status,
        status_changed: marked.status_changed.clone(),
        rating: last.rating.or(first.rating),
        review: last.review.clone().or_else(|| first.review.clone()),
        ..Sidecar::default()
    }
}

/// The highlights of the two reading apps, for [`Library::take_ereader_highlights`]:
/// KOReader's, Kashkol's own, and those deleted in Kashkol
struct MergedHighlights {
    koreader: Option<Vec<Highlight>>,
    kashkol: Option<Vec<Highlight>>,
    deleted: Option<Vec<Highlight>>,
}

fn marks(koreader: Option<&Sidecar>, kashkol: Option<&KashkolRecord>) -> MergedHighlights {
    let list = |sidecar: &Sidecar| -> Vec<Highlight> {
        sidecar.highlights.iter().cloned().map(highlight).collect()
    };
    // Never lose highlights to an e-reader on which the book was opened afresh
    let mut theirs = koreader.map(list).filter(|h| !h.is_empty());
    let Some(book) = kashkol.filter(|k| k.sidecar.lists_highlights) else {
        return MergedHighlights {
            koreader: theirs,
            kashkol: None,
            deleted: None,
        };
    };
    let mut own = list(&book.sidecar);
    let mut deleted = Vec::new();
    if let Some(theirs) = &mut theirs {
        // Kashkol took all of them over when it was set up, so one it no longer
        // has of that time was deleted there
        theirs.retain(|h| {
            let gone = !own.iter().any(|o| o.is_same_place(h))
                && is_well_before(h.created.as_deref(), book.imported);
            if gone {
                deleted.push(h.clone());
            }
            !gone
        });
        // One that both have is KOReader's, unless it was changed in Kashkol
        theirs.retain(|h| {
            let edited = |o: &Highlight| {
                o.is_same_place(h) && (&o.note, &o.color, &o.style) != (&h.note, &h.color, &h.style)
            };
            !(book.newer && own.iter().any(edited))
        });
        own.retain(|o| !theirs.iter().any(|h| h.is_same_place(o)));
    }
    MergedHighlights {
        // What was found to be deleted is only told where KOReader was looked at
        deleted: theirs.is_some().then_some(deleted),
        koreader: theirs,
        kashkol: Some(own),
    }
}

/// Takes what KOReader and Kashkol noted about a book on the e-reader into the
/// library. True if anything there changed.
fn save_ereader_record(
    library: &Library,
    book_id: i64,
    path: &str,
    koreader: Option<&Sidecar>,
    kashkol: Option<&KashkolRecord>,
) -> Result<bool> {
    let format = path
        .rsplit_once('.')
        .map_or("", |(_, ext)| ext)
        .to_lowercase();
    let places = library.places(book_id, format.clone())?;
    // A book just opened in Kashkol is where it was read to before
    let kashkol = kashkol.map(|book| {
        let mut book = book.clone();
        let at_the_start = !book.sidecar.progress.is_some_and(|p| p > 0.0);
        if let Some(kept) = places.kashkol.as_ref().filter(|_| at_the_start) {
            book.sidecar.progress = Some(kept.progress.0);
            book.sidecar.xpointer = kept.xpointer.clone();
            book.sidecar.page = kept.page;
            book.sidecar.dom_version = kept.dom_version;
        }
        book
    });
    let kashkol = kashkol.as_ref();
    let new = match (koreader, kashkol) {
        (Some(koreader), Some(k)) => merge_two_readers(koreader, &k.sidecar, k.newer),
        (Some(state), None) => state.clone(),
        (None, Some(k)) => k.sidecar.clone(),
        (None, None) => return Ok(false),
    };
    let old = library.book(book_id)?.reading;
    let theirs = koreader.and_then(place);
    // What is the same in both is KOReader's
    let own = kashkol.and_then(|k| place(&k.sidecar)).filter(|own| {
        places.kashkol.is_some() || !theirs.as_ref().is_some_and(|t| t.is_same_place(own))
    });
    // Whether the place shown was seen before, in either reading app
    let seen = |place: &Place| {
        [&places.koreader, &places.kashkol]
            .into_iter()
            .flatten()
            .any(|known| known.is_same_place(place))
    };
    let stale = place(&new).is_none_or(|p| seen(&p));
    let read_elsewhere =
        library.was_read_on_mac(book_id)? || (kashkol.is_none() && places.kashkol.is_some());
    let mac = match (read_elsewhere, stale) {
        (false, _) => MacReading::No,
        (true, false) => MacReading::EReaderMoved,
        (true, true) => MacReading::EReaderStale,
    };
    let chosen = library.status_chosen(book_id)?;
    let state = merge_with_library(&old, &new, mac, chosen.as_deref());
    let new_state = state != old;
    if new_state {
        library.set_ereader_reading_summary(book_id, state)?;
    }
    let marks = marks(koreader, kashkol);
    let new_highlights = (marks.koreader.is_some() || marks.kashkol.is_some())
        && library.take_ereader_highlights(
            book_id,
            marks.koreader,
            marks.kashkol,
            marks.deleted,
        )?;
    let moved = (theirs.is_some() || own.is_some())
        && library.save_ereader_places(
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

/// The books at `paths` on an e-reader that is a disk at `root`, with those of the
/// library they are. Nothing on the disk is changed.
pub fn list_usb_books(
    library: &Library,
    root: &Path,
    paths: Vec<String>,
) -> Result<Vec<EReaderListing>> {
    let mut prints = None;
    let mut list = Vec::with_capacity(paths.len());
    for on_disk in kashkol_koreader::books_on_disk(root, paths) {
        let file = root.join(&on_disk.path);
        let known = match library_book_for(library, &on_disk)? {
            Some(book) => Some(book),
            None => by_contents(library, &file, &mut prints)?,
        };
        let (title, authors, book_id, cover) = match known {
            Some(book) => (book.title, book.authors, Some(book.id), book.cover),
            None => {
                let (title, authors) = title_and_authors(&file)?;
                (title, authors, None, None)
            }
        };
        list.push(EReaderListing {
            path: on_disk.path,
            title,
            authors,
            size: on_disk.size,
            book_id,
            cover,
        });
    }
    Ok(list)
}

/// What KOReader and Kashkol noted about books on a Kindle that is a disk at
/// `root`, taken into the library. Nothing on the disk is changed.
pub fn read_progress_from_usb(library: &Library, root: &Path) -> Result<ProgressReport> {
    let mut report = ProgressReport::default();
    // Made when a book is not known by its name or title
    let mut prints = None;
    for disk in kashkol_koreader::read_kindle_disk(root) {
        let known = match library_book_for(library, &disk.book)? {
            Some(book) => Some(book),
            None => by_contents(library, &root.join(&disk.book.path), &mut prints)?,
        };
        let Some(book) = known else {
            report.unknown += 1;
            continue;
        };
        let saved = save_ereader_record(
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

pub fn read_progress(
    library: &Library,
    ereader: &mut dyn EReaderConnection,
    books: &[EReaderBook],
    hashes: &mut Hashes,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<ProgressReport> {
    let mut report = ProgressReport::default();
    let mut known = Vec::new();
    let found = identify(library, ereader, books, hashes)?;
    for (on_ereader, book) in books.iter().zip(found) {
        match book {
            Some(book) => known.push((book, on_ereader.path.as_str())),
            None => report.unknown += 1,
        }
    }
    let total = known.len();
    let mut done = 0;
    for books in known.chunks(AT_ONCE) {
        progress(done, total);
        let paths: Vec<&str> = books.iter().map(|(_, path)| *path).collect();
        let states = ereader.sidecars(&paths)?;
        let kashkol = ereader.kashkol_records(&paths)?;
        for (((book, path), state), kashkol) in books.iter().zip(states).zip(kashkol) {
            let saved = match state {
                Ok(None) if kashkol.is_none() => {
                    report.without_progress += 1;
                    continue;
                }
                Ok(state) => {
                    save_ereader_record(library, book.id, path, state.as_ref(), kashkol.as_ref())
                        .map_err(|e| e.to_string())
                }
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
