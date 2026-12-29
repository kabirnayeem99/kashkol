// SPDX-License-Identifier: AGPL-3.0-only
//! What the checks share: the repository's files, its lists and its text.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Why a check could not be done.
pub type Result<T> = std::result::Result<T, String>;

/// What a check says and how it ends.
#[derive(Default)]
pub struct Outcome {
    pub status: u8,
    pub out: String,
    pub err: String,
}

impl Outcome {
    /// Adds a line to what is printed.
    pub fn say(&mut self, line: &str) {
        self.out.push_str(line);
        self.out.push('\n');
    }

    /// Ends the check with why it could not be done.
    pub fn fail(&mut self, error: &str) {
        self.err = format!("quality: {error}\n");
        self.status = 1;
    }
}

/// The repository's root: the folder above this program's source.
pub fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.parent().unwrap_or(here).to_path_buf()
}

/// The folder with the list files.
pub fn here() -> PathBuf {
    root().join("quality")
}

/// The name of a path's last part.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The ending of a file's name, with its dot; "" where there is none.
pub fn suffix(name: &str) -> &str {
    let last = name.rsplit('/').next().unwrap_or(name);
    match last.rfind('.') {
        Some(at) if at > 0 => &last[at..],
        _ => "",
    }
}

/// A failure of the system's, with the path it happened to.
fn io_error(error: &io::Error, path: &Path) -> String {
    let said = error.to_string();
    let said = said.split(" (os error").next().unwrap_or_default();
    match error.raw_os_error() {
        Some(code) => format!("[Errno {code}] {said}: '{}'", path.display()),
        None => format!("{said}: '{}'", path.display()),
    }
}

/// A file's bytes.
pub fn read_bytes(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|error| io_error(&error, path))
}

/// Line ends of any system, as "\n".
pub fn unix_lines(text: String) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    }
}

/// A file's text, which must be UTF-8.
pub fn read_text(path: &Path) -> Result<String> {
    let text = String::from_utf8(read_bytes(path)?)
        .map_err(|error| format!("{}: {}", path.display(), error.utf8_error()))?;
    Ok(unix_lines(text))
}

/// Writes a file anew.
pub fn write_text(path: &Path, text: &str) -> Result<()> {
    fs::write(path, text).map_err(|error| io_error(&error, path))
}

/// The lines of a text, without their ends.
pub fn lines(text: &str) -> Vec<&str> {
    let ends = [
        '\n', '\r', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
    ];
    let mut found: Vec<&str> = text.split(ends).collect();
    if found.last() == Some(&"") {
        found.pop();
    }
    found
}

/// A whole number of a list.
pub fn whole(text: &str) -> Result<i64> {
    text.trim()
        .parse()
        .map_err(|_| format!("invalid literal for int() with base 10: '{text}'"))
}

/// `line` as `fields` words; the last one may hold spaces.
fn split_row(line: &str, fields: usize) -> Vec<String> {
    let mut row = Vec::new();
    let mut rest = line.trim_start();
    while !rest.is_empty() && row.len() + 1 < fields {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        row.push(rest[..end].to_string());
        rest = rest[end..].trim_start();
    }
    if !rest.is_empty() {
        row.push(rest.to_string());
    }
    row
}

/// The rows of a list; none where there is no list.
pub fn read_list(path: &Path, fields: usize) -> Result<Vec<Vec<String>>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = read_text(path)?;
    let mut rows = Vec::new();
    for line in lines(&text) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let row = split_row(line, fields);
        if row.len() != fields {
            let (name, said) = (file_name(path), row.join(" "));
            return Err(format!("{name}: a line has not {fields} words: {said}"));
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Replaces the rows of a list and keeps its comments.
pub fn write_list(path: &Path, rows: &[String]) -> Result<()> {
    let old = read_text(path)?;
    let header = lines(&old).into_iter().filter(|line| line.starts_with('#'));
    let new: String = header
        .chain(rows.iter().map(String::as_str))
        .map(|line| format!("{line}\n"))
        .collect();
    write_text(path, &new)
}

/// The files of these patterns that git has or would add.
pub fn repo_files(patterns: &[&str]) -> Result<Vec<String>> {
    let root = root();
    let listed = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ])
        .args(patterns)
        .current_dir(&root)
        .output()
        .map_err(|error| io_error(&error, Path::new("git")))?;
    if !listed.status.success() {
        let said = String::from_utf8_lossy(&listed.stderr);
        return Err(format!("git ls-files failed: {}", said.trim()));
    }
    Ok(String::from_utf8_lossy(&listed.stdout)
        .split('\0')
        .filter(|name| !name.is_empty() && root.join(name).is_file())
        .map(str::to_string)
        .collect())
}

/// Whether a file says at its top that a program made it.
pub fn is_made(source: &str) -> bool {
    const HEAD_LINES: usize = 3;
    source
        .split('\n')
        .take(HEAD_LINES)
        .any(|line| line.starts_with("//") && line.to_lowercase().contains("do not edit"))
}

#[cfg(test)]
#[path = "repo_tests.rs"]
mod tests;
