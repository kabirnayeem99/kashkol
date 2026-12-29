//! Saved layouts: the cache of laid-out books, which spares laying one out again.

use crate::engine::{self, c_path, failed, lock, Engine};
use crate::page_style::{self, WHITE};
use crate::{Document, Error, PageStyle, Result};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

/// Turns the cache on as set up, or off
pub(crate) fn use_cache(engine: &Engine, on: bool) {
    let cache = engine.cache.as_ref().filter(|_| on);
    let (name, size) = cache.map_or((std::ptr::null(), 0), |(f, s)| (f.as_ptr(), *s));
    // SAFETY: the lock is held, and the string lives until the call returns
    unsafe { engine::kk_cache(name, size) };
}

/// Lays out a whole book and saves the layout, for a second process to run
/// while this one shows a section: it takes all the memory and time of an
/// opening. Set that process up with an empty folder of its own as the cache,
/// and give the folder to `adopt` once the process has ended well. To cancel,
/// kill the process
pub fn lay_out(path: &Path, style: &PageStyle, language: &str, dom: Option<u32>) -> Result<()> {
    let folder = lock().cache.as_ref().map(|(f, _)| f.clone());
    let folder = folder.ok_or(Error::NotSetUp)?;
    let folder = PathBuf::from(folder.to_string_lossy().into_owned());
    let doc = Document::open(path, style, language, dom)?;
    // SAFETY: run holds the lock, and raw is a live document
    let saved = doc.run(|raw, _| unsafe { engine::kk_save(raw) } != 0)?;
    drop(doc);
    // A tiny book, which is not saved, or a full disk
    if !saved || saved_layout(&folder).is_none() {
        return Err(Error::Engine);
    }
    note_layout(&folder, path, style);
    Ok(())
}

/// Whether the cache holds a layout of this file in this style, so that opening
/// it is quick. To be wrong only costs time: the engine checks what it loads
pub fn has_layout(path: &Path, style: &PageStyle) -> bool {
    let engine = lock();
    let Some((folder, _)) = &engine.cache else {
        return false;
    };
    let folder = PathBuf::from(folder.to_string_lossy().into_owned());
    match (note_name(path), note(path, style)) {
        (Some(name), Some(note)) => {
            std::fs::read(folder.join(name)).is_ok_and(|n| n == note.as_bytes())
        }
        _ => false,
    }
}

/// The note's file, one for each path
fn note_name(book: &Path) -> Option<String> {
    let mut hasher = DefaultHasher::new();
    book.hash(&mut hasher);
    Some(format!("{:016x}.layout", hasher.finish()))
}

/// What the note says: the file as it is now, and what of the style the layout
/// depends on
fn note(book: &Path, style: &PageStyle) -> Option<String> {
    let file = std::fs::metadata(book).ok()?;
    let changed = file.modified().ok()?.duration_since(std::time::UNIX_EPOCH);
    let mut style = style.clone();
    (style.paper, style.ink, style.dither) = (WHITE, 0, false);
    // How the letters' edges are drawn, which breaks no line differently
    (style.gamma, style.hinting) = (page_style::PLAIN_GAMMA, page_style::LIGHT_HINTING);
    // The note has always called this `Look`: a saved one must still match
    let style = format!("{style:?}").replacen("PageStyle", "Look", 1);
    Some(format!("{} {:?} {style}", file.len(), changed.ok()?))
}

pub(crate) fn note_layout(folder: &Path, book: &Path, style: &PageStyle) {
    if let (Some(name), Some(note)) = (note_name(book), note(book, style)) {
        let _ = std::fs::write(folder.join(name), note);
    }
}

/// Moves the layout that `lay_out` saved in another process into this process's
/// cache, so that opening the book takes it from there. False if there is none
pub fn adopt(folder: &Path, book: &Path) -> bool {
    let engine = lock();
    let Some(saved) = saved_layout(folder) else {
        return false;
    };
    if engine.cache.is_none() {
        return false;
    }
    // SAFETY: the lock is held, and the strings live until the call returns
    let taken = unsafe { engine::kk_adopt(c_path(&saved).as_ptr(), c_path(book).as_ptr()) != 0 };
    let taken = !failed() && taken;
    if taken {
        let _ = std::fs::remove_file(saved);
        // The note of what was laid out comes with it
        if let (Some((cache, _)), Some(name)) = (&engine.cache, note_name(book)) {
            let cache = PathBuf::from(cache.to_string_lossy().into_owned());
            let _ = std::fs::copy(folder.join(&name), cache.join(name));
        }
    }
    taken
}

fn saved_layout(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|f| f.path())
        .find(|p| p.extension().is_some_and(|e| e == "cr3"))
}

/// The names of the saved layouts
pub(crate) fn cache_files(engine: &Engine) -> Vec<PathBuf> {
    let Some((folder, _)) = &engine.cache else {
        return Vec::new();
    };
    let folder = PathBuf::from(folder.to_string_lossy().into_owned());
    let Ok(files) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    files
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "cr3"))
        .collect()
}

/// Removes the cache's files, which only the engine writes
pub(crate) fn drop_cache_files(engine: &Engine) {
    let Some((folder, _)) = &engine.cache else {
        return;
    };
    let folder = PathBuf::from(folder.to_string_lossy().into_owned());
    let Ok(files) = std::fs::read_dir(folder) else {
        return;
    };
    for file in files.flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".cr3") || name.ends_with(".layout") || name == "cr3cache.inx" {
            let _ = std::fs::remove_file(file.path());
        }
    }
}
