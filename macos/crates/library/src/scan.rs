use crate::epub;
use crate::error::{Error, IoContext, Result};
use crate::fsops::{Fingerprint, Stamp};
use crate::library::Library;
use crate::model::{FileProblem, ScanReport};
use crate::names;
use crate::store::{self, FileRow};
use book_files::format;
use rusqlite::Transaction;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const COPY_PATIENCE: Duration = Duration::from_secs(10);

struct Found {
    name: String,
    print: Fingerprint,
}

#[derive(Default)]
struct Matches {
    unchanged: Vec<(FileRow, Found)>,
    renamed: Vec<(FileRow, Found)>,
    changed: Vec<(FileRow, Found)>,
    missing: Vec<FileRow>,
    new: Vec<Found>,
}

pub(crate) fn run(library: &Library) -> Result<ScanReport> {
    let lock = library.lock()?;
    let tracked = store::all_files(&library.db())?;
    let mut report = ScanReport::default();
    let (found, unreadable) = {
        let untracked = library.untracked();
        list_folder(library.root(), &tracked, &untracked, &mut report)?
    };
    let matches = compare(tracked, found, &unreadable);

    if matches.differ() {
        library.write(|tx| save_scan(tx, &matches))?;
    }

    for (row, file) in matches.unchanged {
        if row.missing {
            report.returned.push(file.name);
        } else {
            report.unchanged += 1;
        }
    }
    for (row, file) in matches.renamed {
        report.renamed.push((row.name, file.name));
    }
    report.changed = matches.changed.into_iter().map(|(_, f)| f.name).collect();
    report.missing = matches.missing.into_iter().map(|row| row.name).collect();

    let mut untracked = HashMap::new();
    for file in matches.new {
        let twin = store::file_by_hash(&library.db(), &file.print.sha256)?;
        if let Some(twin) = twin.as_ref().filter(|twin| !twin.missing) {
            untracked.insert(names::key(&file.name), file.print);
            report.duplicates.push(FileProblem {
                file_name: file.name,
                reason: format!("same contents as {}", twin.name),
            });
            continue;
        }
        if is_incomplete(&library.root().join(&file.name), &file.print) {
            report.problems.push(FileProblem {
                file_name: file.name,
                reason: "it seems to be still copying, update the library again later".to_owned(),
            });
            continue;
        }
        match (
            library.add_found_file(&lock, &file.name, &file.print, None),
            twin,
        ) {
            (Ok(outcome), Some(twin)) => {
                report.missing.retain(|name| *name != twin.name);
                report.returned.push(outcome.file_name);
            }
            (Ok(outcome), None) => report.adopted.push(outcome),
            (Err(e @ Error::Io { .. }), _) => report.problems.push(FileProblem {
                file_name: file.name,
                reason: e.to_string(),
            }),
            (Err(e), _) => return Err(e),
        }
    }
    *library.untracked() = untracked;
    Ok(report)
}

impl Matches {
    fn differ(&self) -> bool {
        !self.renamed.is_empty()
            || !self.changed.is_empty()
            || self.missing.iter().any(|row| !row.missing)
            || self.unchanged.iter().any(|(row, f)| needs_update(row, f))
    }
}

fn save_scan(tx: &Transaction, matches: &Matches) -> Result<()> {
    let moved = matches.renamed.iter().chain(&matches.changed);
    for (row, _) in moved.clone() {
        store::release_name(tx, row.id)?;
    }
    let unchanged = matches.unchanged.iter();
    for (row, file) in moved.chain(unchanged.filter(|(row, f)| needs_update(row, f))) {
        store::update_file(tx, row.id, &file.name, &file.print)?;
    }
    for row in matches.missing.iter().filter(|row| !row.missing) {
        store::mark_missing(tx, row.id)?;
    }
    Ok(())
}

fn needs_update(row: &FileRow, file: &Found) -> bool {
    row.missing || row.name != file.name || row.print != file.print
}

fn is_incomplete(path: &Path, print: &Fingerprint) -> bool {
    let format = format::format_of(&path.to_string_lossy());
    if !format::holds_epub(&format) {
        return false;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let modified = Duration::from_nanos(u64::try_from(print.stamp.mtime_ns).unwrap_or(0));
    now.saturating_sub(modified) < COPY_PATIENCE && !epub::is_zip(path)
}

fn list_folder(
    root: &Path,
    tracked: &[FileRow],
    untracked: &HashMap<String, Fingerprint>,
    report: &mut ScanReport,
) -> Result<(Vec<Found>, HashSet<String>)> {
    let known: HashMap<&str, &FileRow> = tracked.iter().map(|r| (r.key.as_str(), r)).collect();
    let mut found = Vec::new();
    let mut unreadable = HashSet::new();
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for entry in fs::read_dir(root).context("read", root)? {
        let entry = entry.context("read", root)?;
        let is_file = entry.file_type().context("read", &entry.path())?.is_file();
        let name = entry.file_name();
        let hidden = name.as_encoded_bytes().starts_with(b".");
        if is_file && !hidden {
            names.push(name);
        }
    }
    names.sort();
    for name in names {
        let Some(name) = name.to_str().map(str::to_owned) else {
            report.problems.push(FileProblem {
                file_name: name.to_string_lossy().into_owned(),
                reason: "the name is not valid Unicode".to_owned(),
            });
            continue;
        };
        let key = names::key(&name);
        let row = known.get(key.as_str());
        if row.is_none() && !format::is_library_format(&format::format_of(&name)) {
            report.ignored.push(name);
            continue;
        }
        if !seen.insert(key.clone()) {
            report.problems.push(FileProblem {
                file_name: name,
                reason: "another file has the same name in different case".to_owned(),
            });
            continue;
        }
        match fingerprint(
            &root.join(&name),
            row.map(|row| &row.print).or(untracked.get(&key)),
        ) {
            Ok(print) => found.push(Found { name, print }),
            Err(e) => {
                report.problems.push(FileProblem {
                    file_name: name,
                    reason: e.to_string(),
                });
                unreadable.insert(key);
            }
        }
    }
    Ok((found, unreadable))
}

fn fingerprint(path: &Path, known: Option<&Fingerprint>) -> Result<Fingerprint> {
    match known {
        Some(known) if Stamp::of(path)? == known.stamp => Ok(known.clone()),
        _ => Fingerprint::of(path),
    }
}

fn compare(tracked: Vec<FileRow>, found: Vec<Found>, unreadable: &HashSet<String>) -> Matches {
    let mut result = Matches::default();
    let mut by_key: HashMap<String, Found> = found
        .into_iter()
        .map(|file| (names::key(&file.name), file))
        .collect();

    let mut rows = Vec::new();
    for row in tracked {
        if unreadable.contains(&row.key) {
            continue;
        }
        let same = by_key
            .get(&row.key)
            .is_some_and(|f| f.print.sha256 == row.print.sha256);
        match by_key.remove(&row.key) {
            Some(file) if same => result.unchanged.push((row, file)),
            Some(file) => {
                by_key.insert(row.key.clone(), file);
                rows.push(row);
            }
            None => rows.push(row),
        }
    }

    let mut by_hash: HashMap<String, Vec<String>> = HashMap::new();
    for (key, file) in &by_key {
        by_hash
            .entry(file.print.sha256.clone())
            .or_default()
            .push(key.clone());
    }
    for keys in by_hash.values_mut() {
        keys.sort_by(|a, b| b.cmp(a));
    }
    let mut unmatched = Vec::new();
    for row in rows {
        let key = by_hash.get_mut(&row.print.sha256).and_then(Vec::pop);
        match key.and_then(|key| by_key.remove(&key)) {
            Some(file) => result.renamed.push((row, file)),
            None => unmatched.push(row),
        }
    }
    for row in unmatched {
        match by_key.remove(&row.key) {
            Some(file) => result.changed.push((row, file)),
            None => result.missing.push(row),
        }
    }

    result.new = by_key.into_values().collect();
    result.new.sort_by(|a, b| a.name.cmp(&b.name));
    result
}
