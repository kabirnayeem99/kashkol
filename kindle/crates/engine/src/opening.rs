//! Opening a book: what is needed to do it, and how it is followed and stopped.

use crate::engine::{self, c, failed, Engine, KkDoc};
use crate::layout::{drop_cache_files, use_cache};
use crate::{Error, PageStyle, Result};
use std::ffi::CString;
use std::sync::{atomic::Ordering, Arc};

/// Progress is the stage times this, plus the percent, as `cpp/bridge.h` says
const STAGE_STEP: u32 = 1000;
// Why a book was not opened, as `cpp/bridge.h` says; 1 is that it cannot be
const PROTECTED: i32 = 2;
const FAILED: i32 = 3;
const STOPPED: i32 = 4;

pub(crate) fn set_picture_page(style: &PageStyle) {
    let (width, height) = style.size();
    // SAFETY: stores two numbers, only called under the engine's lock
    unsafe { kashkol_mupdf::raw::kk_picture_page(width, height) };
}

/// What an opening is doing
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Waiting,
    /// Unpacking and parsing the files, or loading a saved layout
    Reading,
    Layout,
    Saving,
}

/// Follows one opening from other threads, and can stop it. Neither takes the
/// engine's lock. Clones are of the same opening; use a new one for each.
///
/// The engine looks for `cancel` whenever it reports progress: between the parts
/// of a section while reading and between blocks of text in layout. It cannot
/// stop while the list of the archive's files is read, nor inside one
/// paragraph, picture or font.
#[derive(Debug, Clone, Default)]
pub struct Opening(Arc<engine::KkWatch>);

impl Opening {
    pub fn new() -> Opening {
        Opening::default()
    }

    /// The stage and its percent, which never go backwards
    pub fn progress(&self) -> (Stage, u8) {
        let now = self.0.progress.load(Ordering::Relaxed);
        let stage = match now / STAGE_STEP {
            0 => Stage::Waiting,
            1 => Stage::Reading,
            2 => Stage::Layout,
            _ => Stage::Saving,
        };
        (stage, (now % STAGE_STEP) as u8)
    }

    /// The opening ends with `Error::Cancelled` and leaves no saved layout
    pub fn cancel(&self) {
        self.0.cancel.store(1, Ordering::Relaxed);
    }
}

/// What is needed to open the book again
pub(crate) struct Source {
    pub(crate) path: CString,
    pub(crate) css: &'static str,
    pub(crate) language: CString,
    pub(crate) dom_version: u32,
    /// The book with one section in it, instead of the file
    pub(crate) memory: Option<Vec<u8>>,
}

impl Source {
    pub(crate) fn open(
        &self,
        engine: &Engine,
        style: &PageStyle,
        watch: Option<&Opening>,
    ) -> Result<*mut KkDoc> {
        let watch = watch.map_or(std::ptr::null(), |w| Arc::as_ptr(&w.0));
        let css = c(self.css);
        let mut error = 0;
        // SAFETY: the caller holds the lock, and the strings and error live
        // until the call returns
        set_picture_page(style);
        let (data, size) = self
            .memory
            .as_ref()
            .map_or((std::ptr::null(), 0), |m| (m.as_ptr(), m.len()));
        // Nothing of one section is saved, nor taken for the whole book
        if self.memory.is_some() {
            use_cache(engine, false);
        }
        let raw = style.with(|style| unsafe {
            engine::kk_open(
                self.path.as_ptr(),
                css.as_ptr(),
                self.dom_version as i32,
                self.language.as_ptr(),
                style,
                &mut error,
                watch,
                data,
                size,
            )
        });
        failed();
        if self.memory.is_some() {
            use_cache(engine, true);
        }
        match error {
            0 if !raw.is_null() => Ok(raw),
            PROTECTED => Err(Error::Protected),
            FAILED => Err(Error::Engine),
            STOPPED => Err(Error::Cancelled),
            _ => Err(Error::CannotOpen),
        }
    }

    /// Opens with the cache, and without it if the engine fails with it
    pub(crate) fn open_safely(
        &self,
        engine: &Engine,
        style: &PageStyle,
        watch: Option<&Opening>,
    ) -> Result<*mut KkDoc> {
        match self.open(engine, style, watch) {
            Err(Error::Engine) if engine.cache.is_some() => {
                use_cache(engine, false);
                let ans = self.open(engine, style, watch);
                if ans.is_ok() {
                    // The cache was at fault, what is in it is thrown away
                    drop_cache_files(engine);
                } else {
                    use_cache(engine, true);
                }
                ans
            }
            ans => ans,
        }
    }
}
