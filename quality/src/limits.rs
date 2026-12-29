// SPDX-License-Identifier: AGPL-3.0-only
//! The sizes of files and the unnamed numbers, and the comparing of lists.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use crate::numbers::{Number, rust_numbers, swift_numbers, typescript_numbers};
use crate::repo::{
    Outcome, Result, here, is_made, read_bytes, read_list, read_text, repo_files, root, suffix,
    whole, write_list, write_text,
};

const MAX_LINES: usize = 800;
const SOURCES: [&str; 7] = ["*.rs", "*.swift", "*.c", "*.cpp", "*.h", "*.py", "*.sh"];
/// Data, not code.
const TABLES: [&str; 1] = ["kindle/crates/lookup/engine/src/unicode_tables.rs"];
/// Where numbers must be named.
const NUMBERED: [&str; 6] = [
    "kindle/crates/*.rs",
    "macos/crates/*.rs",
    "shared/crates/*.rs",
    "macos/app/Sources/*.swift",
    "macos/crates/*.ts",
    "quality/*.ts",
];
const NUMBERS_HEADER: &str =
    "# Unnamed numbers in each file, counted by quality numbers. It may only shrink.";
const NAME_IT: &str =
    "Name each new number as a constant, or use the shared size and spacing constants.";

/// The sizes of each thing that has some.
pub type Sizes<K> = BTreeMap<K, Vec<i64>>;

/// The problems, and the list after shrinking.
pub fn compare<K: Ord + Clone>(
    found: &Sizes<K>,
    allowed: &Sizes<K>,
    label: impl Fn(&K, i64) -> String,
) -> (Vec<String>, Sizes<K>) {
    let mut problems = Vec::new();
    let mut kept = BTreeMap::new();
    let keys: BTreeSet<&K> = found.keys().chain(allowed.keys()).collect();
    let descending = |sizes: Option<&Vec<i64>>| {
        let mut sizes = sizes.cloned().unwrap_or_default();
        sizes.sort_by(|a, b| b.cmp(a));
        sizes
    };
    for key in keys {
        let now = descending(found.get(key));
        let may = descending(allowed.get(key));
        for i in 0..now.len().max(may.len()) {
            let problem = match (now.get(i), may.get(i)) {
                (Some(&now), None) => format!("new: {}", label(key, now)),
                (None, Some(&may)) => format!("no longer needed: {}", label(key, may)),
                (Some(&now), Some(&may)) if now > may => {
                    format!("grew from {may}: {}", label(key, now))
                }
                (Some(&now), Some(&may)) if now < may => {
                    format!("shrank from {may}: {}", label(key, now))
                }
                _ => continue,
            };
            problems.push(problem);
        }
        let smaller = now.iter().zip(&may).map(|(a, b)| *a.min(b)).collect();
        kept.insert(key.clone(), smaller);
    }
    (problems, kept)
}

/// Says the problems and sets the exit status.
pub fn finish(out: &mut Outcome, problems: &[String], name: impl Display, shrink: bool) {
    if problems.is_empty() {
        return;
    }
    out.say(&problems.join("\n"));
    let smaller = |p: &String| p.starts_with("shrank") || p.starts_with("no longer");
    if problems.iter().any(smaller) && !shrink {
        out.say(&format!(
            "Smaller is good: run `./check.sh --shrink {name}` to record it."
        ));
    }
    out.status = u8::from(!(shrink && problems.iter().all(smaller)));
}

/// A list of one size for each file.
fn read_sizes(list: &str) -> Result<Sizes<String>> {
    let mut sizes = BTreeMap::new();
    for row in read_list(&here().join(list), 2)? {
        sizes.insert(row[1].clone(), vec![whole(&row[0])?]);
    }
    Ok(sizes)
}

fn size_and_name(name: &String, size: i64) -> String {
    format!("{size} {name}")
}

/// The lines of a file that has too many of them.
fn too_long(name: &str, bytes: &[u8]) -> Option<i64> {
    if name.starts_with("vendor/") || TABLES.contains(&name) {
        return None;
    }
    let lines = bytes.iter().filter(|&&byte| byte == b'\n').count();
    (lines > MAX_LINES).then(|| i64::try_from(lines).unwrap_or(i64::MAX))
}

/// The source files over the limit.
pub fn check_files(shrink: bool) -> Result<Outcome> {
    let mut found = BTreeMap::new();
    for name in repo_files(&SOURCES)? {
        let bytes = read_bytes(&root().join(&name))?;
        if let Some(lines) = too_long(&name, &bytes) {
            found.insert(name, vec![lines]);
        }
    }
    let list = "large-files.txt";
    let (problems, kept) = compare(&found, &read_sizes(list)?, size_and_name);
    if shrink {
        let mut rows: Vec<(i64, &String)> = kept
            .iter()
            .filter_map(|(name, sizes)| sizes.first().map(|&size| (size, name)))
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let rows: Vec<String> = rows
            .iter()
            .map(|(size, name)| size_and_name(name, *size))
            .collect();
        write_list(&here().join(list), &rows)?;
    }
    let mut out = Outcome::default();
    finish(&mut out, &problems, "files", shrink);
    Ok(out)
}

/// Whether a file's numbers must be named: not a test, build script or made file.
pub fn is_counted(name: &str, source: &str) -> bool {
    let mut parts = name.split('/');
    let file = name.rsplit('/').next().unwrap_or(name);
    !parts.any(|part| matches!(part, "tests" | "Tests" | "examples"))
        && !file.ends_with("tests.rs")
        && file != "build.rs"
        && !is_made(source)
}

/// The unnamed numbers of each file that has some.
fn unnamed_numbers() -> Result<BTreeMap<String, Vec<Number>>> {
    let mut found = BTreeMap::new();
    for name in repo_files(&NUMBERED)? {
        let source = read_text(&root().join(&name))?;
        if !is_counted(&name, &source) {
            continue;
        }
        let numbers = match suffix(&name) {
            ".swift" => swift_numbers(&source),
            ".ts" => typescript_numbers(&source),
            _ => rust_numbers(&source),
        };
        let numbers = numbers.map_err(|error| {
            // Where the code cannot be read, say of which file
            if error.starts_with("line ") {
                format!("{name}: {error}")
            } else {
                error
            }
        })?;
        if !numbers.is_empty() {
            found.insert(name, numbers);
        }
    }
    Ok(found)
}

/// The unnamed numbers, against the list; `new` writes a list where there is none.
pub fn check_numbers(shrink: bool, new: bool) -> Result<Outcome> {
    let list = "numbers.txt";
    let store = here().join(list);
    if new && store.exists() {
        return Err(format!(
            "{list} is there already: delete it to write it anew"
        ));
    }
    let found = unnamed_numbers()?;
    let counts: Sizes<String> = found
        .iter()
        .map(|(name, numbers)| {
            let count = i64::try_from(numbers.len()).unwrap_or(i64::MAX);
            (name.clone(), vec![count])
        })
        .collect();
    let rows = |sizes: &Sizes<String>| -> Vec<String> {
        sizes
            .iter()
            .filter_map(|(name, sizes)| sizes.first().map(|&size| size_and_name(name, size)))
            .collect()
    };
    let mut out = Outcome::default();
    if new {
        write_text(&store, &format!("{NUMBERS_HEADER}\n"))?;
        write_list(&store, &rows(&counts))?;
        return Ok(out);
    }
    let allowed = read_sizes(list)?;
    let (problems, kept) = compare(&counts, &allowed, size_and_name);
    if shrink {
        write_list(&store, &rows(&kept))?;
    }
    let mut over = false;
    for (name, count) in &counts {
        let may = allowed.get(name).cloned().unwrap_or_else(|| vec![0]);
        if *count <= may {
            continue;
        }
        over = true;
        for number in &found[name] {
            out.say(&format!("{name}:{}: {}", number.line, number.text));
        }
    }
    if over {
        out.say(NAME_IT);
    }
    finish(&mut out, &problems, "numbers", shrink);
    Ok(out)
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
