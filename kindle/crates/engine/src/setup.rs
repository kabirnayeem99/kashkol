//! The engine as a whole: what it is started with, its fonts, and its end.

use crate::engine::{self, c, c_path, entries, failed, lock, take};
use crate::layout::use_cache;
use crate::{Error, Result};
use std::ffi::CString;
use std::path::{Path, PathBuf};

/// What the engine is started with
#[derive(Debug, Clone, Default)]
pub struct Setup {
    pub fonts: Vec<PathBuf>,
    /// Where laid out books are kept, and how many bytes at most
    pub cache: Option<(PathBuf, u32)>,
    pub hyphenation_folder: Option<PathBuf>,
    /// Scales the buffers for the structure of a book, 0 for the normal size
    pub memory_factor: f32,
}

fn folder(path: &Path) -> CString {
    c(&format!("{}/", path.display()))
}

/// Once, before any book is opened
pub fn set_up(setup: &Setup) -> Result<()> {
    let mut engine = lock();
    if engine.ready {
        return Ok(());
    }
    if !setup.fonts.iter().any(|f| f.is_file()) {
        return Err(Error::NoFonts);
    }
    let patterns = setup.hyphenation_folder.as_deref().map(folder);
    let factor = if setup.memory_factor > 0.0 {
        setup.memory_factor
    } else {
        1.0
    };
    // SAFETY: the lock is held, the decoder is static, and the strings live until the calls return
    let fonts = unsafe {
        engine::kk_set_image_decoder(&engine::DECODER);
        engine::kk_init(
            patterns.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            factor,
        );
        let fonts = setup
            .fonts
            .iter()
            .filter(|f| engine::kk_add_font(c_path(f).as_ptr()) != 0)
            .count();
        engine::kk_fonts_ready();
        fonts
    };
    if failed() {
        return Err(Error::Engine);
    }
    if fonts == 0 {
        return Err(Error::NoFonts);
    }
    engine.cache = setup.cache.as_ref().and_then(|(path, size)| {
        std::fs::create_dir_all(path).ok()?;
        Some((folder(path), *size))
    });
    use_cache(&engine, true);
    failed();
    engine.ready = true;
    Ok(())
}

/// Adds a font after the start (TTF, OTF or TTC), such as one for a script a book turns out to
/// need. Books that are open are laid out again when next used, so their page
/// numbers can change: keep the place with `place`. Name the font among the
/// fallback fonts of the style from the start
pub fn add_font(path: &Path) -> Result<()> {
    let engine = lock();
    if !engine.ready {
        return Err(Error::NotSetUp);
    }
    let path = c_path(path);
    // SAFETY: the lock is held, and the string lives until the call returns
    let added = unsafe { engine::kk_add_font_later(path.as_ptr()) };
    if failed() || added == 0 {
        return Err(Error::BadFont);
    }
    Ok(())
}

/// Ends the process at once, for the end of a program that has written all it
/// has to. A book may still be opening on another thread, and an ordinary end
/// would destroy the engine's global objects under it.
pub fn end_process(status: u8) -> ! {
    unsafe extern "C" {
        fn _exit(status: std::ffi::c_int) -> !;
    }
    // SAFETY: _exit can be called at any time, and runs no destructors
    unsafe { _exit(status.into()) }
}

/// Empties what the engine keeps for all books: drawn glyphs and unused font
/// sizes. Call it after the last document was dropped, false if one is open.
/// The fonts stay registered
pub fn release_caches() -> bool {
    let engine = lock();
    if !engine.ready || engine.open > 0 {
        return false;
    }
    // SAFETY: the lock is held, and no document is open
    unsafe { engine::kk_release_caches() };
    !failed()
}

pub fn font_names() -> Vec<String> {
    let engine = lock();
    if !engine.ready {
        return Vec::new();
    }
    // SAFETY: the lock is held
    let names = take(unsafe { engine::kk_font_names() }).unwrap_or_default();
    failed();
    entries::<1>(&names)
        .into_iter()
        .map(|[n]| n.to_owned())
        .collect()
}

pub fn latest_dom_version() -> u32 {
    // SAFETY: returns a constant
    unsafe { engine::kk_latest_dom_version() as u32 }
}
