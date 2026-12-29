//! Round trips against KOReader's Lua. Runs when `KOREADER_SOURCE` names a
//! KOReader folder (with `frontend` and `ffi`), and needs `luajit`.

use kashkol_reading_data::lua::{self, Key, Table, Value};
use kashkol_reading_data::{
    Annotation, MetadataFolder, NewHighlight, Place, ReadingStatus, RecordFolders, Saved,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

struct KoReader {
    source: PathBuf,
    folders: RecordFolders,
    root: tempfile::TempDir,
}

fn koreader(preferred: MetadataFolder) -> Option<KoReader> {
    let source = std::env::var_os("KOREADER_SOURCE")?.into();
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("hashdocsettings")).unwrap();
    Some(KoReader {
        source,
        folders: RecordFolders {
            store: None,
            preferred,
            dir: Some(root.path().join("docsettings")),
            hash: Some(root.path().join("hashdocsettings")),
        },
        root,
    })
}

impl KoReader {
    fn run(&self, command: &str, target: &Path) -> Vec<u8> {
        let preferred = match self.folders.preferred {
            MetadataFolder::Doc => "doc",
            MetadataFolder::Dir => "dir",
            MetadataFolder::Hash => "hash",
        };
        let out = Command::new("luajit")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/koreader.lua"))
            .arg(&self.source)
            .arg(self.folders.dir.as_ref().unwrap())
            .arg(self.folders.hash.as_ref().unwrap())
            .args([preferred, command])
            .arg(target)
            .output()
            .expect("luajit");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    }

    /// The file KOReader reads for a book, and the table it gets
    fn open(&self, book: &str) -> (String, Table) {
        let out = self.run("open", Path::new(book));
        let end = out.iter().position(|&c| c == b'\n').unwrap();
        let table = [b"return ", &out[end + 1..]].concat();
        (
            String::from_utf8_lossy(&out[..end]).into_owned(),
            lua::parse(&table).unwrap(),
        )
    }

    fn book(&self, name: &str, size: usize) -> String {
        let path = self.root.path().join(name);
        let bytes: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
        fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_owned()
    }
}

/// Every kind of value: all bytes, both scripts, awkward numbers
fn awkward() -> Table {
    let mut t = Table::default();
    t.set("all bytes", Some(Value::String((0..=255).collect())));
    t.set("before digits", Some("\u{0}1\u{1}2\r3\u{7f}4".into()));
    t.set("বাংলা", Some("রবীন্দ্রনাথ ঠাকুর\nগীতাঞ্জলি".into()));
    t.set("اردو", Some("می\u{200C}خواہم \"دیوان\" \\".into()));
    let numbers = [
        0.0,
        -1.0,
        0.5,
        1.0 / 3.0,
        0.1 + 0.2,
        1e-9,
        1e15,
        2f64.powi(53),
        1e300,
        20_240_114.0,
    ];
    t.set(
        "numbers",
        Some(Table::from_list(numbers.map(Value::from)).into()),
    );
    let mut sparse = Table::default();
    sparse.0.insert(Key::Number(9.0), false.into());
    sparse.0.insert(Key::Number(10.0), Table::default().into());
    t.set("sparse", Some(sparse.into()));
    t
}

fn highlight(n: u32, text: &str) -> Annotation {
    Annotation::highlight(&NewHighlight {
        start: &format!("/body/DocFragment[{n}]/body/p[1]/text().0"),
        end: &format!("/body/DocFragment[{n}]/body/p[1]/text().9"),
        text,
        chapter: Some("پہلا باب"),
        page_number: Some(n),
        drawer: "underscore",
        color: "gray",
        datetime: "2026-12-27 10:00:00",
    })
}

fn place(n: u32) -> Place {
    Place::Xpointer {
        xpointer: format!("/body/DocFragment[{n}]/body/p[1]/text().0"),
        dom_version: 20_240_114,
    }
}

#[test]
fn koreader_finds_and_reads_what_is_written() {
    for preferred in [
        MetadataFolder::Doc,
        MetadataFolder::Dir,
        MetadataFolder::Hash,
    ] {
        let Some(ko) = koreader(preferred) else {
            return;
        };
        // Sizes around the sampled places of the partial MD5
        for (name, size) in [
            ("নদী - دریا.v2.epub", 5000),
            ("small.epub", 100),
            ("exact.pdf", 4096),
            ("large.epub", 1_100_000),
        ] {
            let path = ko.book(name, size);
            let mut book = ko.folders.open(&path).unwrap();
            book.set_place(&place(2), 1.0 / 3.0);
            book.set_status(ReadingStatus::SetAside, "2026-12-27");
            book.put_annotation(highlight(2, "নদীর ওপারে\nدریا \"کنارے\""));
            book.put_annotation(Annotation::bookmark("/x[3]", "in باب", Some(3), "d"));
            assert_eq!(book.save().unwrap(), Saved::Written);

            let (file, table) = ko.open(&path);
            assert_eq!(&table, book.table(), "{preferred:?} {name}");
            let written = fs::read(&file).unwrap();
            assert_eq!(written, lua::file(&file, book.table()));
            let folder = match preferred {
                MetadataFolder::Doc => "/",
                MetadataFolder::Dir => "/docsettings/",
                MetadataFolder::Hash => "/hashdocsettings/",
            };
            assert!(file.contains(folder), "{file}");
        }
    }
}

#[test]
fn every_value_is_written_as_koreader_writes_it() {
    let Some(ko) = koreader(MetadataFolder::Doc) else {
        return;
    };
    let file = ko.root.path().join("t.lua");
    let table = awkward();
    fs::write(&file, lua::file("t.lua", &table)).unwrap();
    let theirs = ko.run("dump", &file);
    let read = lua::parse(&[b"return ", theirs.as_slice()].concat()).unwrap();
    // LuaJIT prints 14 digits, so compare the longer numbers apart
    let without_numbers = |t: &Table| {
        let mut t = t.clone();
        t.set("numbers", None);
        t
    };
    assert_eq!(without_numbers(&read), without_numbers(&table));
    assert_eq!(theirs, lua::dump(&read), "not the same bytes");

    // Loaded by Lua, every number is the one that was written
    let exact = luajit_numbers(&file);
    let numbers: Vec<f64> = exact.lines().map(|l| l.parse().unwrap()).collect();
    let want: Vec<f64> = table
        .table("numbers")
        .unwrap()
        .list()
        .map(|v| match v {
            Value::Number(n) => *n,
            _ => panic!(),
        })
        .collect();
    assert_eq!(numbers, want);
}

fn luajit_numbers(file: &Path) -> String {
    let code = "for _, n in ipairs(dofile(arg[1]).numbers) do print(string.format('%.17g', n)) end";
    let script = file.with_extension("print.lua");
    fs::write(&script, code).unwrap();
    let out = Command::new("luajit")
        .arg(script)
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_session_in_koreader_is_merged() {
    let Some(ko) = koreader(MetadataFolder::Doc) else {
        return;
    };
    let path = ko.book("কিতাব.epub", 3000);
    let mut ours = ko.folders.open(&path).unwrap();
    ours.set_place(&place(1), 0.1);
    ours.put_annotation(highlight(1, "made in Kashkol"));
    ours.save().unwrap();

    ours.put_annotation(highlight(2, "not yet saved"));
    // KOReader's file must be seen as later than ours
    std::thread::sleep(Duration::from_millis(1100));
    let opened = SystemTime::now();
    ko.run("read-on", Path::new(&path));
    assert!(ko.folders.open(&path).unwrap().last_read().unwrap() + Duration::from_secs(1) > opened);

    assert_eq!(ours.save().unwrap(), Saved::Merged);
    assert_eq!(ours.saved_place().fraction, Some(0.75));
    let texts: Vec<_> = ours.highlights().into_iter().map(|h| h.text).collect();
    assert_eq!(
        texts,
        ["made in Kashkol", "not yet saved", "made in KOReader"]
    );
    assert_eq!(&ko.open(&path).1, ours.table());
}

#[test]
fn old_bookmarks_migrate_as_in_koreader() {
    let Some(ko) = koreader(MetadataFolder::Doc) else {
        return;
    };
    let old = br#"return {
    ["bookmarks"] = {
        [1] = { ["datetime"] = "d3", ["highlighted"] = true, ["notes"] = "three", ["page"] = "/p[9].0",
            ["pos0"] = "/p[9].0", ["pos1"] = "/p[9].4", ["text"] = "my own note", ["chapter"] = "c" },
        [2] = { ["datetime"] = "d2", ["notes"] = "in chapter", ["page"] = "/p[5].0", ["text"] = "" },
        [3] = { ["datetime"] = "d1", ["highlighted"] = true, ["notes"] = "one", ["page"] = "/p[2].0",
            ["pos0"] = "/p[2].0", ["pos1"] = "/p[2].4", ["text"] = "Page 2 one @ d1" },
    },
    ["highlight"] = {
        [2] = { [1] = { ["datetime"] = "d1", ["drawer"] = "invert", ["pos0"] = "/p[2].0", ["pos1"] = "/p[2].4", ["text"] = "one" } },
        [7] = { [1] = { ["datetime"] = "d0", ["drawer"] = "lighten", ["pos0"] = "/p[7].0", ["pos1"] = "/p[7].4", ["text"] = "before 2014" } },
        [9] = { [1] = { ["datetime"] = "d3", ["drawer"] = "underscore", ["color"] = "red", ["pos0"] = "/p[9].0", ["pos1"] = "/p[9].4", ["edited"] = true } },
    },
}"#;
    let path = ko.book("old.epub", 2000);
    let file = ko.root.path().join("old.sdr/metadata.epub.lua");
    fs::create_dir(file.parent().unwrap()).unwrap();
    fs::write(&file, old).unwrap();
    let theirs = ko.run("migrate", &file);
    let theirs = lua::parse(&[b"return ", theirs.as_slice()].concat()).unwrap();
    let ours = ko.folders.open(&path).unwrap().annotations();
    // Page numbers come from the engine, which is not here
    let plain = |mut t: Table| {
        t.set("pageno", None);
        t
    };
    let mut theirs: Vec<Table> = theirs
        .list()
        .map(|v| match v {
            Value::Table(t) => plain(t.clone()),
            _ => panic!(),
        })
        .collect();
    let ours: Vec<Table> = ours.into_iter().map(|a| plain(a.0)).collect();
    // Without `highlights_imported` KOReader takes a highlight that is in both
    // tables a second time, as a copy or without its text. Kashkol takes it once
    theirs.dedup();
    theirs.retain(|t| t.get("text").is_some());
    assert_eq!(ours, theirs);
}
