use super::*;
use kashkol_koreader::parse_sidecar;
use kashkol_library::{KoreaderStars, NewHighlight, Progress, SavedPlaces};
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
    fn read_from(&self, sidecar: &str) -> bool {
        let state = parse_sidecar(format!("return {{ {sidecar} }}").as_bytes()).unwrap();
        save_ereader_record(&self.library, self.id, self.path, Some(&state), None).unwrap()
    }

    /// A reading of progress that finds Kashkol's data too, taken over on 2 March 2020
    fn both(&self, koreader: &str, kashkol: &str, newer: bool) -> bool {
        let parse = |s: &str| parse_sidecar(format!("return {{ {s} }}").as_bytes()).unwrap();
        let koreader = (!koreader.is_empty()).then(|| parse(koreader));
        let kashkol = KashkolRecord {
            sidecar: parse(kashkol),
            newer,
            imported: 1_583_100_000,
        };
        let koreader = koreader.as_ref();
        save_ereader_record(&self.library, self.id, self.path, koreader, Some(&kashkol)).unwrap()
    }

    fn koreader(&self, paragraph: u32, progress: f64, status: &str, day: &str) -> bool {
        self.read_from(&format!(
            r#"["last_xpointer"] = "/body/p[{paragraph}]", ["cre_dom_version"] = 20240114,
            ["percent_finished"] = {progress}, ["summary"] = {{ ["status"] = "{status}", ["modified"] = "{day}" }}"#
        ))
    }

    fn mac(&self, paragraph: u32, progress: f64) {
        let place = Place {
            xpointer: Some(format!("/body/p[{paragraph}]")),
            progress: Some(Progress(progress)),
            ..Place::default()
        };
        self.library
            .save_place(self.id, "epub".into(), place)
            .unwrap();
    }

    fn reading(&self) -> ReadingSummary {
        self.library.book(self.id).unwrap().reading
    }

    fn places(&self) -> SavedPlaces {
        let format = self.path.rsplit('.').next().unwrap().to_owned();
        self.library.places(self.id, format).unwrap()
    }
}

#[test]
fn a_stale_ereader_changes_nothing() {
    let s = setup("stale", "A - X.epub");
    assert!(s.koreader(1, 0.1, "reading", "2020-01-01"));
    assert!(!s.koreader(1, 0.1, "reading", "2020-01-01"));
    assert!(s.koreader(1, 0.12, "reading", "2020-01-01"));
    assert_eq!(s.reading().progress, Some(Progress(12.0)));
    assert_eq!(s.reading().last_read.as_deref(), Some("2020-01-01"));

    s.mac(5, 50.0);
    let finished = ReadingSummary {
        status: ReadingStatus::Finished,
        ..s.reading()
    };
    s.library
        .set_reading_summary(s.id, finished.clone())
        .unwrap();
    assert!(!s.koreader(1, 0.12, "reading", "2020-01-01"));
    assert_eq!(s.reading(), finished);
    let koreader = s.places().koreader.unwrap();
    assert_eq!(koreader.xpointer.as_deref(), Some("/body/p[1]"));
    assert_eq!(koreader.dom_version, Some(20240114));

    assert!(s.koreader(1, 0.12, "abandoned", "2999-01-01"));
    assert_eq!(s.reading().status, ReadingStatus::SetAside);
    assert_eq!(s.reading().progress, Some(Progress(50.0)));
}

#[test]
fn an_ereader_that_was_read_on_counts() {
    let s = setup("moved", "A - X.epub");
    s.koreader(1, 0.1, "reading", "2020-01-01");
    s.mac(5, 50.0);
    let today = s.reading().last_read;
    assert!(s.koreader(7, 0.7, "reading", "2020-01-01"));
    assert_eq!(s.reading().progress, Some(Progress(70.0)));
    assert_eq!(s.reading().last_read, today);
    assert_eq!(s.places().mac.unwrap().progress, Some(Progress(50.0)));
    assert_eq!(s.places().koreader.unwrap().progress, Some(Progress(70.0)));
    s.mac(6, 60.0);
    assert!(!s.koreader(7, 0.7, "reading", "2020-01-01"));
    assert_eq!(s.reading().progress, Some(Progress(60.0)));
    assert!(s.koreader(2, 0.2, "complete", "2020-01-01"));
    assert_eq!(s.reading().progress, Some(Progress(20.0)));
    assert_eq!(s.reading().status, ReadingStatus::Finished);
}

#[test]
fn the_first_reading_follows_the_ereader() {
    let s = setup("first", "A - X.epub");
    s.mac(5, 50.0);
    assert!(s.koreader(1, 0.1, "reading", "2020-01-01"));
    assert_eq!(s.reading().progress, Some(Progress(10.0)));
    s.mac(5, 50.0);
    assert!(!s.read_from(""));
    assert_eq!(s.reading().progress, Some(Progress(50.0)));
    assert!(s.places().koreader.is_some());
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
    let both =
        r#"{ ["drawer"] = "lighten", ["text"] = "both", ["pos0"] = "/a.0", ["pos1"] = "/a.4" }"#;
    let theirs = r#"{ ["drawer"] = "underscore", ["color"] = "red", ["text"] = "theirs", ["pos0"] = "/b.0", ["pos1"] = "/b.4" }"#;
    let sidecar = format!(r#"["annotations"] = {{ {both}, {theirs} }}"#);
    assert!(s.read_from(&sidecar));
    assert!(!s.read_from(&sidecar));
    let all = s.library.highlights(s.id).unwrap();
    let [ereader, mac] = all.as_slice() else {
        panic!("{all:?}")
    };
    assert_eq!(
        (ereader.text.as_str(), ereader.source),
        ("theirs", MadeBy::Koreader)
    );
    assert_eq!(
        (ereader.color.as_deref(), ereader.style.as_deref()),
        (Some("red"), Some("underscore"))
    );
    assert_eq!(
        (mac.note.as_deref(), mac.source),
        (Some("mine"), MadeBy::Mac)
    );
    assert!(!s.read_from(r#"["annotations"] = {}"#));
    assert_eq!(s.library.highlights(s.id).unwrap().len(), 2);
}

#[test]
fn pdfs() {
    let s = setup("pdf", "A - X.pdf");
    let sidecar = r#"["last_page"] = 14, ["percent_finished"] = 0.5, ["annotations"] = {
        { ["drawer"] = "lighten", ["text"] = "a", ["page"] = 3, ["pageno"] = 3,
          ["pos0"] = { ["page"] = 3, ["x"] = 1, ["y"] = 2 }, ["pos1"] = { ["page"] = 3, ["x"] = 4, ["y"] = 2 },
          ["pboxes"] = { { ["x"] = 1, ["y"] = 2, ["w"] = 3.5, ["h"] = 4 } } } }"#;
    assert!(s.read_from(sidecar));
    assert!(!s.read_from(sidecar));
    let koreader = s.places().koreader.unwrap();
    assert_eq!((koreader.page, koreader.xpointer), (Some(14), None));
    let highlight = s.library.highlights(s.id).unwrap().remove(0);
    assert_eq!((highlight.page, highlight.start), (Some(3), None));
    let rects: serde_json::Value = serde_json::from_str(&highlight.rects.unwrap()).unwrap();
    assert_eq!(
        rects,
        serde_json::json!([{"page": 3, "x": 1.0, "y": 2.0, "w": 3.5, "h": 4.0}])
    );
}

fn state(place: u32, progress: f64, status: &str, day: &str, marks: &[(&str, &str)]) -> String {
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
        r#"["last_xpointer"] = "/body/p[{place}]", ["percent_finished"] = {progress},
        ["summary"] = {{ ["status"] = "{status}", ["modified"] = "{day}" }},
        ["annotations"] = {{ {marks} }}"#
    )
}

fn marked(s: &Setup) -> Vec<(String, MadeBy)> {
    let all = s.library.highlights(s.id).unwrap();
    all.into_iter().map(|h| (h.text, h.source)).collect()
}

fn shown(s: &Setup) -> Option<String> {
    s.places().latest_on_ereader()?.xpointer.clone()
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
    assert_eq!(s.reading().progress, Some(Progress(90.0)));
    assert_eq!(s.reading().status, ReadingStatus::Finished);
    assert_eq!(shown(&s).as_deref(), Some("/body/p[9]"));
    assert_eq!(
        marked(&s),
        [
            ("old".into(), MadeBy::Koreader),
            ("new".into(), MadeBy::Kashkol)
        ]
    );

    // KOReader alone, as over Wi-Fi: nothing it says is new
    let before = (s.reading(), s.places(), s.library.highlights(s.id).unwrap());
    assert!(!s.read_from(&koreader));
    let after = (s.reading(), s.places(), s.library.highlights(s.id).unwrap());
    assert_eq!(after, before);

    // Read on in KOReader, it is shown again
    assert!(s.read_from(&state(3, 0.3, "reading", "2020-01-01", &[("old", OLD)])));
    assert_eq!(shown(&s).as_deref(), Some("/body/p[3]"));
    assert_eq!(s.reading().progress, Some(Progress(30.0)));
    assert_eq!(marked(&s).len(), 2);
}

#[test]
fn a_highlight_deleted_in_kashkol_stays_deleted() {
    let s = setup("deleted", "A - X.epub");
    let both = [("kept", OLD), ("deleted", OLD), ("since", LATER)];
    let koreader = state(1, 0.1, "reading", "2020-01-01", &both);
    assert!(s.read_from(&koreader));
    assert_eq!(marked(&s).len(), 3);

    // Kashkol took over two of them and one is gone; the third was made in
    // KOReader after that
    let kashkol = state(1, 0.1, "reading", "2020-01-01", &[("kept", OLD)]);
    assert!(s.both(&koreader, &kashkol, true));
    let left = [
        ("kept".into(), MadeBy::Koreader),
        ("since".into(), MadeBy::Koreader),
    ];
    assert_eq!(marked(&s), left);
    assert!(!s.read_from(&koreader));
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
    assert_eq!(s.reading().progress, Some(Progress(50.0)));
    // The same, then read on in Kashkol
    assert!(!s.both(&koreader, &kashkol, false));
    let kashkol = state(8, 0.8, "reading", "2020-01-01", &[]);
    assert!(s.both(&koreader, &kashkol, true));
    assert_eq!(shown(&s).as_deref(), Some("/body/p[8]"));
    // Opened at the beginning
    let opened = state(0, 0.0, "reading", "2020-01-01", &[]);
    s.both(&koreader, &opened, true);
    assert_eq!(s.reading().progress, Some(Progress(80.0)));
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
    assert_eq!(
        read_progress_from_usb(&s.library, &disk).unwrap(),
        ProgressReport::default()
    );
    put("kashkol/data/store/done", "version 1\n");

    let before = all_of(&disk);
    let report = read_progress_from_usb(&s.library, &disk).unwrap();
    assert_eq!(report.updated.len(), 1, "{report:?}");
    assert_eq!(shown(&s).as_deref(), Some("/body/p[7]"));
    assert_eq!(
        read_progress_from_usb(&s.library, &disk).unwrap().unchanged,
        1
    );
    assert_eq!(all_of(&disk), before);

    // Unplugged, or a Kindle without Kashkol
    let gone = s.dir.join("Gone");
    assert_eq!(
        read_progress_from_usb(&s.library, &gone).unwrap(),
        ProgressReport::default()
    );
}

fn choose(s: &Setup, status: ReadingStatus) {
    let state = ReadingSummary {
        status,
        ..s.reading()
    };
    s.library.set_reading_summary(s.id, state).unwrap();
}

#[test]
fn a_status_set_on_the_mac_gives_way_only_to_a_later_one() {
    let s = setup("chosen", "A - X.epub");
    choose(&s, ReadingStatus::Finished);
    s.koreader(1, 0.1, "reading", "2020-01-01");
    assert_eq!(s.reading().status, ReadingStatus::Finished);
    // Without a status, as before the book is closed for the first time
    s.read_from(r#"["percent_finished"] = 0.2"#);
    assert_eq!(s.reading().status, ReadingStatus::Finished);
    s.koreader(1, 0.3, "abandoned", "2999-01-01");
    assert_eq!(s.reading().status, ReadingStatus::SetAside);
}

#[test]
fn a_book_only_opened_on_the_ereader_is_being_read() {
    let s = setup("opened", "A - X.epub");
    // A rating alone is not a choice of status
    let rated = ReadingSummary {
        koreader_stars: Some(KoreaderStars(5)),
        ..s.reading()
    };
    s.library.set_reading_summary(s.id, rated).unwrap();
    s.read_from(r#"["percent_finished"] = 0.2"#);
    assert_eq!(s.reading().status, ReadingStatus::Reading);
    s.koreader(1, 0.3, "complete", "2020-01-01");
    assert_eq!(s.reading().status, ReadingStatus::Finished);
}

#[test]
fn a_place_without_progress_is_not_at_the_start() {
    let s = setup("unknown", "A - X.epub");
    assert!(s.read_from(r#"["last_xpointer"] = "/body/p[3]""#));
    let kept = serde_json::to_value(s.places()).unwrap();
    assert_eq!(kept["device"]["percent"], serde_json::Value::Null);
    assert_eq!(s.reading().progress, None);
}

#[test]
fn a_place_without_progress_keeps_the_known_one() {
    let s = setup("known", "A - X.epub");
    assert!(s.koreader(3, 0.4, "reading", "2020-01-01"));
    assert!(!s.read_from(r#"["last_xpointer"] = "/body/p[9]""#));
    let kept = serde_json::to_value(s.places()).unwrap();
    assert_eq!(kept["device"]["percent"], 40.0);
    assert_eq!(s.reading().progress, Some(Progress(40.0)));
}
