use kashkol_crengine as _;
use std::ffi::{c_char, CStr, CString};
use std::sync::{Mutex, MutexGuard, PoisonError};

#[repr(C)]
pub struct KkDoc {
    _private: [u8; 0],
}

#[repr(C)]
pub struct KkAppearance {
    pub font: *const c_char,
    pub fallback_fonts: *const c_char,
    pub width: i32,
    pub height: i32,
    pub margin_x: i32,
    pub margin_y: i32,
    pub font_size: i32,
    pub line_spacing: i32,
    pub columns: i32,
    pub dpi: i32,
    pub book_styles: i32,
    pub book_fonts: i32,
    pub paper: u32,
    pub ink: u32,
    pub invert: i32,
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
    pub fn kk_init(cache_folder: *const c_char, hyphenation_folder: *const c_char);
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
        look: *const KkAppearance,
    ) -> *mut KkDoc;
    pub fn kk_close(doc: *mut KkDoc);
    pub fn kk_set_appearance(doc: *mut KkDoc, appearance: *const KkAppearance);
    pub fn kk_page_count(doc: *mut KkDoc) -> i32;
    pub fn kk_page(doc: *mut KkDoc) -> i32;
    pub fn kk_go_to_page(doc: *mut KkDoc, page: i32);
    pub fn kk_place(doc: *mut KkDoc) -> *mut c_char;
    pub fn kk_page_of_place(doc: *mut KkDoc, place: *const c_char) -> i32;
    pub fn kk_property(doc: *mut KkDoc, name: *const c_char) -> *mut c_char;
    pub fn kk_contents(doc: *mut KkDoc) -> *mut c_char;
    pub fn kk_page_text(doc: *mut KkDoc) -> *mut c_char;
    pub fn kk_draw(doc: *mut KkDoc, pixels: *mut u8);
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
    pub fn kk_link_at(doc: *mut KkDoc, x: i32, y: i32) -> *mut c_char;
    pub fn kk_follow(doc: *mut KkDoc, link: *const c_char) -> i32;
    pub fn kk_search(doc: *mut KkDoc, text: *const c_char, max: i32) -> *mut c_char;
}

static ENGINE: Mutex<bool> = Mutex::new(false);

pub fn lock() -> MutexGuard<'static, bool> {
    ENGINE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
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
