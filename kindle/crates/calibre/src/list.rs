//! `metadata.calibre` and `driveinfo.calibre`, as KOReader's `metadata.lua`
//! keeps them. Records are kept as the text they were, so unknown fields are
//! never changed.

use crate::{files, path, Error, Result};
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const MAX_LIST_BYTES: u64 = 32 << 20;
const MAX_DRIVE_BYTES: u64 = 1 << 20;

/// What KOReader keeps of the metadata calibre sends
const KEPT: [&str; 10] = [
    "uuid",
    "lpath",
    "last_modified",
    "size",
    "title",
    "authors",
    "author_sort",
    "tags",
    "series",
    "series_index",
];

#[derive(Debug, Clone, PartialEq)]
pub struct ListedBook {
    /// Relative to the books folder
    pub lpath: String,
    pub title: String,
    pub authors: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub tags: Vec<String>,
    pub size: Option<u64>,
    pub uuid: Option<String>,
}

struct Record {
    raw: Box<RawValue>,
    lpath: Option<String>,
}

impl Record {
    fn new(raw: Box<RawValue>) -> Self {
        let lpath = serde_json::from_str::<Value>(raw.get())
            .ok()
            .and_then(|v| Some(v.get("lpath")?.as_str()?.to_owned()));
        Self { raw, lpath }
    }

    fn value(&self) -> Value {
        serde_json::from_str(self.raw.get()).unwrap_or_default()
    }
}

/// Open it again after a wireless connection, which changes the files.
pub struct CalibreList {
    folder: PathBuf,
    list_file: PathBuf,
    drive_file: PathBuf,
    records: Vec<Record>,
    dirty: bool,
}

/// `name` if there is such a file, else `.name`, as KOReader looks for them
fn calibre_file(folder: &Path, name: &str) -> PathBuf {
    let plain = folder.join(name);
    if plain.is_file() {
        plain
    } else {
        folder.join(format!(".{name}"))
    }
}

fn set_aside(path: &Path) -> Result<()> {
    let mut kept = path.as_os_str().to_owned();
    kept.push(".damaged");
    fs::rename(path, kept)?;
    Ok(())
}

/// The file's JSON, setting a damaged one aside
fn load<T: serde::de::DeserializeOwned>(path: &Path, max: u64) -> Result<Option<T>> {
    let bytes = match files::read(path, max) {
        Err(e) if e.kind() == ErrorKind::FileTooLarge => return Err(Error::TooLarge),
        other => other?,
    };
    let Some(bytes) = bytes.filter(|b| !b.is_empty()) else {
        return Ok(None);
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(Some(value)),
        Err(_) => {
            set_aside(path)?;
            Ok(None)
        }
    }
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn texts(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

impl CalibreList {
    pub fn open(folder: &Path) -> Result<Self> {
        let list_file = calibre_file(folder, "metadata.calibre");
        let records: Vec<Box<RawValue>> = load(&list_file, MAX_LIST_BYTES)?.unwrap_or_default();
        Ok(Self {
            folder: folder.to_owned(),
            drive_file: calibre_file(folder, "driveinfo.calibre"),
            list_file,
            records: records.into_iter().map(Record::new).collect(),
            dirty: false,
        })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn len(&self) -> usize {
        self.lpaths().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn lpaths(&self) -> impl Iterator<Item = &str> {
        self.records.iter().filter_map(|r| r.lpath.as_deref())
    }

    /// Where the books are among the records
    pub(crate) fn places(&self) -> Vec<usize> {
        (0..self.records.len())
            .filter(|i| self.records[*i].lpath.is_some())
            .collect()
    }

    fn book(record: &Record) -> Option<ListedBook> {
        let lpath = record.lpath.clone()?;
        let value = record.value();
        Some(ListedBook {
            title: text(&value, "title").unwrap_or_else(|| lpath.clone()),
            authors: texts(&value, "authors"),
            series: text(&value, "series"),
            series_index: value.get("series_index").and_then(Value::as_f64),
            tags: texts(&value, "tags"),
            size: value.get("size").and_then(Value::as_u64),
            uuid: text(&value, "uuid"),
            lpath,
        })
    }

    pub fn books(&self) -> impl Iterator<Item = ListedBook> + '_ {
        self.records.iter().filter_map(Self::book)
    }

    fn position(&self, lpath: &str) -> Option<usize> {
        self.records
            .iter()
            .position(|r| r.lpath.as_deref() == Some(lpath))
    }

    /// FAT does not tell capitals apart
    pub(crate) fn same_file(&self, lpath: &str) -> Option<ListedBook> {
        let wanted = lpath.to_lowercase();
        let at = self.position(lpath).or_else(|| {
            self.records
                .iter()
                .position(|r| r.lpath.as_ref().is_some_and(|l| l.to_lowercase() == wanted))
        })?;
        Self::book(&self.records[at])
    }

    pub fn get(&self, lpath: &str) -> Option<ListedBook> {
        Self::book(&self.records[self.position(lpath)?])
    }

    /// The whole record, for calibre, which needs the two lists
    pub(crate) fn record(&self, index: usize) -> Option<Value> {
        let mut record = self.records.get(index)?.value();
        if let Value::Object(record) = &mut record {
            for key in ["authors", "tags"] {
                record
                    .entry(key)
                    .or_insert_with(|| Value::Array(Vec::new()));
            }
        }
        Some(record)
    }

    /// Adds a book or updates the fields calibre sent for it
    pub(crate) fn put(&mut self, lpath: &str, metadata: &Value) {
        let at = self.position(lpath);
        let old = at.map(|at| self.records[at].value());
        let mut record = match &old {
            Some(Value::Object(old)) => old.clone(),
            _ => Map::new(),
        };
        for key in KEPT {
            if let Some(value) = metadata.get(key) {
                record.insert(key.to_owned(), value.clone());
            }
        }
        record.insert("lpath".to_owned(), lpath.into());
        let record = Value::Object(record);
        if old.as_ref() == Some(&record) {
            return;
        }
        let Ok(raw) = serde_json::value::to_raw_value(&record) else {
            return;
        };
        let record = Record {
            raw,
            lpath: Some(lpath.to_owned()),
        };
        match at {
            Some(at) => self.records[at] = record,
            None => self.records.push(record),
        }
        self.dirty = true;
    }

    pub(crate) fn remove(&mut self, lpath: &str) {
        let before = self.records.len();
        self.records.retain(|r| r.lpath.as_deref() != Some(lpath));
        self.dirty |= self.records.len() != before;
    }

    /// Drops the books that are no longer there, and returns how many. Nothing
    /// is dropped if the folder itself cannot be read.
    pub fn prune(&mut self) -> usize {
        if fs::read_dir(&self.folder).is_err() {
            return 0;
        }
        let before = self.records.len();
        self.records.retain(|record| {
            let Some(lpath) = &record.lpath else {
                return true;
            };
            let Some(file) = path::inside(&self.folder, lpath) else {
                return true;
            };
            !matches!(fs::metadata(file), Err(e) if e.kind() == ErrorKind::NotFound)
        });
        let gone = before - self.records.len();
        self.dirty |= gone > 0;
        gone
    }

    /// Writes only if something changed
    pub fn save(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let mut out = b"[".to_vec();
        for (i, record) in self.records.iter().enumerate() {
            out.extend_from_slice(if i == 0 { b"\n" } else { b",\n" });
            out.extend_from_slice(record.raw.get().as_bytes());
        }
        out.extend_from_slice(b"\n]\n");
        files::replace(&self.list_file, &out)?;
        self.dirty = false;
        Ok(())
    }

    pub(crate) fn drive_info(&self) -> Result<Map<String, Value>> {
        Ok(load(&self.drive_file, MAX_DRIVE_BYTES)?.unwrap_or_default())
    }

    /// Keeps the device name there was, which says whose folder this is
    pub(crate) fn set_drive_info(&self, mut new: Map<String, Value>) -> Result<()> {
        let old = self.drive_info()?;
        if let Some(name) = old.get("device_name").filter(|n| !n.is_null()) {
            new.insert("device_name".to_owned(), name.clone());
        }
        if new != old {
            files::replace(&self.drive_file, Value::Object(new).to_string().as_bytes())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_fields_stay_and_gone_books_go() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.epub"), "a").unwrap();
        let file = dir.path().join("metadata.calibre");
        let a = r##"{"lpath": "a.epub", "title":"T", "series":"S", "series_index": 2.5,
  "user_metadata":{"#x":{"#value#":1e300}}, "tags":["x"]}"##;
        let text = format!(r#"[{a}, {{"lpath":"gone.epub"}}, 7]"#);
        fs::write(&file, &text).unwrap();

        let mut list = CalibreList::open(dir.path()).unwrap();
        list.save().unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text, "not rewritten");
        let book = list.get("a.epub").unwrap();
        assert_eq!((book.title.as_str(), book.series_index), ("T", Some(2.5)));
        assert_eq!(list.prune(), 1);
        list.save().unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            format!("[\n{a},\n7\n]\n")
        );

        // The same details again are not a change
        list.put("a.epub", &serde_json::json!({ "title": "T" }));
        assert!(!list.dirty);
        list.put("a.epub", &serde_json::json!({ "title": "U", "junk": 1 }));
        let value = list.record(0).unwrap();
        assert_eq!(value["user_metadata"]["#x"]["#value#"], 1e300);
        assert_eq!(value.get("junk"), None);
    }

    #[test]
    fn a_damaged_list_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        for damaged in ["[{", "{}", "\0\0"] {
            fs::write(dir.path().join(".metadata.calibre"), damaged).unwrap();
            assert!(CalibreList::open(dir.path()).unwrap().is_empty());
            let kept = dir.path().join(".metadata.calibre.damaged");
            assert_eq!(fs::read_to_string(kept).unwrap(), damaged);
            assert!(!dir.path().join(".metadata.calibre").exists());
        }
        let file = fs::File::create(dir.path().join(".metadata.calibre")).unwrap();
        file.set_len(MAX_LIST_BYTES + 1).unwrap();
        assert!(matches!(
            CalibreList::open(dir.path()),
            Err(Error::TooLarge)
        ));
    }
}
