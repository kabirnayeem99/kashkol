use super::*;
use crate::export::{self, Format};
use crate::folders::MetadataFolder;
use crate::safe::{Step, FAULT};
use crate::NewHighlight;
use std::fs::File;

const WAIT: Duration = Duration::from_secs(30);

struct Fixture {
    root: tempfile::TempDir,
    folders: RecordFolders,
    book: String,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let book = root.path().join("বই - کتاب.epub");
    fs::write(&book, vec![7; 5000]).unwrap();
    Fixture {
        folders: RecordFolders {
            store: None,
            preferred: MetadataFolder::Doc,
            dir: Some(root.path().join("docsettings")),
            hash: Some(root.path().join("hashdocsettings")),
        },
        book: book.to_str().unwrap().to_owned(),
        root,
    }
}

impl Fixture {
    fn open(&self) -> ReadingRecord {
        self.folders.open(&self.book).unwrap()
    }

    fn file(&self) -> PathBuf {
        self.root.path().join("বই - کتاب.sdr/metadata.epub.lua")
    }

    /// As another program would, a moment after what is there
    fn replace(&self, table: &Table) {
        fs::create_dir_all(self.file().parent().unwrap()).unwrap();
        fs::write(self.file(), lua::file("x", table)).unwrap();
        set_time(&self.file(), SystemTime::now() + Duration::from_secs(5));
    }
}

fn set_time(path: &Path, time: SystemTime) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

fn place(n: u32) -> Place {
    Place::Xpointer {
        xpointer: format!("/body/DocFragment[{n}]/body/p[1]/text().0"),
        dom_version: 20_240_114,
    }
}

fn highlight(n: u32, text: &str) -> Annotation {
    Annotation::highlight(&NewHighlight {
        start: &format!("/body/DocFragment[{n}]/body/p[1]/text().0"),
        end: &format!("/body/DocFragment[{n}]/body/p[1]/text().9"),
        text,
        chapter: Some("پہلا باب"),
        page_number: Some(n),
        drawer: "lighten",
        color: "gray",
        datetime: "2026-12-27 10:00:00",
    })
}

fn texts(book: &ReadingRecord) -> Vec<String> {
    book.highlights().into_iter().map(|h| h.text).collect()
}

#[test]
fn a_new_book_gets_what_koreader_expects() {
    let f = fixture();
    let mut book = f.open();
    assert_eq!(book.save().unwrap(), Saved::No);
    assert!(!f.file().exists());
    book.set_place(&place(2), 0.25);
    book.put_annotation(highlight(2, "নদীর ওপারে\nدریا کنارے"));
    assert_eq!(book.save().unwrap(), Saved::Written);

    let again = f.open();
    assert_eq!(again.table(), book.table());
    assert_eq!(again.saved_place().fraction, Some(0.25));
    assert_eq!(again.status(), Some(ReadingStatus::Reading));
    assert_eq!(again.table().number("cre_dom_version"), Some(20_240_114.0));
    assert_eq!(again.table().str("doc_path").unwrap(), f.book);
    assert_eq!(again.table().str("partial_md5_checksum").unwrap().len(), 32);
    assert_eq!(texts(&again), ["নদীর ওপারে\nدریا کنارے"]);
    assert!(again.last_read().is_some());
}

#[test]
fn page_turns_are_written_rarely() {
    let f = fixture();
    let mut book = f.open();
    let start = Instant::now();
    book.set_place(&place(1), 0.1);
    assert_eq!(book.save_if_due(start, WAIT).unwrap(), Saved::Written);
    book.set_place(&place(2), 0.2);
    let soon = start + Duration::from_secs(29);
    assert_eq!(book.save_if_due(soon, WAIT).unwrap(), Saved::No);
    assert!(book.has_unsaved_changes());
    assert_eq!(
        book.save_if_due(start + WAIT, WAIT).unwrap(),
        Saved::Written
    );
    // The same place again is not a change
    book.set_place(&place(2), 0.2);
    assert_eq!(book.save().unwrap(), Saved::No);
}

#[test]
fn every_interruption_leaves_a_whole_file() {
    let steps = [
        Step::Create,
        Step::Write,
        Step::Sync,
        Step::KeepOld,
        Step::Rename,
    ];
    for (step, power_lost, aged) in steps
        .iter()
        .flat_map(|&s| [(s, false), (s, true)])
        .flat_map(|(s, p)| [(s, p, false), (s, p, true)])
    {
        let f = fixture();
        let mut book = f.open();
        book.set_place(&place(1), 0.1);
        book.save().unwrap();
        if aged {
            set_time(&f.file(), SystemTime::now() - Duration::from_secs(3600));
        }
        book.set_place(&place(2), 0.2);

        FAULT.set(Some((step, power_lost)));
        let result = book.save();
        FAULT.set(None);

        // A fresh file is replaced in one rename, with nothing kept first
        let old = safe::with_suffix(&f.file(), ".old");
        let skipped = step == Step::KeepOld && !aged && old.exists();
        assert_eq!(result.is_ok(), skipped, "{step:?} {power_lost} {aged}");
        if !skipped {
            assert!(book.has_unsaved_changes());
            let on_disk = f.open().saved_place().fraction;
            assert_eq!(on_disk, Some(0.1), "{step:?} {power_lost} {aged}");
            if !power_lost {
                assert!(f.file().exists());
                assert!(!safe::with_suffix(&f.file(), ".tmp").exists());
            }
            book.save().unwrap();
        }
        assert_eq!(f.open().saved_place().fraction, Some(0.2));
    }
}

#[test]
fn a_cut_off_file_falls_back_to_the_old_one_and_is_kept() {
    let f = fixture();
    let mut book = f.open();
    book.set_place(&place(1), 0.1);
    book.save().unwrap();
    set_time(&f.file(), SystemTime::now() - Duration::from_secs(3600));
    book.set_place(&place(2), 0.2);
    book.save().unwrap();

    let whole = fs::read(f.file()).unwrap();
    for damaged in [&whole[..whole.len() / 2], &[0; 4096], b"", b"return {}"] {
        fs::write(f.file(), damaged).unwrap();
        let mut book = f.open();
        assert_eq!(book.saved_place().fraction, Some(0.1));
        book.set_place(&place(3), 0.3);
        book.save().unwrap();
        let kept = safe::with_suffix(&f.file(), ".damaged");
        assert_eq!(fs::read(kept).unwrap(), damaged);
        // The good backup was not overwritten by the damaged file
        fs::remove_file(f.file()).unwrap();
        assert_eq!(f.open().saved_place().fraction, Some(0.1));
    }
}

#[test]
fn damage_while_open_does_not_bring_back_an_older_state() {
    let f = fixture();
    let mut book = f.open();
    book.put_annotation(highlight(1, "first"));
    book.save().unwrap();
    set_time(&f.file(), SystemTime::now() - Duration::from_secs(3600));
    book.put_annotation(highlight(2, "second"));
    book.save().unwrap();

    fs::write(f.file(), "return {").unwrap();
    book.set_place(&place(3), 0.3);
    assert_eq!(book.save().unwrap(), Saved::Written);
    assert_eq!(texts(&f.open()), ["first", "second"]);
}

#[test]
fn huge_files() {
    let f = fixture();
    fs::create_dir_all(f.file().parent().unwrap()).unwrap();
    let many = (0..3000).map(|i| highlight(i, &"ক".repeat(200)).0.into());
    let mut t = Table::default();
    t.set("annotations", Some(Table::from_list(many).into()));
    f.replace(&t);
    let mut book = f.open();
    assert_eq!(book.annotations().len(), 3000);
    book.set_place(&place(1), 0.5);
    book.save().unwrap();

    // Too large to read is never overwritten
    let huge = vec![b'x'; lua::MAX_BYTES + 1];
    fs::write(f.file(), &huge).unwrap();
    book.set_place(&place(2), 0.6);
    assert!(matches!(book.save(), Err(Error::TooLarge(_))));
    assert!(matches!(f.folders.open(&f.book), Err(Error::TooLarge(_))));
    assert_eq!(fs::read(f.file()).unwrap(), huge);
}

#[test]
fn a_vanished_book_and_a_read_only_folder() {
    let f = fixture();
    let mut book = f.open();
    book.set_place(&place(1), 0.1);
    fs::remove_file(&f.book).unwrap();
    assert!(matches!(book.save(), Err(Error::BookMissing(_))));
    assert!(!f.file().exists());

    // Where the folder cannot be made, KOReader's docsettings folder is used
    fs::write(&f.book, "book").unwrap();
    fs::write(f.file().parent().unwrap(), "in the way").unwrap();
    book.save().unwrap();
    assert_eq!(f.open().saved_place().fraction, Some(0.1));

    let mut only = RecordFolders::default().open(&f.book).unwrap();
    only.set_place(&place(2), 0.2);
    assert!(only.save().is_err());
    assert!(only.has_unsaved_changes());
}

/// What both start from, then each goes its own way
fn shared(f: &Fixture) -> ReadingRecord {
    let mut book = f.open();
    book.set_place(&place(1), 0.1);
    book.put_annotation(highlight(1, "both"));
    book.put_annotation(highlight(2, "removed by Kashkol"));
    book.put_annotation(highlight(3, "removed by KOReader"));
    book.save().unwrap();
    f.open()
}

#[test]
fn koreaders_changes_are_merged() {
    let f = fixture();
    let mut ours = shared(&f);
    let mut theirs = f.open();
    theirs.set_place(&place(9), 0.9);
    theirs.set_status(ReadingStatus::Finished, "2026-12-28");
    theirs.put_annotation(highlight(5, "added by KOReader"));
    let gone = highlight(3, "").id();
    theirs.remove_annotation(&gone);
    let mut table = theirs.table().clone();
    table.set("unknown", Some("kept".into()));

    let id = highlight(2, "").id();
    assert!(ours.remove_annotation(&id));
    ours.put_annotation(highlight(4, "added by Kashkol"));
    assert!(
        ours.edit_annotation(&highlight(1, "").id(), "2026-12-27 11:00:00", |a| {
            a.set_note(Some("note"))
        })
    );
    ours.set_place(&place(4), 0.4);
    f.replace(&table);

    // Their file is later than our move, so their place wins
    assert_eq!(ours.save().unwrap(), Saved::Merged);
    let now = f.open();
    assert_eq!(now.saved_place().fraction, Some(0.9));
    assert_eq!(now.status(), Some(ReadingStatus::Finished));
    assert_eq!(now.table().str("unknown").unwrap(), "kept");
    assert_eq!(
        texts(&now),
        ["both", "added by Kashkol", "added by KOReader"]
    );
    assert_eq!(now.highlights()[0].note.as_deref(), Some("note"));
    assert_eq!(
        now.table().bool("annotations_externally_modified"),
        Some(true)
    );
    assert_eq!(ours.table(), now.table());
}

#[test]
fn a_later_move_wins_and_an_unmoved_place_does_not() {
    let f = fixture();
    let mut ours = shared(&f);
    let mut theirs = ours.table().clone();
    theirs.set("percent_finished", Some(0.9.into()));
    f.replace(&theirs);
    set_time(&f.file(), SystemTime::now() - Duration::from_secs(100));
    ours.set_place(&place(4), 0.4);
    assert_eq!(ours.save().unwrap(), Saved::Merged);
    assert_eq!(f.open().saved_place().fraction, Some(0.4));

    // Only a highlight here: their place stays, even from long ago
    let mut theirs = ours.table().clone();
    theirs.set("percent_finished", Some(0.7.into()));
    f.replace(&theirs);
    set_time(&f.file(), SystemTime::now() - Duration::from_secs(100));
    ours.put_annotation(highlight(8, "later"));
    ours.save().unwrap();
    assert_eq!(f.open().saved_place().fraction, Some(0.7));
}

#[test]
fn the_newest_of_the_locations_is_read() {
    let f = fixture();
    let mut t = Table::default();
    let file = Folders::of(&f.folders, &f.book)
        .dir
        .unwrap()
        .join("metadata.epub.lua");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    t.set("percent_finished", Some(0.3.into()));
    fs::write(&file, lua::file("x", &t)).unwrap();
    assert_eq!(f.open().saved_place().fraction, Some(0.3));
    t.set("percent_finished", Some(0.6.into()));
    f.replace(&t);
    assert_eq!(f.open().saved_place().fraction, Some(0.6));
}

#[test]
fn old_bookmarks_become_annotations_only_when_changed() {
    let f = fixture();
    let old = lua::parse(
        br#"return { ["bookmarks"] = { [1] = { ["datetime"] = "d", ["highlighted"] = true,
        ["notes"] = "words", ["page"] = "/a.0", ["pos0"] = "/a.0", ["pos1"] = "/a.4",
        ["text"] = "Page 3 words @ d" } },
        ["highlight"] = { [3] = { [1] = { ["datetime"] = "d", ["drawer"] = "invert",
        ["pos0"] = "/a.0", ["pos1"] = "/a.4", ["text"] = "words" } } },
        ["highlights_imported"] = true }"#,
    )
    .unwrap();
    f.replace(&old);
    let mut book = f.open();
    assert_eq!(texts(&book), ["words"]);
    assert_eq!(book.highlights()[0].note, None);
    book.set_place(&place(2), 0.2);
    book.save().unwrap();
    assert!(f.open().table().get("annotations").is_none());

    book.put_annotation(highlight(5, "new"));
    book.save().unwrap();
    let now = f.open();
    assert_eq!(texts(&now), ["words", "new"]);
    assert!(now.table().get("bookmarks").is_some());
}

#[test]
fn look_and_counts() {
    let f = fixture();
    let mut t = Table::default();
    t.set("copt_font_gamma", Some(15.0.into()));
    t.set("stats", Some(Table::default().into()));
    f.replace(&t);
    let mut book = f.open();
    let look = Appearance {
        font_face: Some("Literata".to_owned()),
        font_size: Some(26.0),
        side_margins: Some((15.0, 15.0)),
        publisher_fonts: Some(false),
        alignment: Some(crate::Alignment::Left),
        // Read as KOReader wrote it
        gamma: Some(15.0),
        ..Appearance::default()
    };
    book.set_appearance(&look);
    let mut noted = highlight(1, "a");
    noted.set_note(Some("n"));
    book.put_annotation(noted);
    book.put_annotation(highlight(2, "b"));
    book.put_annotation(Annotation::bookmark("/x.0", "in one", Some(3), "d"));
    book.save().unwrap();
    let now = f.open();
    assert_eq!(now.appearance(), look);
    assert_eq!(now.table().number("copt_font_gamma"), Some(15.0));
    let stats = now.table().table("stats").unwrap();
    assert_eq!(
        (stats.number("highlights"), stats.number("notes")),
        (Some(1.0), Some(1.0))
    );
    assert_eq!((now.annotations().len(), now.highlights().len()), (3, 2));
}

#[test]
fn export_to_markdown_and_text() {
    let f = fixture();
    let mut book = f.open();
    let mut noted = highlight(1, "# not a *heading*\n1. nor a list");
    noted.set_note(Some("میرا نوٹ"));
    book.put_annotation(noted);
    book.save().unwrap();

    let path = f
        .root
        .path()
        .join("out")
        .join(export::file_name("বই: \"ক\"?. ", Format::Markdown));
    assert!(path.ends_with("বই_ _ক__.md"));
    assert_eq!(
        export::book_to_file(&book, Format::Markdown, &path).unwrap(),
        1
    );
    let md = fs::read_to_string(&path).unwrap();
    assert!(md.starts_with("# বই - کتاب\n\n## پہلا باب\n\n> \\# not a \\*heading\\*\n> 1\\. nor"));
    assert!(md.contains("میرا نوٹ\n\n— page 1, 2026-12-27 10:00:00\n"));

    let done = export::all_to_file(
        &f.folders,
        [f.book.as_str(), "/nowhere.epub"],
        Format::Text,
        &path,
    )
    .unwrap();
    assert_eq!((done.books, done.highlights), (1, 1));
    assert_eq!(done.failed, ["/nowhere.epub"]);
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("Note: میرا نوٹ"));

    let long = export::file_name(&"ک".repeat(300), Format::Text);
    assert!(long.len() <= 204 && long.ends_with(".txt"));
    assert_eq!(export::file_name(" ..", Format::Text), "highlights.txt");
}

#[test]
fn settings_of_koreader_say_where_to_write() {
    let f = fixture();
    let ko = f.root.path().join("koreader");
    fs::create_dir(&ko).unwrap();
    assert_eq!(
        RecordFolders::of_koreader(&ko).preferred,
        MetadataFolder::Doc
    );
    fs::write(
        ko.join("settings.reader.lua"),
        "return {[\"document_metadata_folder\"] = \"hash\",}",
    )
    .unwrap();
    let folders = RecordFolders::of_koreader(&ko);
    assert_eq!(folders.preferred, MetadataFolder::Hash);
    let mut book = folders.open(&f.book).unwrap();
    book.set_place(&place(1), 0.1);
    book.save().unwrap();
    assert_eq!(
        folders.open(&f.book).unwrap().saved_place().fraction,
        Some(0.1)
    );
    assert!(!f.file().exists());
}

#[test]
fn being_told_about_a_books_fonts_is_remembered() {
    let f = fixture();
    let mut book = f.open();
    assert!(!book.told_own_fonts());
    book.tell_own_fonts();
    book.save().unwrap();
    assert!(f.open().told_own_fonts());
}

#[test]
fn the_chapter_is_kept_with_the_place() {
    let f = fixture();
    let mut book = f.open();
    book.set_place(&place(2), 0.25);
    book.set_chapter_title("দ্বিতীয় অধ্যায়");
    book.save().unwrap();
    let mut again = f.open();
    assert_eq!(again.table().str("chapter_title").unwrap(), "দ্বিতীয় অধ্যায়");
    // The same title again is nothing to write.
    again.set_chapter_title("দ্বিতীয় অধ্যায়");
    assert_eq!(again.save().unwrap(), Saved::No);
    again.set_chapter_title("");
    again.save().unwrap();
    assert_eq!(f.open().table().str("chapter_title"), None);
}

#[test]
fn marks_without_a_page_number() {
    let f = fixture();
    let mut book = f.open();
    let marked = |n: u32| {
        Annotation::highlight(&NewHighlight {
            start: &format!("/body/DocFragment[{n}]/body/p[1]/text().0"),
            end: &format!("/body/DocFragment[{n}]/body/p[1]/text().9"),
            text: &n.to_string(),
            chapter: None,
            page_number: None,
            drawer: "lighten",
            color: "gray",
            datetime: "2026-12-27 10:00:00",
        })
    };
    book.put_annotation(marked(2));
    book.put_annotation(marked(1));
    let place = "/body/DocFragment[3]/body/p[1]/text().0";
    book.put_annotation(Annotation::bookmark(place, "in three", None, "d"));
    book.save().unwrap();

    let book = f.open();
    let all = book.annotations();
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|a| a.0.get("pageno").is_none()));
    let highlights = book.highlights();
    assert_eq!(texts(&book), ["1", "2"], "in the order of their places");
    assert!(highlights
        .iter()
        .all(|h| h.page.is_none() && h.start.is_some()));
}

#[test]
fn a_name_a_mac_cannot_open_has_a_copy_of_its_record() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let own = RecordFolders::own(&data);
    let copies = data.join("store").join("plain-names");
    let saved = |name: &str, at: f64| {
        let path = root.path().join(name);
        fs::write(&path, vec![3; 4000]).unwrap();
        let path = path.to_str().unwrap().to_owned();
        let mut book = own.open(&path).unwrap();
        book.set_place(&place(2), at);
        book.save().unwrap();
        path
    };
    saved("plain.epub", 0.5);
    assert!(!copies.exists());

    let split = saved("হুমা\u{9af}\u{9bc}ূন.epub", 0.25);
    let copy = || {
        let files: Vec<_> = fs::read_dir(&copies).unwrap().flatten().collect();
        assert_eq!(files.len(), 1);
        fs::read(files[0].path()).unwrap()
    };
    let told = lua::parse(&copy()).unwrap();
    assert_eq!(told.str("doc_path").as_deref(), Some(&*split));
    assert_eq!(told.number("percent_finished"), Some(0.25));

    // One written before there were copies gets its copy later.
    fs::remove_dir_all(&copies).unwrap();
    own.copy_records_under_plain_names([split.as_str()]);
    assert_eq!(lua::parse(&copy()).unwrap(), told);
}
