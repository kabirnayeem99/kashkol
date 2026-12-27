//! Reads EPUB books with CREngine, the engine of KOReader, so that places in a
//! book mean the same on both. Pages are grey pictures, one byte for each
//! pixel. Books are only read, never changed.

mod engine;

pub use kashkol_mupdf::{cover_grey, pdf_page_grey};

use engine::{c, c_path, entries, lock, take, Engine, KkDoc, KkLook, KkRect};
use std::cell::{RefCell, RefMut};
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub const FIRST_STABLE_DOM_VERSION: u32 = 20200223;

pub const OLDEST_DOM_VERSION: u32 = 20171225;

const EPUB_CSS: &str = concat!(
    include_str!(concat!(env!("OUT_DIR"), "/vendor/crengine/data/html5.css")),
    "\n",
    include_str!(concat!(env!("OUT_DIR"), "/vendor/crengine/data/epub.css"))
);
const FB2_CSS: &str = include_str!(concat!(env!("OUT_DIR"), "/vendor/crengine/data/fb2.css"));

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the reader was not set up")]
    NotSetUp,
    #[error("none of the fonts can be used")]
    NoFonts,
    #[error("the font cannot be read")]
    BadFont,
    #[error("the book cannot be read, it may be damaged")]
    CannotOpen,
    #[error("the book is protected by DRM")]
    Protected,
    #[error("the engine failed on this book")]
    Engine,
    #[error("the opening was cancelled")]
    Cancelled,
    #[error("the buffer is smaller than the page")]
    Buffer,
}

pub type Result<T> = std::result::Result<T, Error>;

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

/// How pages look. Sizes are in pixels of the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub font: String,
    pub fallback_fonts: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub margin_x: u32,
    pub margin_y: u32,
    pub font_size: u32,
    /// In percent of the normal one
    pub line_spacing: u32,
    /// The space between words in percent of the font's, and how far of that
    /// it may be squeezed to fill a line. A little looser than KOReader's 95 and 75
    pub space_width: u32,
    pub min_space: u32,
    pub two_columns: bool,
    /// For sizes the book gives, 96 is one screen pixel for one CSS pixel
    pub dpi: u32,
    pub book_styles: bool,
    /// The fonts that come in the book. When off their files are not read,
    /// except in a book whose text is unreadable without them, see
    /// `Document::book_fonts_forced`. Off by default, as some Bangla books bring a font that puts vowel signs
    /// in the wrong place
    pub book_fonts: bool,
    /// CSS weight of normal text: 400, or heavier or lighter as KOReader does
    pub font_weight: u32,
    pub align: Align,
    /// English only, and only with `Setup::hyphenation_folder`
    pub hyphenation: bool,
    /// Greys, 0 is black
    pub paper: u8,
    pub ink: u8,
    /// Pictures in 16 greys with a pattern, for e-ink
    pub dither: bool,
}

/// How the text of paragraphs is set
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    /// As the book has it
    #[default]
    Book,
    /// Against the left edge, the right one in right to left text
    Left,
    Justified,
}

impl Default for Look {
    /// For a Kindle Paperwhite 4
    fn default() -> Look {
        Look {
            font: "Kashkol Serif".into(),
            // Each covers letters the other lacks
            fallback_fonts: vec!["Noto Nastaliq Urdu".into(), "Kashkol Serif".into()],
            width: 1072,
            height: 1448,
            margin_x: 70,
            margin_y: 70,
            font_size: 40,
            line_spacing: 100,
            space_width: 100,
            min_space: 80,
            two_columns: false,
            dpi: 96,
            book_styles: true,
            book_fonts: false,
            font_weight: 400,
            align: Align::Book,
            hyphenation: true,
            paper: 255,
            ink: 0,
            dither: false,
        }
    }
}

impl Look {
    fn size(&self) -> (u32, u32) {
        (self.width.clamp(100, 4_000), self.height.clamp(100, 4_000))
    }

    fn with<T>(&self, f: impl FnOnce(&KkLook) -> T) -> T {
        let int = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
        let (font, fallback) = (c(&self.font), c(&self.fallback_fonts.join("|")));
        let dark = self.paper < 128;
        let color = |grey: u8| u32::from(if dark { !grey } else { grey }) * 0x01_0101;
        f(&KkLook {
            font: font.as_ptr(),
            fallback_fonts: fallback.as_ptr(),
            width: int(self.size().0),
            height: int(self.size().1),
            margin_x: int(self.margin_x.min(self.width / 3)),
            margin_y: int(self.margin_y.min(self.height / 3)),
            font_size: int(self.font_size),
            line_spacing: int(self.line_spacing.clamp(50, 300)),
            space_width: int(self.space_width.clamp(10, 500)),
            min_space: int(self.min_space.clamp(25, 100)),
            columns: if self.two_columns { 2 } else { 1 },
            dpi: int(self.dpi.clamp(48, 600)),
            book_styles: self.book_styles.into(),
            book_fonts: self.book_fonts.into(),
            font_weight: int(self.font_weight.clamp(100, 900)),
            align: self.align as i32,
            hyphenation: self.hyphenation.into(),
            paper: color(self.paper),
            ink: color(self.ink),
            invert: dark.into(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    pub depth: u32,
    pub page: u32,
    pub title: String,
    pub place: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub start: String,
    pub end: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub page: u32,
    pub start: String,
    pub end: String,
    pub before: String,
    pub text: String,
    pub after: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A page in grey, rows from the top
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

fn folder(path: &Path) -> CString {
    c(&format!("{}/", path.display()))
}

/// Turns the cache on as set up, or off
fn use_cache(engine: &Engine, on: bool) {
    let cache = engine.cache.as_ref().filter(|_| on);
    let (name, size) = cache.map_or((std::ptr::null(), 0), |(f, s)| (f.as_ptr(), *s));
    // SAFETY: the lock is held, and the string lives until the call returns
    unsafe { engine::kk_cache(name, size) };
}

fn failed() -> bool {
    // SAFETY: only called under the lock
    unsafe { engine::kk_take_failure() != 0 }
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
    // SAFETY: the lock is held, the decoder is static, and the strings live
    // until the calls return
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
/// fallback fonts of the look from the start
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

fn set_picture_page(look: &Look) {
    let (width, height) = look.size();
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
/// of a chapter while reading and between blocks of text in layout. It cannot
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
        let stage = match now / 1000 {
            0 => Stage::Waiting,
            1 => Stage::Reading,
            2 => Stage::Layout,
            _ => Stage::Saving,
        };
        (stage, (now % 1000) as u8)
    }

    /// The opening ends with `Error::Cancelled` and leaves no saved layout
    pub fn cancel(&self) {
        self.0.cancel.store(1, Ordering::Relaxed);
    }
}

/// The names of the saved layouts
fn cache_files(engine: &Engine) -> Vec<PathBuf> {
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

/// What is needed to open the book again
struct Source {
    path: CString,
    css: &'static str,
    language: CString,
    dom_version: u32,
}

impl Source {
    fn open(&self, look: &Look, watch: Option<&Opening>) -> Result<*mut KkDoc> {
        let watch = watch.map_or(std::ptr::null(), |w| Arc::as_ptr(&w.0));
        let css = c(self.css);
        let mut error = 0;
        // SAFETY: the caller holds the lock, and the strings and error live
        // until the call returns
        set_picture_page(look);
        let raw = look.with(|look| unsafe {
            engine::kk_open(
                self.path.as_ptr(),
                css.as_ptr(),
                self.dom_version as i32,
                self.language.as_ptr(),
                look,
                &mut error,
                watch,
            )
        });
        failed();
        match error {
            0 if !raw.is_null() => Ok(raw),
            2 => Err(Error::Protected),
            3 => Err(Error::Engine),
            4 => Err(Error::Cancelled),
            _ => Err(Error::CannotOpen),
        }
    }

    /// Opens with the cache, and without it if the engine fails with it
    fn open_safely(
        &self,
        engine: &Engine,
        look: &Look,
        watch: Option<&Opening>,
    ) -> Result<*mut KkDoc> {
        match self.open(look, watch) {
            Err(Error::Engine) if engine.cache.is_some() => {
                use_cache(engine, false);
                let ans = self.open(look, watch);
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

/// Removes the cache's files, which only the engine writes
fn drop_cache_files(engine: &Engine) {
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
        if name.ends_with(".cr3") || name == "cr3cache.inx" {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

struct State {
    /// Null if the engine failed and the book could not be opened again
    raw: *mut KkDoc,
    look: Look,
    /// The book is unreadable without its own fonts, so they are used
    forced: bool,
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
    state: RefCell<State>,
    source: Source,
}

// SAFETY: every use of the pointer is under the engine's lock, so the document
// may move to another thread. The RefCell keeps it from being shared
unsafe impl Send for Document {}

impl Document {
    pub fn open(
        path: &Path,
        look: &Look,
        language: &str,
        dom_version: Option<u32>,
    ) -> Result<Document> {
        Document::start(path, look, language, dom_version, None)
    }

    /// As `open`, followed and stopped through `opening`
    pub fn open_watched(
        path: &Path,
        look: &Look,
        language: &str,
        dom_version: Option<u32>,
        opening: &Opening,
    ) -> Result<Document> {
        Document::start(path, look, language, dom_version, Some(opening))
    }

    fn start(
        path: &Path,
        look: &Look,
        language: &str,
        dom_version: Option<u32>,
        watch: Option<&Opening>,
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
        };
        let before = watch.map(|_| cache_files(&engine));
        let raw = source.open_safely(&engine, look, watch);
        // Whatever a stopped opening began to save
        if let (Some(before), Err(Error::Cancelled)) = (&before, &raw) {
            for file in cache_files(&engine) {
                if !before.contains(&file) {
                    let _ = std::fs::remove_file(file);
                }
            }
        }
        let mut raw = raw?;
        let mut look = look.clone();
        let mut forced = false;
        if !look.book_fonts {
            // SAFETY: the lock is held and raw is a live document
            forced = unsafe { engine::kk_needs_book_fonts(raw) } != 0;
            if forced && !failed() {
                // SAFETY: as above, and raw is not used again
                unsafe { engine::kk_close(raw) };
                look.book_fonts = true;
                raw = source.open_safely(&engine, &look, watch)?;
            }
        }
        engine.open += 1;
        Ok(Document {
            state: RefCell::new(State { raw, look, forced }),
            source,
        })
    }

    fn state(&self) -> RefMut<'_, State> {
        self.state.borrow_mut()
    }

    /// Runs one call of the engine. If it fails, which a damaged or full cache
    /// can cause, the book is opened again without the cache and the call is
    /// repeated. The failed document is never touched again
    fn run<T>(&self, mut f: impl FnMut(*mut KkDoc, &Look) -> T) -> Result<T> {
        let engine = lock();
        let mut state = self.state();
        for attempt in 0..2 {
            if state.raw.is_null() {
                break;
            }
            set_picture_page(&state.look);
            let ans = f(state.raw, &state.look);
            if !failed() {
                return Ok(ans);
            }
            state.raw = std::ptr::null_mut();
            if attempt == 0 && engine.cache.is_some() {
                use_cache(&engine, false);
                drop_cache_files(&engine);
                state.raw = self
                    .source
                    .open(&state.look, None)
                    .unwrap_or(std::ptr::null_mut());
            }
        }
        Err(Error::Engine)
    }

    /// As run, with the page shown first
    fn at<T>(&self, page: u32, mut f: impl FnMut(*mut KkDoc, &Look) -> T) -> Result<T> {
        self.run(|raw, look| {
            // SAFETY: run holds the lock and raw is a live document
            unsafe {
                let last = engine::kk_page_count(raw).max(1) - 1;
                let page = i32::try_from(page).unwrap_or(last).min(last);
                if engine::kk_page(raw) != page {
                    engine::kk_go_to_page(raw, page);
                }
            }
            f(raw, look)
        })
    }

    pub fn dom_version(&self) -> u32 {
        self.source.dom_version
    }

    /// Lays the book out again if the look changed. Page numbers change then:
    /// take `place` before, and find the page with `page_of_place` after
    pub fn set_look(&self, look: &Look) -> Result<()> {
        let mut look = look.clone();
        // Turning the book's fonts off: it may need them to be read
        if !look.book_fonts && !self.state().forced {
            // SAFETY: run holds the lock, and raw is a live document
            let needed = self.run(|raw, _| unsafe { engine::kk_needs_book_fonts(raw) } != 0)?;
            self.state().forced = needed;
        }
        let (had_fonts, raw) = {
            let state = self.state();
            look.book_fonts |= state.forced;
            (state.look.book_fonts, state.raw)
        };
        // The book's fonts are read as it is opened, so it is opened again
        if look.book_fonts != had_fonts && !raw.is_null() {
            let engine = lock();
            let mut state = self.state();
            // SAFETY: the lock is held, and the pointer is replaced at once
            unsafe { engine::kk_close(state.raw) };
            state.raw = std::ptr::null_mut();
            failed();
            state.raw = self.source.open_safely(&engine, &look, None)?;
            state.look = look;
            return Ok(());
        }
        // SAFETY (here and in the calls below): run holds the lock, raw is a
        // live document, and the strings live until the call returns
        self.run(|raw, _| look.with(|look| unsafe { engine::kk_set_look(raw, look) }))?;
        self.state().look = look;
        Ok(())
    }

    /// Whether the book's own fonts are used although the look turns them off,
    /// because its text is in a legacy Bangla encoding (Bijoy, SutonnyMJ) that
    /// no other font can read. For the program to say so
    pub fn book_fonts_forced(&self) -> bool {
        self.state().forced
    }

    /// Takes a new look and lays out each chapter only when it is drawn, so that
    /// the current page is there at once. False if this book cannot do that (it
    /// has one chapter or no layout cache, or `book_fonts` changes) and nothing
    /// was done: use `set_look`.
    ///
    /// While `is_partial`, page numbers, `page_count`, `contents` and `search`
    /// are not to be trusted: draw with `draw_place` and `turn`. `set_look`, or
    /// opening the book again, lays out all of it. Footnotes that the whole
    /// layout puts at the foot of a page may be missing until then.
    pub fn set_look_quick(&self, look: &Look) -> Result<bool> {
        let mut look = look.clone();
        {
            let state = self.state();
            look.book_fonts |= state.forced;
            if look.book_fonts != state.look.book_fonts {
                return Ok(false);
            }
        }
        // SAFETY: see set_look
        let done =
            self.run(|raw, _| look.with(|look| unsafe { engine::kk_set_look_quick(raw, look) }))?;
        if done != 0 {
            self.state().look = look;
        }
        Ok(done != 0)
    }

    pub fn is_partial(&self) -> bool {
        // SAFETY: see set_look
        self.run(|raw, _| unsafe { engine::kk_is_partial(raw) } != 0)
            .unwrap_or(false)
    }

    /// Draws the page that holds a place, and returns its number
    pub fn draw_place(&self, place: &str, buffer: &mut [u8]) -> Result<u32> {
        let pixels = self.pixels(buffer)?;
        let place = c(place);
        // SAFETY: see set_look, and pixels has width * height bytes
        let page = self.run(|raw, look| unsafe {
            engine::kk_draw_place(raw, place.as_ptr(), pixels, look.dither.into())
        })?;
        u32::try_from(page).map_err(|_| Error::CannotOpen)
    }

    /// Draws the page after or before the one that holds a place, and returns
    /// where the drawn page starts. None at the first or last page of the book,
    /// and then the buffer is not to be shown. Changes nothing that is saved, so
    /// it also serves to draw the next page in advance
    pub fn turn(&self, place: &str, forward: bool, buffer: &mut [u8]) -> Result<Option<String>> {
        let pixels = self.pixels(buffer)?;
        let place = c(place);
        // SAFETY: see draw_place
        self.run(|raw, look| {
            take(unsafe {
                engine::kk_turn(
                    raw,
                    place.as_ptr(),
                    forward.into(),
                    pixels,
                    look.dither.into(),
                )
            })
        })
    }

    /// The start of a buffer that holds a page
    fn pixels(&self, buffer: &mut [u8]) -> Result<*mut u8> {
        let (width, height) = self.state().look.size();
        let length = width as usize * height as usize;
        Ok(buffer.get_mut(..length).ok_or(Error::Buffer)?.as_mut_ptr())
    }

    pub fn page_count(&self) -> Result<u32> {
        // SAFETY: see set_look
        self.run(|raw, _| unsafe { engine::kk_page_count(raw) }.max(1) as u32)
    }

    /// Draws a page into the caller's buffer, one byte of grey for each pixel,
    /// width * height of the look in all. No page buffer is allocated
    pub fn draw_into(&self, page: u32, buffer: &mut [u8]) -> Result<()> {
        let (width, height) = self.state().look.size();
        let length = width as usize * height as usize;
        let buffer = buffer.get_mut(..length).ok_or(Error::Buffer)?;
        let pixels = buffer.as_mut_ptr();
        self.at(page, |raw, look| {
            // The look may have changed in another thread since the size was read
            if look.size() == (width, height) {
                // SAFETY: see set_look, and pixels has width * height bytes
                unsafe { engine::kk_draw(raw, pixels, look.dither.into()) };
                true
            } else {
                false
            }
        })
        .and_then(|drawn| drawn.then_some(()).ok_or(Error::Buffer))
    }

    pub fn draw(&self, page: u32) -> Result<Picture> {
        let (width, height) = self.state().look.size();
        let mut pixels = vec![255; width as usize * height as usize];
        self.draw_into(page, &mut pixels)?;
        Ok(Picture {
            width,
            height,
            pixels,
        })
    }

    /// Where a page starts, as KOReader's xpointer
    pub fn place(&self, page: u32) -> Result<String> {
        // SAFETY: see set_look
        self.at(page, |raw, _| {
            take(unsafe { engine::kk_place(raw) }).unwrap_or_default()
        })
    }

    pub fn page_of_place(&self, place: &str) -> Option<u32> {
        let place = c(place);
        // SAFETY: see set_look
        let page = self.run(|raw, _| unsafe { engine::kk_page_of_place(raw, place.as_ptr()) });
        u32::try_from(page.ok()?).ok()
    }

    pub fn language(&self) -> String {
        let name = c("doc.language");
        // SAFETY: see set_look
        self.run(|raw, _| take(unsafe { engine::kk_property(raw, name.as_ptr()) }))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn contents(&self) -> Result<Vec<Chapter>> {
        // SAFETY: see set_look
        let list = self.run(|raw, _| take(unsafe { engine::kk_contents(raw) }))?;
        Ok(entries(&list.unwrap_or_default())
            .into_iter()
            .map(|[depth, page, title, place]| Chapter {
                depth: depth.parse().unwrap_or(1),
                page: page.parse().unwrap_or(0),
                title: title.trim().to_owned(),
                place: place.to_owned(),
            })
            .collect())
    }

    pub fn page_text(&self, page: u32) -> Result<String> {
        // SAFETY: see set_look
        self.at(page, |raw, _| {
            take(unsafe { engine::kk_page_text(raw) }).unwrap_or_default()
        })
    }

    pub fn select(
        &self,
        page: u32,
        from: (i32, i32),
        to: (i32, i32),
        whole_words: bool,
    ) -> Option<Selection> {
        // SAFETY: see set_look
        let found = self
            .at(page, |raw, _| {
                take(unsafe {
                    engine::kk_select(raw, from.0, from.1, to.0, to.1, whole_words.into())
                })
            })
            .ok()??;
        let [start, end, text] = entries(&found).pop()?;
        (!text.trim().is_empty()).then(|| Selection {
            start: start.to_owned(),
            end: end.to_owned(),
            text: text.to_owned(),
        })
    }

    /// The word at a point of a page
    pub fn text_at(&self, page: u32, x: i32, y: i32) -> Option<Selection> {
        self.select(page, (x, y), (x, y), true)
    }

    pub fn text(&self, start: &str, end: &str) -> Option<String> {
        let (start, end) = (c(start), c(end));
        // SAFETY: see set_look
        self.run(|raw, _| take(unsafe { engine::kk_text(raw, start.as_ptr(), end.as_ptr()) }))
            .ok()?
    }

    pub fn boxes(&self, page: u32, start: &str, end: &str) -> Vec<Rect> {
        let (start, end) = (c(start), c(end));
        let mut boxes = [KkRect::default(); 200];
        // SAFETY: see set_look, and no more than boxes.len() are written
        let count = self.at(page, |raw, _| unsafe {
            engine::kk_boxes(
                raw,
                start.as_ptr(),
                end.as_ptr(),
                boxes.as_mut_ptr(),
                boxes.len() as i32,
            )
        });
        boxes
            .iter()
            .take(count.unwrap_or(0).max(0) as usize)
            .map(|b| Rect {
                x: b.left,
                y: b.top,
                width: b.right - b.left,
                height: b.bottom - b.top,
            })
            .collect()
    }

    pub fn link_at(&self, page: u32, x: i32, y: i32) -> Option<String> {
        // SAFETY: see set_look
        self.at(page, |raw, _| {
            take(unsafe { engine::kk_link_at(raw, x, y) })
        })
        .ok()?
    }

    pub fn page_of_link(&self, link: &str) -> Option<u32> {
        if !link.starts_with('#') {
            return None;
        }
        let link = c(link);
        // SAFETY: see set_look
        let page = self.run(|raw, _| unsafe { engine::kk_page_of_link(raw, link.as_ptr()) });
        u32::try_from(page.ok()?).ok()
    }

    pub fn search(&self, text: &str, max: u32) -> Vec<Match> {
        let text = c(text);
        // SAFETY: see set_look
        let list = self
            .run(|raw, _| take(unsafe { engine::kk_search(raw, text.as_ptr(), max as i32) }))
            .ok()
            .flatten()
            .unwrap_or_default();
        entries(&list)
            .into_iter()
            .map(|[page, start, end, before, text, after]| Match {
                page: page.parse().unwrap_or(0),
                start: start.to_owned(),
                end: end.to_owned(),
                before: before.to_owned(),
                text: text.to_owned(),
                after: after.to_owned(),
            })
            .collect()
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        let mut engine = lock();
        engine.open -= 1;
        let raw = self.state().raw;
        if !raw.is_null() {
            // SAFETY: the lock is held, and raw is not used again
            unsafe { engine::kk_close(raw) };
            failed();
        }
    }
}
