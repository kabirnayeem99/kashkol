use libz_sys as _;
use std::ffi::{c_char, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::AtomicU32;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[repr(C)]
pub struct KkDoc {
    _private: [u8; 0],
}

#[repr(C)]
pub struct KkLook {
    pub font: *const c_char,
    pub fallback_fonts: *const c_char,
    pub width: i32,
    pub height: i32,
    pub margin_x: i32,
    pub margin_y: i32,
    pub margin_bottom: i32,
    pub font_size: i32,
    pub line_spacing: i32,
    pub space_width: i32,
    pub min_space: i32,
    pub columns: i32,
    pub dpi: i32,
    pub book_styles: i32,
    pub book_fonts: i32,
    pub font_weight: i32,
    pub align: i32,
    pub hyphenation: i32,
    pub paper: u32,
    pub ink: u32,
    pub invert: i32,
    pub kerning: i32,
    pub gamma: i32,
    pub hinting: i32,
    pub word_expansion: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KkRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

extern "C" {
    pub fn kk_set_image_decoder(decoder: *const KkImageDecoder);
    pub fn kk_init(hyphenation_folder: *const c_char, memory_factor: f32);
    pub fn kk_cache(folder: *const c_char, max_bytes: u32) -> i32;
    pub fn kk_take_failure() -> i32;
    pub fn kk_release_caches();
    pub fn kk_add_font_later(path: *const c_char) -> i32;
    pub fn kk_add_font(path: *const c_char) -> i32;
    pub fn kk_fonts_ready();
    pub fn kk_font_names() -> *mut c_char;
    pub fn kk_latest_dom_version() -> i32;
    fn kk_free(text: *mut c_char);
    pub fn kk_open(
        path: *const c_char,
        css: *const c_char,
        dom_version: i32,
        language: *const c_char,
        style: *const KkLook,
        error: *mut i32,
        watch: *const KkWatch,
        data: *const u8,
        size: usize,
    ) -> *mut KkDoc;
    pub fn kk_close(doc: *mut KkDoc);
    pub fn kk_save(doc: *mut KkDoc) -> i32;
    pub fn kk_adopt(saved: *const c_char, book: *const c_char) -> i32;
    pub fn kk_needs_book_fonts(doc: *mut KkDoc) -> i32;
    pub fn kk_set_look(doc: *mut KkDoc, style: *const KkLook);
    pub fn kk_page_count(doc: *mut KkDoc) -> i32;
    pub fn kk_set_look_quick(doc: *mut KkDoc, style: *const KkLook) -> i32;
    pub fn kk_is_partial(doc: *mut KkDoc) -> i32;
    pub fn kk_draw_place(
        doc: *mut KkDoc,
        place: *const c_char,
        pixels: *mut u8,
        dither: i32,
    ) -> i32;
    pub fn kk_turn(
        doc: *mut KkDoc,
        place: *const c_char,
        forward: i32,
        pixels: *mut u8,
        dither: i32,
    ) -> *mut c_char;
    pub fn kk_page(doc: *mut KkDoc) -> i32;
    pub fn kk_go_to_page(doc: *mut KkDoc, page: i32);
    pub fn kk_place(doc: *mut KkDoc) -> *mut c_char;
    pub fn kk_page_of_place(doc: *mut KkDoc, place: *const c_char) -> i32;
    pub fn kk_property(doc: *mut KkDoc, name: *const c_char) -> *mut c_char;
    pub fn kk_contents(doc: *mut KkDoc) -> *mut c_char;
    pub fn kk_page_text(doc: *mut KkDoc) -> *mut c_char;
    pub fn kk_draw(doc: *mut KkDoc, pixels: *mut u8, dither: i32);
    pub fn kk_select(
        doc: *mut KkDoc,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        whole_words: i32,
    ) -> *mut c_char;
    pub fn kk_text(doc: *mut KkDoc, start: *const c_char, end: *const c_char) -> *mut c_char;
    pub fn kk_boxes(
        doc: *mut KkDoc,
        start: *const c_char,
        end: *const c_char,
        boxes: *mut KkRect,
        max: i32,
    ) -> i32;
    pub fn kk_links(doc: *mut KkDoc) -> *mut c_char;
    pub fn kk_follow(doc: *mut KkDoc, source: *const c_char, href: *const c_char) -> *mut c_char;
    pub fn kk_search(
        doc: *mut KkDoc,
        text: *const c_char,
        max: i32,
        from: i32,
        to: i32,
    ) -> *mut c_char;
}

/// What is known about the engine, whose lock every call is made under
pub struct Engine {
    pub ready: bool,
    /// Documents that are open
    pub open: u32,
    /// The cache folder with a slash, and its size
    pub cache: Option<(CString, u32)>,
}

#[repr(C)]
pub struct KkImageDecoder {
    pub size: unsafe extern "C" fn(*const u8, usize, *mut u32, *mut u32) -> i32,
    pub decode: unsafe extern "C" fn(*const u8, usize, *mut u8, u32, u32) -> i32,
}

/// MuPDF's, called by the engine without any Rust between them
pub static DECODER: KkImageDecoder = KkImageDecoder {
    size: kashkol_mupdf::raw::kk_picture_size,
    decode: kashkol_mupdf::raw::kk_picture_decode,
};

static ENGINE: Mutex<Engine> = Mutex::new(Engine {
    ready: false,
    open: 0,
    cache: None,
});

pub fn lock() -> MutexGuard<'static, Engine> {
    ENGINE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

/// A path as its bytes, which need not be UTF-8
pub fn c_path(path: &Path) -> CString {
    CString::new(path.as_os_str().as_bytes()).unwrap_or_default()
}

/// The layout of the C struct, whose fields C++ uses atomically
#[repr(C)]
#[derive(Debug, Default)]
pub struct KkWatch {
    pub progress: AtomicU32,
    pub cancel: AtomicU32,
}

pub fn failed() -> bool {
    // SAFETY: only called under the lock
    unsafe { kk_take_failure() != 0 }
}

pub fn take(text: *mut c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: the bridge returns null or a zero-terminated string that is ours
    unsafe {
        let ans = CStr::from_ptr(text).to_string_lossy().into_owned();
        kk_free(text);
        Some(ans)
    }
}

pub fn entries<const N: usize>(list: &str) -> Vec<[&str; N]> {
    list.split_terminator('\u{1e}')
        .filter_map(|e| e.split('\u{1f}').collect::<Vec<_>>().try_into().ok())
        .collect()
}
