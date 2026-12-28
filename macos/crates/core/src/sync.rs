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

fn merge(old: &ReadingState, new: &DeviceState, mac: OnMac) -> ReadingState {
    let newer_date = new.status_changed > old.last_read;
    let stale = mac == OnMac::DeviceStale;
    // The very beginning, as of a book only just opened, undoes nothing
    let percent = new
        .percent
        .filter(|p| !stale && (*p > 0.0 || old.percent.is_none()));
    ReadingState {
        percent: percent.or(old.percent),
        status: match new.status {
            _ if stale && !newer_date => old.status,
            Some(DeviceStatus::Finished) => ReadingStatus::Finished,
            Some(DeviceStatus::OnHold) => ReadingStatus::OnHold,
            // KOReader sets no status before the book is closed for the first time
            Some(DeviceStatus::Reading) | None => ReadingStatus::Reading,
        },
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
    let state = merge(&old, &new, mac);
    let new_state = state != old;
    if new_state {
        library.set_reading_state(book_id, state)?;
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

/// What Kashkol noted about books on a Kindle that is a disk at `root`, and
/// KOReader about the same, taken into the library. Nothing on the disk is
/// changed.
pub fn sync_disk(library: &Library, root: &Path) -> Result<SyncReport> {
    let mut report = SyncReport::default();
    for disk in kashkol_koreader::read_disk(root) {
        let Some(book) = find_book(library, &disk.book)? else {
            report.unknown += 1;
            continue;
        };
        let saved = save(
            library,
            book.id,
            &disk.book.path,
            disk.koreader.as_ref(),
            Some(&disk.kashkol),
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
const AT_ONCE: usize = 16;

pub fn sync_reading(
    library: &Library,
    device: &mut dyn Link,
    books: &[DeviceBook],
    progress: &mut dyn FnMut(usize, usize),
) -> Result<SyncReport> {
    let mut report = SyncReport::default();
    let mut known = Vec::new();
    for on_device in books {
        match find_book(library, on_device)? {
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
mod tests {
    use super::*;
    use kashkol_koreader::parse_sidecar;
    use kashkol_library::{NewHighlight, Places};
    use std::path::{Path, PathBuf};

    struct Setup {
        dir: PathBuf,
        library: Library,
        id: i64,
        path: &'static str,
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn setup(name: &str, path: &'static str) -> Setup {
        let dir = std::env::temp_dir().join(format!("kashkol-sync-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let library = Library::create(dir.join("Books")).unwrap();
        std::fs::write(dir.join(path), name).unwrap();
        let id = library.add(dir.join(path)).unwrap().book_id;
        Setup {
            dir,
            library,
            id,
            path,
        }
    }

    impl Setup {
        fn sync(&self, sidecar: &str) -> bool {
            let state = parse_sidecar(format!("return {{ {sidecar} }}").as_bytes()).unwrap();
            save(&self.library, self.id, self.path, Some(&state), None).unwrap()
        }

        /// A sync that finds Kashkol's data too, taken over on 2 March 2020
        fn both(&self, koreader: &str, kashkol: &str, newer: bool) -> bool {
            let parse = |s: &str| parse_sidecar(format!("return {{ {s} }}").as_bytes()).unwrap();
            let koreader = (!koreader.is_empty()).then(|| parse(koreader));
            let kashkol = KashkolBook {
                state: parse(kashkol),
                newer,
                imported: 1_583_100_000,
            };
            let koreader = koreader.as_ref();
            save(&self.library, self.id, self.path, koreader, Some(&kashkol)).unwrap()
        }

        fn device(&self, paragraph: u32, percent: f64, status: &str, day: &str) -> bool {
            self.sync(&format!(
                r#"["last_xpointer"] = "/body/p[{paragraph}]", ["cre_dom_version"] = 20240114,
                ["percent_finished"] = {percent}, ["summary"] = {{ ["status"] = "{status}", ["modified"] = "{day}" }}"#
            ))
        }

        fn mac(&self, paragraph: u32, percent: f64) {
            let place = Place {
                place: Some(format!("/body/p[{paragraph}]")),
                percent,
                ..Place::default()
            };
            self.library
                .save_place(self.id, "epub".into(), place)
                .unwrap();
        }

        fn reading(&self) -> ReadingState {
            self.library.book(self.id).unwrap().reading
        }

        fn places(&self) -> Places {
            let format = self.path.rsplit('.').next().unwrap().to_owned();
            self.library.places(self.id, format).unwrap()
        }
    }

    #[test]
    fn a_stale_device_changes_nothing() {
        let s = setup("stale", "A - X.epub");
        assert!(s.device(1, 0.1, "reading", "2020-01-01"));
        assert!(!s.device(1, 0.1, "reading", "2020-01-01"));
        assert!(s.device(1, 0.12, "reading", "2020-01-01"));
        assert_eq!(s.reading().percent, Some(12.0));
        assert_eq!(s.reading().last_read.as_deref(), Some("2020-01-01"));

        s.mac(5, 50.0);
        let finished = ReadingState {
            status: ReadingStatus::Finished,
            ..s.reading()
        };
        s.library.set_reading_state(s.id, finished.clone()).unwrap();
        assert!(!s.device(1, 0.12, "reading", "2020-01-01"));
        assert_eq!(s.reading(), finished);
        let device = s.places().device.unwrap();
        assert_eq!(device.place.as_deref(), Some("/body/p[1]"));
        assert_eq!(device.dom_version, Some(20240114));

        assert!(s.device(1, 0.12, "abandoned", "2999-01-01"));
        assert_eq!(s.reading().status, ReadingStatus::OnHold);
        assert_eq!(s.reading().percent, Some(50.0));
    }

    #[test]
    fn a_device_that_was_read_on_counts() {
        let s = setup("moved", "A - X.epub");
        s.device(1, 0.1, "reading", "2020-01-01");
        s.mac(5, 50.0);
        let today = s.reading().last_read;
        assert!(s.device(7, 0.7, "reading", "2020-01-01"));
        assert_eq!(s.reading().percent, Some(70.0));
        assert_eq!(s.reading().last_read, today);
        assert_eq!(s.places().mac.unwrap().percent, 50.0);
        assert_eq!(s.places().device.unwrap().percent, 70.0);
        s.mac(6, 60.0);
        assert!(!s.device(7, 0.7, "reading", "2020-01-01"));
        assert_eq!(s.reading().percent, Some(60.0));
        assert!(s.device(2, 0.2, "complete", "2020-01-01"));
        assert_eq!(s.reading().percent, Some(20.0));
        assert_eq!(s.reading().status, ReadingStatus::Finished);
    }

    #[test]
    fn the_first_sync_follows_the_device() {
        let s = setup("first", "A - X.epub");
        s.mac(5, 50.0);
        assert!(s.device(1, 0.1, "reading", "2020-01-01"));
        assert_eq!(s.reading().percent, Some(10.0));
        s.mac(5, 50.0);
        assert!(!s.sync(""));
        assert_eq!(s.reading().percent, Some(50.0));
        assert!(s.places().device.is_some());
    }

    #[test]
    fn highlights_of_the_mac_stay() {
        let s = setup("highlights", "A - X.epub");
        let mine = NewHighlight {
            text: "both".into(),
            note: Some("mine".into()),
            start: Some("/a.0".into()),
            end: Some("/a.4".into()),
            ..NewHighlight::default()
        };
        s.library.add_highlight(s.id, mine).unwrap();
        let both = r#"{ ["drawer"] = "lighten", ["text"] = "both", ["pos0"] = "/a.0", ["pos1"] = "/a.4" }"#;
        let theirs = r#"{ ["drawer"] = "underscore", ["color"] = "red", ["text"] = "theirs", ["pos0"] = "/b.0", ["pos1"] = "/b.4" }"#;
        let sidecar = format!(r#"["annotations"] = {{ {both}, {theirs} }}"#);
        assert!(s.sync(&sidecar));
        assert!(!s.sync(&sidecar));
        let all = s.library.highlights(s.id).unwrap();
        let [device, mac] = all.as_slice() else {
            panic!("{all:?}")
        };
        assert_eq!(
            (device.text.as_str(), device.source),
            ("theirs", Source::Device)
        );
        assert_eq!(
            (device.color.as_deref(), device.style.as_deref()),
            (Some("red"), Some("underscore"))
        );
        assert_eq!(
            (mac.note.as_deref(), mac.source),
            (Some("mine"), Source::Mac)
        );
        assert!(!s.sync(r#"["annotations"] = {}"#));
        assert_eq!(s.library.highlights(s.id).unwrap().len(), 2);
    }

    #[test]
    fn pdfs() {
        let s = setup("pdf", "A - X.pdf");
        let sidecar = r#"["last_page"] = 14, ["percent_finished"] = 0.5, ["annotations"] = {
            { ["drawer"] = "lighten", ["text"] = "a", ["page"] = 3, ["pageno"] = 3,
              ["pos0"] = { ["page"] = 3, ["x"] = 1, ["y"] = 2 }, ["pos1"] = { ["page"] = 3, ["x"] = 4, ["y"] = 2 },
              ["pboxes"] = { { ["x"] = 1, ["y"] = 2, ["w"] = 3.5, ["h"] = 4 } } } }"#;
        assert!(s.sync(sidecar));
        assert!(!s.sync(sidecar));
        let device = s.places().device.unwrap();
        assert_eq!((device.page, device.place), (Some(14), None));
        let highlight = s.library.highlights(s.id).unwrap().remove(0);
        assert_eq!((highlight.page, highlight.start), (Some(3), None));
        let rects: serde_json::Value = serde_json::from_str(&highlight.rects.unwrap()).unwrap();
        assert_eq!(
            rects,
            serde_json::json!([{"page": 3, "x": 1.0, "y": 2.0, "w": 3.5, "h": 4.0}])
        );
    }

    fn state(place: u32, percent: f64, status: &str, day: &str, marks: &[(&str, &str)]) -> String {
        let marks: String = marks
            .iter()
            .map(|(text, datetime)| {
                format!(
                    r#"{{ ["drawer"] = "lighten", ["text"] = "{text}", ["datetime"] = "{datetime}",
                    ["pos0"] = "/{text}.0", ["pos1"] = "/{text}.4" }}, "#
                )
            })
            .collect();
        format!(
            r#"["last_xpointer"] = "/body/p[{place}]", ["percent_finished"] = {percent},
            ["summary"] = {{ ["status"] = "{status}", ["modified"] = "{day}" }},
            ["annotations"] = {{ {marks} }}"#
        )
    }

    fn marked(s: &Setup) -> Vec<(String, Source)> {
        let all = s.library.highlights(s.id).unwrap();
        all.into_iter().map(|h| (h.text, h.source)).collect()
    }

    fn shown(s: &Setup) -> Option<String> {
        s.places().latest_on_device()?.place.clone()
    }

    const OLD: &str = "2020-01-01 10:00:00";
    const LATER: &str = "2020-04-01 10:00:00";

    #[test]
    fn what_came_from_kashkol_is_not_undone_by_koreader() {
        let s = setup("kashkol", "A - X.epub");
        let koreader = state(1, 0.1, "reading", "2020-01-01", &[("old", OLD)]);
        let kashkol = state(
            9,
            0.9,
            "complete",
            "2020-05-01",
            &[("old", OLD), ("new", LATER)],
        );
        assert!(s.both(&koreader, &kashkol, true));
        assert!(!s.both(&koreader, &kashkol, true));
        assert_eq!(s.reading().percent, Some(90.0));
        assert_eq!(s.reading().status, ReadingStatus::Finished);
        assert_eq!(shown(&s).as_deref(), Some("/body/p[9]"));
        assert_eq!(
            marked(&s),
            [
                ("old".into(), Source::Device),
                ("new".into(), Source::Kashkol)
            ]
        );

        // KOReader alone, as over Wi-Fi: nothing it says is new
        let before = (s.reading(), s.places(), s.library.highlights(s.id).unwrap());
        assert!(!s.sync(&koreader));
        let after = (s.reading(), s.places(), s.library.highlights(s.id).unwrap());
        assert_eq!(after, before);

        // Read on in KOReader, it is shown again
        assert!(s.sync(&state(3, 0.3, "reading", "2020-01-01", &[("old", OLD)])));
        assert_eq!(shown(&s).as_deref(), Some("/body/p[3]"));
        assert_eq!(s.reading().percent, Some(30.0));
        assert_eq!(marked(&s).len(), 2);
    }

    #[test]
    fn a_highlight_deleted_in_kashkol_stays_deleted() {
        let s = setup("deleted", "A - X.epub");
        let both = [("kept", OLD), ("deleted", OLD), ("since", LATER)];
        let koreader = state(1, 0.1, "reading", "2020-01-01", &both);
        assert!(s.sync(&koreader));
        assert_eq!(marked(&s).len(), 3);

        // Kashkol took over two of them and one is gone; the third was made in
        // KOReader after that
        let kashkol = state(1, 0.1, "reading", "2020-01-01", &[("kept", OLD)]);
        assert!(s.both(&koreader, &kashkol, true));
        let left = [
            ("kept".into(), Source::Device),
            ("since".into(), Source::Device),
        ];
        assert_eq!(marked(&s), left);
        assert!(!s.sync(&koreader));
        assert_eq!(marked(&s), left);

        // All of them deleted
        let none = state(1, 0.1, "reading", "2020-01-01", &[]);
        let koreader = state(1, 0.1, "reading", "2020-01-01", &[("kept", OLD)]);
        assert!(s.both(&koreader, &none, true));
        assert!(marked(&s).is_empty(), "{:?}", marked(&s));
    }

    #[test]
    fn the_place_read_last_counts_and_the_beginning_undoes_nothing() {
        let s = setup("newer", "A - X.epub");
        let koreader = state(5, 0.5, "reading", "2020-01-01", &[]);
        let kashkol = state(2, 0.2, "reading", "2020-01-01", &[]);
        assert!(s.both(&koreader, &kashkol, false));
        assert_eq!(shown(&s).as_deref(), Some("/body/p[5]"));
        assert_eq!(s.reading().percent, Some(50.0));
        // The same, then read on in Kashkol
        assert!(!s.both(&koreader, &kashkol, false));
        let kashkol = state(8, 0.8, "reading", "2020-01-01", &[]);
        assert!(s.both(&koreader, &kashkol, true));
        assert_eq!(shown(&s).as_deref(), Some("/body/p[8]"));
        // Opened at the beginning
        let opened = state(0, 0.0, "reading", "2020-01-01", &[]);
        s.both(&koreader, &opened, true);
        assert_eq!(s.reading().percent, Some(80.0));
        assert_ne!(shown(&s).as_deref(), Some("/body/p[0]"));
    }

    #[test]
    fn dates_well_before() {
        let day = 1_583_107_200; // 2 March 2020
        assert!(is_well_before(Some("2020-02-28 23:00:00"), day));
        assert!(!is_well_before(Some("2020-03-01 23:00:00"), day));
        assert!(!is_well_before(Some("2021-01-01 00:00:00"), day));
        assert!(!is_well_before(None, day));
    }

    /// Every file under `folder`, with its contents and time
    fn all_of(folder: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
        let mut ans = Vec::new();
        for entry in std::fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().path())
        {
            if entry.is_dir() {
                ans.extend(all_of(&entry));
            } else {
                let time = entry.metadata().unwrap().modified().unwrap();
                ans.push((entry.clone(), std::fs::read(&entry).unwrap(), time));
            }
        }
        ans.sort();
        ans
    }

    #[test]
    fn a_kindle_that_is_a_disk() {
        let s = setup("disk", "A - X.epub");
        let disk = s.dir.join("Kindle");
        let put = |place: &str, contents: &str| {
            let path = disk.join(place);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        };
        let noted = "kashkol/data/store/docsettings/mnt/us";
        put("documents/A - X.epub", "x");
        put("documents/Damaged.epub", "x");
        put(
            "documents/A - X.sdr/metadata.epub.lua",
            &format!(
                "return {{ {} }}",
                state(1, 0.1, "reading", "2020-01-01", &[])
            ),
        );
        put(
            &format!("{noted}/documents/A - X.sdr/metadata.epub.lua"),
            &format!(
                "return {{ {} }}",
                state(7, 0.7, "reading", "2020-01-01", &[])
            ),
        );
        put(
            &format!("{noted}/documents/Damaged.sdr/metadata.epub.lua"),
            "return {",
        );
        put(
            &format!("{noted}/documents/Gone.sdr/metadata.epub.lua"),
            "return {}",
        );
        put(
            "kashkol/data/store/history.lua",
            r#"return { { ["time"] = 200, ["file"] = "/mnt/us/documents/A - X.epub" } }"#,
        );
        put(
            "koreader/history.lua",
            r#"return { { ["time"] = 100, ["file"] = "/mnt/base-us/documents/A - X.epub" } }"#,
        );
        // Data of a version this does not know, or an import that did not end
        put("kashkol/data/store/done", "version 2\n");
        assert_eq!(sync_disk(&s.library, &disk).unwrap(), SyncReport::default());
        put("kashkol/data/store/done", "version 1\n");

        let before = all_of(&disk);
        let report = sync_disk(&s.library, &disk).unwrap();
        assert_eq!(report.updated.len(), 1, "{report:?}");
        assert_eq!(shown(&s).as_deref(), Some("/body/p[7]"));
        assert_eq!(sync_disk(&s.library, &disk).unwrap().unchanged, 1);
        assert_eq!(all_of(&disk), before);

        // Unplugged, or a Kindle without Kashkol
        let gone = s.dir.join("Gone");
        assert_eq!(sync_disk(&s.library, &gone).unwrap(), SyncReport::default());
    }
}
