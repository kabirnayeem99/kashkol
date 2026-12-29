//! An open book's document: opening it, running the engine on it, and closing it.

use crate::engine::{self, c, c_path, failed, lock, take, KkDoc};
use crate::layout::{cache_files, drop_cache_files, note_layout, use_cache};
use crate::opening::{set_picture_page, Source};
use crate::{latest_dom_version, Error, Opening, PageStyle, Result};
use std::cell::{RefCell, RefMut};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

const EPUB_CSS: &str = concat!(
    include_str!(concat!(env!("OUT_DIR"), "/vendor/crengine/data/html5.css")),
    "\n",
    include_str!(concat!(env!("OUT_DIR"), "/vendor/crengine/data/epub.css"))
);
const FB2_CSS: &str = include_str!(concat!(env!("OUT_DIR"), "/vendor/crengine/data/fb2.css"));

pub(crate) struct State {
    /// Null if the engine failed and the book could not be opened again
    pub(crate) raw: *mut KkDoc,
    pub(crate) style: PageStyle,
    /// The book is unreadable without its own fonts, so they are used
    pub(crate) forced: bool,
}

/// An open book. Pages are counted from 0, points are pixels from the top left
/// of the page.
///
/// There is no current page: every call names the page it means, so drawing the
/// next page in advance changes nothing that another call returns or that is
/// saved. The place a reader is at is the program's to keep, with `place`.
///
/// A document belongs to one thread at a time. It can be moved to another, but
/// not shared:
///
/// ```compile_fail
/// fn shared<T: Sync>() {}
/// shared::<kashkol_engine::Document>();
/// ```
pub struct Document {
    pub(crate) state: RefCell<State>,
    pub(crate) source: Source,
    /// The number of the only section there is, and of how many
    pub(crate) section: Option<(usize, usize)>,
}

// SAFETY: every use of the pointer is under the engine's lock, so the document
// may move to another thread. The RefCell keeps it from being shared
unsafe impl Send for Document {}

impl Document {
    pub fn open(
        path: &Path,
        style: &PageStyle,
        language: &str,
        dom_version: Option<u32>,
    ) -> Result<Document> {
        Document::start(path, style, language, dom_version, None, None)
    }

    /// As `open`, followed and stopped through `opening`
    pub fn open_watched(
        path: &Path,
        style: &PageStyle,
        language: &str,
        dom_version: Option<u32>,
        opening: &Opening,
    ) -> Result<Document> {
        Document::start(path, style, language, dom_version, Some(opening), None)
    }

    pub(crate) fn start(
        path: &Path,
        style: &PageStyle,
        language: &str,
        dom_version: Option<u32>,
        watch: Option<&Opening>,
        section: Option<(usize, Vec<u8>)>,
    ) -> Result<Document> {
        let mut engine = lock();
        if !engine.ready {
            return Err(Error::NotSetUp);
        }
        // An empty file would be shown as an empty book
        if !std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Err(Error::CannotOpen);
        }
        let is_fb2 = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("fb2"));
        let source = Source {
            path: c_path(path),
            css: if is_fb2 { FB2_CSS } else { EPUB_CSS },
            language: c(language),
            dom_version: dom_version.unwrap_or_else(latest_dom_version),
            memory: section.map(|(_, bytes)| bytes),
        };
        let before = watch.map(|_| cache_files(&engine));
        let raw = source.open_safely(&engine, style, watch);
        // Whatever a stopped opening began to save
        if let (Some(before), Err(Error::Cancelled)) = (&before, &raw) {
            for file in cache_files(&engine) {
                if !before.contains(&file) {
                    let _ = std::fs::remove_file(file);
                }
            }
        }
        let mut raw = raw?;
        let mut style = style.clone();
        let mut forced = false;
        if !style.book_fonts {
            // SAFETY: the lock is held and raw is a live document
            forced = unsafe { engine::kk_needs_book_fonts(raw) } != 0;
            if forced && !failed() {
                // SAFETY: as above, and raw is not used again
                unsafe { engine::kk_close(raw) };
                style.book_fonts = true;
                raw = source.open_safely(&engine, &style, watch)?;
            }
        }
        // An opening with the whole book laid out is saved as it is closed
        if source.memory.is_none() {
            if let Some((folder, _)) = &engine.cache {
                note_layout(Path::new(&*folder.to_string_lossy()), path, &style);
            }
        }
        engine.open += 1;
        Ok(Document {
            state: RefCell::new(State { raw, style, forced }),
            source,
            section: None,
        })
    }

    pub(crate) fn state(&self) -> RefMut<'_, State> {
        self.state.borrow_mut()
    }

    /// Runs one call of the engine. If it fails, which a damaged or full cache
    /// can cause, the book is opened again without the cache and the call is
    /// repeated. The failed document is never touched again
    pub(crate) fn run<T>(&self, mut f: impl FnMut(*mut KkDoc, &PageStyle) -> T) -> Result<T> {
        let engine = lock();
        let mut state = self.state();
        for attempt in 0..2 {
            if state.raw.is_null() {
                break;
            }
            set_picture_page(&state.style);
            let ans = f(state.raw, &state.style);
            if !failed() {
                return Ok(ans);
            }
            state.raw = std::ptr::null_mut();
            if attempt == 0 && engine.cache.is_some() && self.source.memory.is_none() {
                use_cache(&engine, false);
                drop_cache_files(&engine);
                state.raw = self
                    .source
                    .open(&engine, &state.style, None)
                    .unwrap_or(std::ptr::null_mut());
            }
        }
        Err(Error::Engine)
    }

    /// As run, with the page shown first
    pub(crate) fn at<T>(
        &self,
        page: u32,
        mut f: impl FnMut(*mut KkDoc, &PageStyle) -> T,
    ) -> Result<T> {
        self.run(|raw, style| {
            // SAFETY: run holds the lock and raw is a live document
            unsafe {
                let last = engine::kk_page_count(raw).max(1) - 1;
                let page = i32::try_from(page).unwrap_or(last).min(last);
                if engine::kk_page(raw) != page {
                    engine::kk_go_to_page(raw, page);
                }
            }
            f(raw, style)
        })
    }

    pub fn dom_version(&self) -> u32 {
        self.source.dom_version
    }

    pub fn language(&self) -> String {
        let name = c("doc.language");
        // SAFETY: see set_style in relayout.rs
        self.run(|raw, _| take(unsafe { engine::kk_property(raw, name.as_ptr()) }))
            .ok()
            .flatten()
            .unwrap_or_default()
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        let mut engine = lock();
        engine.open -= 1;
        let raw = self.state().raw;
        // What is saved now is in the style it has now
        if !raw.is_null() && self.source.memory.is_none() {
            if let Some((folder, _)) = &engine.cache {
                let book = Path::new(OsStr::from_bytes(self.source.path.as_bytes()));
                note_layout(
                    Path::new(&*folder.to_string_lossy()),
                    book,
                    &self.state().style,
                );
            }
        }
        if !raw.is_null() {
            // SAFETY: the lock is held, and raw is not used again
            unsafe { engine::kk_close(raw) };
            failed();
        }
    }
}
