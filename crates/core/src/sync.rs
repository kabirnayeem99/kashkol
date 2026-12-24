use crate::Result;
use kashkol_koreader::{DeviceBook, Link, ReadingStatus as DeviceStatus};
use kashkol_library::{Book, Highlight, Library, Place, ReadingState, ReadingStatus, Source};
use serde::{Deserialize, Serialize};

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

fn merge(old: &ReadingState, new: &kashkol_koreader::ReadingState, mac: OnMac) -> ReadingState {
    let newer_date = new.status_changed > old.last_read;
    let stale = mac == OnMac::DeviceStale;
    ReadingState {
        percent: new.percent.filter(|_| !stale).or(old.percent),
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

fn place(state: &kashkol_koreader::ReadingState) -> Option<Place> {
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

fn save(
    library: &Library,
    book_id: i64,
    path: &str,
    new: kashkol_koreader::ReadingState,
) -> Result<bool> {
    let old = library.book(book_id)?.reading;
    let format = path
        .rsplit_once('.')
        .map_or("", |(_, ext)| ext)
        .to_lowercase();
    let known = library.places(book_id, format.clone())?.device;
    let place = place(&new);
    let stale = match (&known, &place) {
        (Some(known), Some(place)) => known.is_same_spot(place),
        (None, Some(_)) => false,
        (_, None) => true,
    };
    let mac = match (library.was_read_on_mac(book_id)?, stale) {
        (false, _) => OnMac::No,
        (true, false) => OnMac::DeviceMoved,
        (true, true) => OnMac::DeviceStale,
    };
    let state = merge(&old, &new, mac);
    let new_state = state != old;
    if new_state {
        library.set_reading_state(book_id, state)?;
    }
    let highlights: Vec<Highlight> = new.highlights.into_iter().map(highlight).collect();
    // Never lose highlights to a device on which the book was opened afresh
    let new_highlights = !highlights.is_empty() && library.set_highlights(book_id, highlights)?;
    let moved = match place {
        Some(place) => library.save_device_place(book_id, format, place)?,
        None => false,
    };
    Ok(new_state || new_highlights || moved)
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
        for ((book, path), state) in books.iter().zip(device.reading_states(&paths)?) {
            let saved = match state {
                Ok(Some(state)) => save(library, book.id, path, state).map_err(|e| e.to_string()),
                Ok(None) => {
                    report.without_progress += 1;
                    continue;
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
mod tests {
    use super::*;
    use kashkol_koreader::parse_sidecar;
    use kashkol_library::{NewHighlight, Places};
    use std::path::PathBuf;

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
            save(&self.library, self.id, self.path, state).unwrap()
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
}
