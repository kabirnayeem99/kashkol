//! Reads EPUB, FB2 and MOBI books with CREngine, the engine of KOReader, so
//! that places in a book mean the same on both. Books are only read, never
//! changed.

mod engine;

use engine::{c, entries, lock, take, KkAppearance, KkDoc, KkRect};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub const FIRST_STABLE_DOM_VERSION: u32 = 20200223;

pub const OLDEST_DOM_VERSION: u32 = 20171225;

const EPUB_CSS: &str = concat!(
    include_str!("../../../../vendor/crengine/data/html5.css"),
    "\n",
    include_str!("../../../../vendor/crengine/data/epub.css")
);
const FB2_CSS: &str = include_str!("../../../../vendor/crengine/data/fb2.css");

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the reader was not set up")]
    NotSetUp,
    #[error("the book cannot be read, it may be damaged or protected")]
    CannotOpen,
}

pub type Result<T> = std::result::Result<T, Error>;

/// How pages look. Sizes are in pixels of the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Appearance {
    pub font: String,
    pub fallback_fonts: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub margin_x: u32,
    pub margin_y: u32,
    pub font_size: u32,
    /// In percent of the normal one
    pub line_spacing: u32,
    pub two_columns: bool,
    pub scale: f64,
    pub book_styles: bool,
    pub book_fonts: bool,
    pub paper: u32,
    pub ink: u32,
}

impl Appearance {
    fn dark(&self) -> bool {
        let [_, r, g, b] = self.paper.to_be_bytes();
        u32::from(r) + u32::from(g) + u32::from(b) < 3 * 128
    }

    fn size(&self) -> (u32, u32) {
        (
            self.width.clamp(100, 10_000),
            self.height.clamp(100, 10_000),
        )
    }

    fn with<T>(&self, f: impl FnOnce(&KkAppearance) -> T) -> T {
        let int = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
        let (font, fallback) = (c(&self.font), c(&self.fallback_fonts.join("|")));
        let dark = self.dark();
        let color = |rgb: u32| if dark { !rgb } else { rgb } & 0xFF_FFFF;
        f(&KkAppearance {
            font: font.as_ptr(),
            fallback_fonts: fallback.as_ptr(),
            width: int(self.size().0),
            height: int(self.size().1),
            margin_x: int(self.margin_x.min(self.width / 3)),
            margin_y: int(self.margin_y.min(self.height / 3)),
            font_size: int(self.font_size),
            line_spacing: int(self.line_spacing.clamp(50, 300)),
            columns: if self.two_columns { 2 } else { 1 },
            dpi: (96.0 * self.scale).round() as i32,
            book_styles: self.book_styles.into(),
            book_fonts: self.book_fonts.into(),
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
    pub xpointer: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub start: String,
    pub end: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn set_up(cache_folder: &Path, hyphenation_folder: &Path, fonts: &[PathBuf]) {
    let mut ready = lock();
    if *ready {
        return;
    }
    let _ = std::fs::create_dir_all(cache_folder);
    let folder = |p: &Path| c(&format!("{}/", p.display()));
    // SAFETY: the lock is held, and the strings live until the calls return
    unsafe {
        engine::kk_init(
            folder(cache_folder).as_ptr(),
            folder(hyphenation_folder).as_ptr(),
        );
        for font in fonts {
            engine::kk_add_font(c(&font.to_string_lossy()).as_ptr());
        }
        engine::kk_fonts_ready();
    }
    *ready = true;
}

pub fn font_names() -> Vec<String> {
    let ready = lock();
    if !*ready {
        return Vec::new();
    }
    // SAFETY: the lock is held
    let names = take(unsafe { engine::kk_font_names() }).unwrap_or_default();
    entries::<1>(&names)
        .into_iter()
        .map(|[n]| n.to_owned())
        .collect()
}

pub fn latest_dom_version() -> u32 {
    // SAFETY: returns a constant
    unsafe { engine::kk_latest_dom_version() as u32 }
}

/// An open book. Pages are counted from 0, points are pixels from the top left
/// of the page. Can be used by several threads, one waits for the other.
pub struct Document {
    raw: *mut KkDoc,
    size: Mutex<(u32, u32)>,
    dom_version: u32,
}

// SAFETY: every use of raw is under the engine's lock
unsafe impl Send for Document {}
unsafe impl Sync for Document {}

impl Document {
    pub fn open(
        path: &Path,
        appearance: &Appearance,
        language: &str,
        dom_version: Option<u32>,
    ) -> Result<Document> {
        let ready = lock();
        if !*ready {
            return Err(Error::NotSetUp);
        }
        let is_fb2 = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("fb2"));
        let css = c(if is_fb2 { FB2_CSS } else { EPUB_CSS });
        let (path, language) = (c(&path.to_string_lossy()), c(language));
        let dom_version = dom_version.unwrap_or_else(latest_dom_version);
        // SAFETY: the lock is held, and the strings live until the call returns
        let raw = appearance.with(|raw_appearance| unsafe {
            engine::kk_open(
                path.as_ptr(),
                css.as_ptr(),
                dom_version as i32,
                language.as_ptr(),
                raw_appearance,
            )
        });
        if raw.is_null() {
            return Err(Error::CannotOpen);
        }
        Ok(Document {
            raw,
            size: Mutex::new(appearance.size()),
            dom_version,
        })
    }

    pub fn dom_version(&self) -> u32 {
        self.dom_version
    }

    pub fn set_appearance(&self, appearance: &Appearance) {
        let _lock = lock();
        // SAFETY: here and below, the lock is held, raw is valid until drop, and
        // the strings live until the call returns
        appearance
            .with(|raw_appearance| unsafe { engine::kk_set_appearance(self.raw, raw_appearance) });
        *self.size.lock().unwrap_or_else(PoisonError::into_inner) = appearance.size();
    }

    pub fn page_count(&self) -> u32 {
        let _lock = lock();
        unsafe { engine::kk_page_count(self.raw) }.max(1) as u32
    }

    fn at(&self, page: u32) -> MutexGuard<'static, bool> {
        let guard = lock();
        unsafe {
            let last = engine::kk_page_count(self.raw).max(1) - 1;
            let page = i32::try_from(page).unwrap_or(last).min(last);
            if engine::kk_page(self.raw) != page {
                engine::kk_go_to_page(self.raw, page);
            }
        }
        guard
    }

    /// Where a page starts, as an xpointer
    pub fn xpointer_at_page(&self, page: u32) -> String {
        let _lock = self.at(page);
        take(unsafe { engine::kk_place(self.raw) }).unwrap_or_default()
    }

    pub fn page_of_xpointer(&self, xpointer: &str) -> Option<u32> {
        let place = c(xpointer);
        let _lock = lock();
        u32::try_from(unsafe { engine::kk_page_of_place(self.raw, place.as_ptr()) }).ok()
    }

    pub fn language(&self) -> String {
        let name = c("doc.language");
        let _lock = lock();
        take(unsafe { engine::kk_property(self.raw, name.as_ptr()) }).unwrap_or_default()
    }

    pub fn contents(&self) -> Vec<Chapter> {
        let _lock = lock();
        let list = take(unsafe { engine::kk_contents(self.raw) }).unwrap_or_default();
        entries(&list)
            .into_iter()
            .map(|[depth, page, title, place]| Chapter {
                depth: depth.parse().unwrap_or(1),
                page: page.parse().unwrap_or(0),
                title: title.trim().to_owned(),
                xpointer: place.to_owned(),
            })
            .collect()
    }

    pub fn page_text(&self, page: u32) -> String {
        let _lock = self.at(page);
        take(unsafe { engine::kk_page_text(self.raw) }).unwrap_or_default()
    }

    pub fn draw(&self, page: u32) -> PageImage {
        let _lock = self.at(page);
        let (width, height) = *self.size.lock().unwrap_or_else(PoisonError::into_inner);
        let mut pixels = vec![0; width as usize * height as usize * 4];
        unsafe { engine::kk_draw(self.raw, pixels.as_mut_ptr()) };
        PageImage {
            width,
            height,
            pixels,
        }
    }

    pub fn select(
        &self,
        page: u32,
        from: (i32, i32),
        to: (i32, i32),
        whole_words: bool,
    ) -> Option<Selection> {
        let _lock = self.at(page);
        let found = take(unsafe {
            engine::kk_select(self.raw, from.0, from.1, to.0, to.1, whole_words.into())
        })?;
        let [start, end, text] = entries(&found).pop()?;
        (!text.trim().is_empty()).then(|| Selection {
            start: start.to_owned(),
            end: end.to_owned(),
            text: text.to_owned(),
        })
    }

    pub fn text(&self, start: &str, end: &str) -> Option<String> {
        let (start, end) = (c(start), c(end));
        let _lock = lock();
        take(unsafe { engine::kk_text(self.raw, start.as_ptr(), end.as_ptr()) })
    }

    pub fn boxes(&self, page: u32, start: &str, end: &str) -> Vec<Rect> {
        let (start, end) = (c(start), c(end));
        let mut boxes = [KkRect::default(); 200];
        let _lock = self.at(page);
        let count = unsafe {
            engine::kk_boxes(
                self.raw,
                start.as_ptr(),
                end.as_ptr(),
                boxes.as_mut_ptr(),
                boxes.len() as i32,
            )
        };
        boxes
            .iter()
            .take(count.max(0) as usize)
            .map(|b| Rect {
                x: b.left,
                y: b.top,
                width: b.right - b.left,
                height: b.bottom - b.top,
            })
            .collect()
    }

    pub fn link_at(&self, page: u32, x: i32, y: i32) -> Option<String> {
        let _lock = self.at(page);
        take(unsafe { engine::kk_link_at(self.raw, x, y) })
    }

    pub fn page_of_link(&self, link: &str) -> Option<u32> {
        if !link.starts_with('#') {
            return None;
        }
        let link = c(link);
        let _lock = lock();
        u32::try_from(unsafe { engine::kk_follow(self.raw, link.as_ptr()) }).ok()
    }

    pub fn search(&self, text: &str, max: u32) -> Vec<SearchHit> {
        let text = c(text);
        let _lock = lock();
        let list = take(unsafe { engine::kk_search(self.raw, text.as_ptr(), max as i32) })
            .unwrap_or_default();
        entries(&list)
            .into_iter()
            .map(|[page, start, end, before, text, after]| SearchHit {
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
        let _lock = lock();
        unsafe { engine::kk_close(self.raw) };
    }
}
