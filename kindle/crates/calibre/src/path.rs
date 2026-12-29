//! Paths from the network: made valid on FAT and kept inside the books folder.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// As KOReader's safe file names, under what FAT allows
const MAX_NAME_BYTES: usize = 240;
const MAX_DEPTH: usize = 8;

fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn trimmed(name: &str) -> &str {
    name.trim_start_matches(' ').trim_end_matches(['.', ' '])
}

fn name(part: &str, is_file: bool) -> Option<String> {
    let mut clean: String = part
        .chars()
        .map(|c| match c {
            '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    clean = trimmed(&clean).to_owned();
    // No hidden files, and no path into the reading data
    if let Some(rest) = clean.strip_prefix('.') {
        clean = format!("_{rest}");
    }
    let (stem, extension) = match clean.rsplit_once('.') {
        Some((stem, extension)) if is_file => (stem, Some(extension)),
        _ => (clean.as_str(), None),
    };
    let suffix = extension.map(|e| format!(".{e}")).unwrap_or_default();
    let room = MAX_NAME_BYTES.checked_sub(suffix.len())?;
    let mut stem = trimmed(cut(stem, room)).to_owned();
    if !is_file && stem.to_ascii_lowercase().ends_with(".sdr") {
        stem.push('_');
    }
    (!stem.is_empty()).then(|| stem + &suffix)
}

/// The relative path to use for calibre's `lpath`. `None` for one that leaves
/// the folder or is not a book's.
pub(crate) fn safe(lpath: &str, extensions: &[String]) -> Option<String> {
    const MAX_PATH_BYTES: usize = 2048;
    if lpath.starts_with('/') || lpath.len() > MAX_PATH_BYTES {
        return None;
    }
    let parts: Vec<&str> = lpath.split('/').collect();
    if parts.len() > MAX_DEPTH || parts.iter().any(|p| matches!(*p, "" | "." | "..")) {
        return None;
    }
    let (file, folders) = parts.split_last()?;
    let mut safe = Vec::with_capacity(parts.len());
    for folder in folders {
        safe.push(name(folder, false)?);
    }
    let file = name(file, true)?;
    let (_, extension) = file.rsplit_once('.')?;
    if !extensions.iter().any(|e| e.eq_ignore_ascii_case(extension)) {
        return None;
    }
    safe.push(file);
    Some(safe.join("/"))
}

/// The file at `relative` under `root`, if no step of the way is a link and
/// none is `..`
pub(crate) fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    let mut path = root.to_owned();
    for part in relative.split('/') {
        if matches!(part, "" | "." | "..") || part.contains('\0') {
            return None;
        }
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => return None,
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    Some(path)
}

/// `name (2).epub` and so on
pub(crate) fn numbered(path: &str, number: u32) -> String {
    let (folder, file) = path
        .rsplit_once('/')
        .map_or((String::new(), path), |(a, b)| (format!("{a}/"), b));
    let (stem, extension) = file.rsplit_once('.').unwrap_or((file, ""));
    let suffix = format!(" ({number}).{extension}");
    let stem = cut(stem, MAX_NAME_BYTES.saturating_sub(suffix.len()));
    format!("{folder}{stem}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(lpath: &str) -> Option<String> {
        safe(lpath, &["epub".to_owned(), "pdf".to_owned()])
    }

    #[test]
    fn what_stays_and_what_is_refused() {
        for same in ["a.epub", "مصنف/دیوان غالب.EPUB", "গল্প/গীতাঞ্জলি - x.pdf"]
        {
            assert_eq!(check(same).as_deref(), Some(same));
        }
        assert_eq!(
            check("A: b?/ c\\d|\u{1}.epub").as_deref(),
            Some("A_ b_/c_d__.epub")
        );
        assert_eq!(check(".hidden/.x.epub").as_deref(), Some("_hidden/_x.epub"));
        assert_eq!(check("a.sdr/b.epub").as_deref(), Some("a.sdr_/b.epub"));
        for bad in [
            "",
            "/a.epub",
            "../a.epub",
            "a/../b.epub",
            "a//b.epub",
            "./a.epub",
            "a/",
            "a.exe",
            "metadata.calibre",
            "x.sdr/metadata.epub.lua",
            " . /a.epub",
            "a/b/c/d/e/f/g/h/i.epub",
        ] {
            assert_eq!(check(bad), None, "{bad}");
        }
    }

    #[test]
    fn long_names_are_cut_between_letters() {
        for letter in ["ক", "ک", "😀"] {
            let long = check(&format!(
                "{}/{}.epub",
                letter.repeat(200),
                letter.repeat(200)
            ))
            .unwrap();
            for part in long.split('/') {
                assert!(
                    part.len() <= MAX_NAME_BYTES && part.len() > 230,
                    "{}",
                    part.len()
                );
            }
            assert!(long.ends_with(".epub"));
            let second = numbered(&long, 12);
            assert!(second.ends_with(" (12).epub"));
            assert!(second.rsplit('/').next().unwrap().len() <= MAX_NAME_BYTES);
        }
    }
}
