//! Finds the `.ifo` files below the data folder, in folder order.

use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::Host;

const MAX_DEPTH: usize = 16;
const MAX_FOUND: usize = 256;

pub fn ifo_files(data_folder: &Path, host: &dyn Host) -> Vec<PathBuf> {
    let mut found = Vec::new();
    // Directories being walked, to notice symlinks that lead back up.
    let mut ancestors = Vec::new();
    walk(data_folder, &mut ancestors, &mut found, host);
    found
}

fn walk(dir: &Path, ancestors: &mut Vec<(u64, u64)>, found: &mut Vec<PathBuf>, host: &dyn Host) {
    let Ok(metadata) = fs::metadata(dir) else {
        return;
    };
    let identity = (metadata.dev(), metadata.ino());
    if ancestors.len() >= MAX_DEPTH || ancestors.contains(&identity) {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            host.warn(format_args!("{}: {error}", dir.display()));
            return;
        }
    };
    ancestors.push(identity);
    // A dictionary's `res` folder holds only its pictures and sounds, often
    // thousands of them: look inside only where there is no dictionary.
    let mut resources = None;
    let mut has_dictionary = false;
    for entry in entries {
        let Ok(entry) = entry else {
            break;
        };
        let name = entry.file_name();
        // Hidden entries include the `._name` files macOS leaves behind.
        if name.as_bytes().starts_with(b".") {
            continue;
        }
        let path = entry.path();
        let is_dir = match entry.file_type() {
            Ok(kind) if !kind.is_symlink() => kind.is_dir(),
            _ => path.is_dir(),
        };
        if is_dir {
            if name == "res" {
                resources = Some(path);
            } else {
                walk(&path, ancestors, found, host);
            }
        } else if name.as_bytes().ends_with(b".ifo") {
            has_dictionary = true;
            if found.len() < MAX_FOUND {
                found.push(path);
            }
        }
    }
    if let Some(resources) = resources
        && !has_dictionary
    {
        walk(&resources, ancestors, found, host);
    }
    ancestors.pop();
}
