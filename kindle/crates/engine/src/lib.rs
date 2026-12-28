//! Reads EPUB books with CREngine, the engine of KOReader, so that places in a book mean the same
//! on both. Pages are grey pictures, one byte for each pixel. Books are only read, never changed.

mod args;
mod engine;
mod section;

pub use kashkol_mupdf::{cover_grey, grey_alpha, pdf_page_grey};

use engine::{c, c_path, entries, lock, take, Engine, KkDoc, KkLook, KkRect};
use std::cell::{RefCell, RefMut};
use std::ffi::{CString, OsStr};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering, Arc};
use std::{ops::Range, os::unix::ffi::OsStrExt};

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
    #[error("this needs the whole book, which is not laid out yet")]
    NotWhole,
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
pub struct PageStyle {
    pub font: String,
    pub fallback_fonts: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub margin_x: u32,
    pub margin_y: u32,
    /// The margin under the text; `margin_y` is then only the one above it.
    pub margin_bottom: u32,
    pub font_size: u32,
    /// In percent of the normal one
    pub line_spacing: u32,
    /// The space between words in percent of the font's, and how far of that
    /// it may be squeezed to fill a line. A little looser than KOReader's 95 and 75
    pub space_width: u32,
    pub min_space: u32,
    pub two_columns: bool,
    /// KOReader's 0 (none) to 3 (HarfBuzz). Bangla and Arabic are fully shaped whatever it says
    pub kerning: u32,
    /// The index of a gamma step for the letters' edges; 15 is none
    pub gamma: u32,
    /// 0 none, 1 the font's, 2 automatic
    pub hinting: u32,
    /// Percent of letter spacing added to justify a line
    pub word_expansion: u32,
    /// For sizes the book gives, 96 is one screen pixel for one CSS pixel
    pub dpi: u32,
    pub book_styles: bool,
    /// The fonts that come in the book. When off their files are not read, except in a book whose
    /// text is unreadable without them, see `Document::book_fonts_forced`. Off by default, as some
    /// Bangla books bring a font that puts vowel signs in the wrong place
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

/// The section to open alone
#[derive(Debug, Clone, Copy)]
pub enum WhichSection<'a> {
    /// Counted from 1
    Number(usize),
    /// The one a place is in, the first for an empty place
    Place(&'a str),
}

/// What a document from `open_section` holds
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OneSection {
    /// Counted from 1, of `count`
    pub number: usize,
    pub count: usize,
    pub first_page: u32,
    pub last_page: u32,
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

impl Default for PageStyle {
    /// For a Kindle Paperwhite 4
    fn default() -> PageStyle {
        PageStyle {
            font: "Mutala".into(),
            // Each covers letters the other lacks
            fallback_fonts: vec!["Noto Nastaliq Urdu".into(), "Mutala".into()],
            width: 1072,
            height: 1448,
            margin_x: 70,
            margin_y: 70,
            margin_bottom: 70,
            font_size: 40,
            line_spacing: 100,
            space_width: 100,
            min_space: 80,
            two_columns: false,
            kerning: 3,
            gamma: 15,
            hinting: 2,
            word_expansion: 0,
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

impl PageStyle {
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
            margin_bottom: int(self.margin_bottom.min(self.height / 3)),
            font_size: int(self.font_size),
            line_spacing: int(self.line_spacing.clamp(50, 300)),
            space_width: int(self.space_width.clamp(10, 500)),
            min_space: int(self.min_space.clamp(25, 100)),
            columns: if self.two_columns { 2 } else { 1 },
            dpi: int(self.dpi.clamp(48, 600)),
            book_styles: self.book_styles.into(),
            book_fonts: self.book_fonts.into(),
            font_weight: int(self.font_weight.clamp(100, 950)),
            align: self.align as i32,
            hyphenation: self.hyphenation.into(),
            paper: color(self.paper),
            ink: color(self.ink),
            invert: dark.into(),
            kerning: int(self.kerning.min(3)),
            gamma: int(self.gamma.min(56)),
            hinting: int(self.hinting.min(2)),
            word_expansion: int(self.word_expansion.min(20)),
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

/// The number of the section a place or a link in the book is in, from 1.
pub fn section_of(place: &str) -> Option<usize> {
    match place.strip_prefix("#_doc_fragment_") {
        Some(rest) => {
            let end = rest.find(|c: char| !c.is_ascii_digit());
            let number: usize = rest[..end.unwrap_or(rest.len())].parse().ok()?;
            Some(number + 1)
        }
        None => section::of_place(place),
    }
}

/// A link on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Starts with `#` for a place in the book
    pub href: String,
    /// The place of the link itself
    pub place: String,
    /// One box a line
    pub boxes: Vec<Rect>,
}

/// What a link in the book leads to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Found {
        page: u32,
        place: String,
        /// The text, if it is a note
        note: Option<String>,
    },
    /// Nothing by that name is here; the mark may look like a note's
    Missing { likely_note: bool },
}

fn rect(text: &str) -> Option<Rect> {
    let mut n = text.split(',').map(|n| n.parse::<i32>().ok());
    let (left, top) = (n.next()??, n.next()??);
    let (right, bottom) = (n.next()??, n.next()??);
    Some(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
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
    (style.paper, style.ink, style.dither) = (255, 0, false);
    // How the letters' edges are drawn, which breaks no line differently
    (style.gamma, style.hinting) = (15, 2);
    // The note has always called this `Look`: a saved one must still match
    let style = format!("{style:?}").replacen("PageStyle", "Look", 1);
    Some(format!("{} {:?} {style}", file.len(), changed.ok()?))
}

fn note_layout(folder: &Path, book: &Path, style: &PageStyle) {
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

fn set_picture_page(style: &PageStyle) {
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
    /// The book with one section in it, instead of the file
    memory: Option<Vec<u8>>,
}

impl Source {
    fn open(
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
        if name.ends_with(".cr3") || name.ends_with(".layout") || name == "cr3cache.inx" {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

struct State {
    /// Null if the engine failed and the book could not be opened again
    raw: *mut KkDoc,
    style: PageStyle,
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
    /// The number of the only section there is, and of how many
    section: Option<(usize, usize)>,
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

    /// Only one section of the book, ready in a moment however large the book
    /// is, for the first opening, before the whole of it has been laid out and
    /// saved. Its pages look as they do in the whole book, and places in it are
    /// places in the whole book. None for books that have one section or are
    /// not plain EPUBs, and for very small and very large files: open them whole.
    ///
    /// `section()` says which pages are the section's; the others are empty.
    /// `turn` stops at its first and last page: open the next or the previous
    /// section there. Page numbers are not the whole book's, contents and search
    /// know only this section, and footnotes kept in other files are missing.
    pub fn open_section(
        path: &Path,
        style: &PageStyle,
        language: &str,
        dom_version: Option<u32>,
        which: WhichSection,
    ) -> Result<Option<Document>> {
        let Some(book) = section::Book::read(path) else {
            return Ok(None);
        };
        let number = match which {
            WhichSection::Number(number) => number,
            WhichSection::Place("") => 1,
            WhichSection::Place(place) => section::of_place(place).ok_or(Error::CannotOpen)?,
        };
        let count = book.sections();
        let Some(bytes) = number.checked_sub(1).and_then(|n| book.only(n)) else {
            return Ok(None);
        };
        let mut doc = Self::start(
            path,
            style,
            language,
            dom_version,
            None,
            Some((number, bytes)),
        )?;
        doc.section = Some((number, count));
        Ok(Some(doc))
    }

    /// The section of a document from `open_section`, and its pages in the
    /// current style
    pub fn section(&self) -> Option<OneSection> {
        let (number, count) = self.section?;
        let pages = self.page_count().ok()?;
        // The empty sections before it take no page of their own, those after
        // it one each
        let mut end = pages;
        if number < count {
            let mut low = 1;
            while low < end {
                let middle = (low + end) / 2;
                let at = section::of_place(&self.raw_place(middle).ok()?);
                match at.is_some_and(|n| n > number) {
                    true => end = middle,
                    false => low = middle + 1,
                }
            }
        }
        Some(OneSection {
            number,
            count,
            first_page: 0,
            last_page: end.saturating_sub(1),
        })
    }

    /// In a single section, the top of its first page is in an empty section
    /// before it: the start of the section itself is given instead
    fn own_place(&self, place: String) -> String {
        match self.section {
            Some((number, _)) if section::of_place(&place).is_some_and(|n| n < number) => {
                // In the form the book's other places have
                match place.starts_with("/body[1]") {
                    true => format!("/body[1]/DocFragment[{number}]/body[1].0"),
                    false => format!("/body/DocFragment[{number}]/body.0"),
                }
            }
            _ => place,
        }
    }

    fn start(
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

    fn state(&self) -> RefMut<'_, State> {
        self.state.borrow_mut()
    }

    /// Runs one call of the engine. If it fails, which a damaged or full cache
    /// can cause, the book is opened again without the cache and the call is
    /// repeated. The failed document is never touched again
    fn run<T>(&self, mut f: impl FnMut(*mut KkDoc, &PageStyle) -> T) -> Result<T> {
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
    fn at<T>(&self, page: u32, mut f: impl FnMut(*mut KkDoc, &PageStyle) -> T) -> Result<T> {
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

    /// Lays the book out again if the style changed. Page numbers change then:
    /// take `place` before, and find the page with `page_of_place` after
    pub fn set_style(&self, style: &PageStyle) -> Result<()> {
        let mut style = style.clone();
        // Turning the book's fonts off: it may need them to be read
        if !style.book_fonts && !self.state().forced {
            // SAFETY: run holds the lock, and raw is a live document
            let needed = self.run(|raw, _| unsafe { engine::kk_needs_book_fonts(raw) } != 0)?;
            self.state().forced = needed;
        }
        let (had_fonts, raw) = {
            let state = self.state();
            style.book_fonts |= state.forced;
            (state.style.book_fonts, state.raw)
        };
        // The book's fonts are read as it is opened, so it is opened again
        if style.book_fonts != had_fonts && !raw.is_null() {
            let engine = lock();
            let mut state = self.state();
            // SAFETY: the lock is held, and the pointer is replaced at once
            unsafe { engine::kk_close(state.raw) };
            state.raw = std::ptr::null_mut();
            failed();
            state.raw = self.source.open_safely(&engine, &style, None)?;
            state.style = style;
            return Ok(());
        }
        // SAFETY (here and in the calls below): run holds the lock, raw is a
        // live document, and the strings live until the call returns
        self.run(|raw, _| style.with(|style| unsafe { engine::kk_set_look(raw, style) }))?;
        self.state().style = style;
        Ok(())
    }

    /// Whether the book's own fonts are used although the style turns them off,
    /// because its text is in a legacy Bangla encoding (Bijoy, SutonnyMJ) that
    /// no other font can read. For the program to say so
    pub fn book_fonts_forced(&self) -> bool {
        self.state().forced
    }

    /// Takes a new style and lays out each section only when it is drawn, so that
    /// the current page is there at once. False if this book cannot do that (it
    /// has one section or no layout cache, or `book_fonts` changes) and nothing
    /// was done: use `set_look`.
    ///
    /// While `is_partial`, page numbers, `page_count`, `contents` and `search`
    /// are not to be trusted: draw with `draw_place` and `turn`. `set_look`, or
    /// opening the book again, lays out all of it. Footnotes that the whole
    /// layout puts at the foot of a page may be missing until then.
    pub fn set_style_quick(&self, style: &PageStyle) -> Result<bool> {
        // Saving it to lay out parts would put one section in the cache
        if self.section.is_some() {
            return Ok(false);
        }
        let mut style = style.clone();
        {
            let state = self.state();
            style.book_fonts |= state.forced;
            if style.book_fonts != state.style.book_fonts {
                return Ok(false);
            }
        }
        // SAFETY: see set_look
        let done = self
            .run(|raw, _| style.with(|style| unsafe { engine::kk_set_look_quick(raw, style) }))?;
        if done != 0 {
            self.state().style = style;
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
        let page = self.run(|raw, style| unsafe {
            engine::kk_draw_place(raw, place.as_ptr(), pixels, style.dither.into())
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
        let turned = self.run(|raw, style| {
            take(unsafe {
                engine::kk_turn(
                    raw,
                    place.as_ptr(),
                    forward.into(),
                    pixels,
                    style.dither.into(),
                )
            })
        })?;
        let Some((number, _)) = self.section else {
            return Ok(turned);
        };
        match turned.map(|place| self.own_place(place)) {
            Some(place) if section::of_place(&place) == Some(number) => Ok(Some(place)),
            _ => Ok(None),
        }
    }

    /// The start of a buffer that holds a page
    fn pixels(&self, buffer: &mut [u8]) -> Result<*mut u8> {
        let (width, height) = self.state().style.size();
        let length = width as usize * height as usize;
        Ok(buffer.get_mut(..length).ok_or(Error::Buffer)?.as_mut_ptr())
    }

    pub fn page_count(&self) -> Result<u32> {
        // SAFETY: see set_look
        self.run(|raw, _| unsafe { engine::kk_page_count(raw) }.max(1) as u32)
    }

    /// Draws a page into the caller's buffer, one byte of grey for each pixel,
    /// width * height of the style in all. No page buffer is allocated
    pub fn draw_into(&self, page: u32, buffer: &mut [u8]) -> Result<()> {
        let (width, height) = self.state().style.size();
        let length = width as usize * height as usize;
        let buffer = buffer.get_mut(..length).ok_or(Error::Buffer)?;
        let pixels = buffer.as_mut_ptr();
        self.at(page, |raw, style| {
            // The style may have changed in another thread since the size was read
            if style.size() == (width, height) {
                // SAFETY: see set_look, and pixels has width * height bytes
                unsafe { engine::kk_draw(raw, pixels, style.dither.into()) };
                true
            } else {
                false
            }
        })
        .and_then(|drawn| drawn.then_some(()).ok_or(Error::Buffer))
    }

    pub fn draw(&self, page: u32) -> Result<Picture> {
        let (width, height) = self.state().style.size();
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
        Ok(self.own_place(self.raw_place(page)?))
    }

    fn raw_place(&self, page: u32) -> Result<String> {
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

    /// Whether all of the book is laid out, so that page numbers, the contents
    /// and searching are of the whole book
    pub fn is_whole(&self) -> bool {
        self.section.is_none() && !self.is_partial()
    }

    pub fn contents(&self) -> Result<Vec<Chapter>> {
        if !self.is_whole() {
            return Err(Error::NotWhole);
        }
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

    /// The links on a page, in reading order
    pub fn links(&self, page: u32) -> Vec<Link> {
        // SAFETY: see set_look
        let found = self.at(page, |raw, _| take(unsafe { engine::kk_links(raw) }));
        let Ok(Some(found)) = found else {
            return Vec::new();
        };
        entries::<3>(&found)
            .into_iter()
            .map(|[href, place, boxes]| Link {
                href: href.to_owned(),
                place: place.to_owned(),
                boxes: boxes.split(';').filter_map(rect).collect(),
            })
            .collect()
    }

    /// Where a link of `links` leads. None for one that leaves the book. A
    /// note is one by the rules KOReader goes by.
    pub fn follow(&self, link: &Link) -> Option<Target> {
        if !link.href.starts_with('#') {
            return None;
        }
        let (source, href) = (c(&link.place), c(&link.href));
        // SAFETY: see set_look
        let found = self
            .run(|raw, _| take(unsafe { engine::kk_follow(raw, source.as_ptr(), href.as_ptr()) }))
            .ok()??;
        let [kind, page, place, text] = entries(&found).pop()?;
        Some(match kind {
            "note" | "jump" => Target::Found {
                page: page.parse().ok()?,
                place: place.to_owned(),
                note: (kind == "note").then(|| text.trim().to_owned()),
            },
            _ => Target::Missing {
                likely_note: kind == "missing-note",
            },
        })
    }

    pub fn search(&self, text: &str, max: u32) -> Result<Vec<Match>> {
        self.search_pages(text, max, 0..u32::MAX)
    }

    /// The same on some pages only, for a book too long to search in one go.
    /// A match is given by the part it starts in, also when it runs on past it.
    pub fn search_pages(&self, text: &str, max: u32, pages: Range<u32>) -> Result<Vec<Match>> {
        if !self.is_whole() {
            return Err(Error::NotWhole);
        }
        let text = c(text);
        let page = |n: u32| n.min(i32::MAX as u32) as i32;
        let (max, from, to) = (page(max), page(pages.start), page(pages.end));
        // SAFETY: see set_look
        let list = self
            .run(|raw, _| take(unsafe { engine::kk_search(raw, text.as_ptr(), max, from, to) }))?
            .unwrap_or_default();
        Ok(entries(&list)
            .into_iter()
            .map(|[page, start, end, before, text, after]| Match {
                page: page.parse().unwrap_or(0),
                start: start.to_owned(),
                end: end.to_owned(),
                before: before.to_owned(),
                text: text.to_owned(),
                after: after.to_owned(),
            })
            .collect())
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
