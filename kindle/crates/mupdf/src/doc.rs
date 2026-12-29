//! A book of fixed pages. A damaged or huge file, or page, is an error.

use std::ffi::{c_char, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;

#[repr(C)]
struct RawDoc {
    _private: [u8; 0],
}

#[repr(C)]
struct RawStop {
    _private: [u8; 0],
}

extern "C" {
    fn kk_stop_new() -> *mut RawStop;
    fn kk_stop_set(stop: *mut RawStop, on: i32);
    fn kk_stop_free(stop: *mut RawStop);
    fn kk_doc_open(path: *const c_char, status: *mut i32) -> *mut RawDoc;
    fn kk_doc_close(doc: *mut RawDoc);
    fn kk_doc_pages(doc: *const RawDoc) -> i32;
    fn kk_doc_box(doc: *mut RawDoc, page: i32, out: *mut [f32; 4], stop: *mut RawStop) -> i32;
    fn kk_doc_draw(
        doc: *mut RawDoc,
        page: i32,
        scale: f32,
        x: f32,
        y: f32,
        out: *mut u8,
        width: u32,
        height: u32,
        stop: *mut RawStop,
    ) -> i32;
    fn kk_doc_contents(doc: *mut RawDoc, out: *mut *mut u8, length: *mut usize) -> i32;
    fn kk_doc_free(data: *mut u8);
}

/// Why a book or a page cannot be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Damaged,
    Password,
    TooLarge,
    /// Drawing was stopped from another thread.
    Stopped,
}

/// The left, top, right and bottom of a page.
const BOX_SIDES: usize = 4;

fn check(status: i32) -> Result<(), Failure> {
    // As in kk_doc.h.
    const KK_OK: i32 = 0;
    const KK_PASSWORD: i32 = 2;
    const KK_TOO_LARGE: i32 = 3;
    const KK_STOPPED: i32 = 4;
    match status {
        KK_OK => Ok(()),
        KK_PASSWORD => Err(Failure::Password),
        KK_TOO_LARGE => Err(Failure::TooLarge),
        KK_STOPPED => Err(Failure::Stopped),
        _ => Err(Failure::Damaged),
    }
}

struct Flag(NonNull<RawStop>);

// SAFETY: the flag is only set, which C does through a volatile int, and it
// lives as long as the last holder.
unsafe impl Send for Flag {}
// SAFETY: as above.
unsafe impl Sync for Flag {}

impl Drop for Flag {
    fn drop(&mut self) {
        // SAFETY: made by kk_stop_new, and nobody holds it any more.
        unsafe { kk_stop_free(self.0.as_ptr()) };
    }
}

/// Stops what is being drawn, from any thread.
#[derive(Clone)]
pub struct Stop(Option<Arc<Flag>>);

impl Stop {
    pub fn new() -> Stop {
        // SAFETY: a plain allocation, NULL without memory.
        Stop(NonNull::new(unsafe { kk_stop_new() }).map(|p| Arc::new(Flag(p))))
    }

    pub fn set(&self, on: bool) {
        // SAFETY: the flag lives while self does; NULL is allowed.
        unsafe { kk_stop_set(self.raw(), i32::from(on)) };
    }

    fn raw(&self) -> *mut RawStop {
        self.0
            .as_ref()
            .map_or(std::ptr::null_mut(), |f| f.0.as_ptr())
    }
}

impl Default for Stop {
    fn default() -> Stop {
        Stop::new()
    }
}

/// One line of the contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentsEntry {
    /// From 1.
    pub depth: u32,
    /// From 0.
    pub page: u32,
    pub title: String,
}

/// An open book. It may move to another thread, and is used by one at a time.
pub struct Doc {
    raw: NonNull<RawDoc>,
    pages: u32,
}

// SAFETY: the C side keeps one MuPDF context per book, which nothing else
// holds; every use takes &mut self.
unsafe impl Send for Doc {}

impl Doc {
    pub fn open(path: &Path) -> Result<Doc, Failure> {
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| Failure::Damaged)?;
        let mut status = 1;
        // SAFETY: path is zero terminated and status is writable.
        let raw = unsafe { kk_doc_open(path.as_ptr(), &mut status) };
        let Some(raw) = NonNull::new(raw) else {
            check(status)?;
            return Err(Failure::Damaged);
        };
        // SAFETY: just opened.
        let pages = unsafe { kk_doc_pages(raw.as_ptr()) };
        let doc = Doc {
            raw,
            pages: pages.max(0) as u32,
        };
        Ok(doc)
    }

    pub fn pages(&self) -> u32 {
        self.pages
    }

    /// The page's left, top, right and bottom in points.
    pub fn bounds(&mut self, page: u32, stop: &Stop) -> Result<[f32; BOX_SIDES], Failure> {
        let page = i32::try_from(page).map_err(|_| Failure::Damaged)?;
        let mut out = [0.0; BOX_SIDES];
        // SAFETY: the book is open and out has room for four.
        check(unsafe { kk_doc_box(self.raw.as_ptr(), page, &mut out, stop.raw()) })?;
        Ok(out)
    }

    /// Fills `out`, `width` x `height` greys, with what lies from `from` (in
    /// points) at `scale` pixels a point.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        page: u32,
        scale: f32,
        from: (f32, f32),
        out: &mut [u8],
        width: u32,
        height: u32,
        stop: &Stop,
    ) -> Result<(), Failure> {
        let page = i32::try_from(page).map_err(|_| Failure::Damaged)?;
        if out.len() != width as usize * height as usize {
            return Err(Failure::Damaged);
        }
        // SAFETY: out has width * height bytes, checked above.
        check(unsafe {
            kk_doc_draw(
                self.raw.as_ptr(),
                page,
                scale,
                from.0,
                from.1,
                out.as_mut_ptr(),
                width,
                height,
                stop.raw(),
            )
        })
    }

    /// The contents, in order; empty if there are none or they cannot be read.
    pub fn contents(&mut self) -> Vec<ContentsEntry> {
        let mut data = std::ptr::null_mut();
        let mut length = 0;
        // SAFETY: both are writable.
        let status = unsafe { kk_doc_contents(self.raw.as_ptr(), &mut data, &mut length) };
        if status != 0 || data.is_null() {
            return Vec::new();
        }
        // SAFETY: data holds length bytes until it is freed below.
        let entries = parse(unsafe { std::slice::from_raw_parts(data, length) });
        // SAFETY: from kk_doc_contents.
        unsafe { kk_doc_free(data) };
        entries
    }
}

fn parse(mut rest: &[u8]) -> Vec<ContentsEntry> {
    let mut entries = Vec::new();
    /// Before each title: its depth and its page number.
    const ENTRY_HEAD_BYTES: usize = 5;
    while let Some((&[depth, a, b, c, d], tail)) = rest.split_first_chunk::<ENTRY_HEAD_BYTES>() {
        let Some(end) = tail.iter().position(|&v| v == 0) else {
            break;
        };
        entries.push(ContentsEntry {
            depth: depth.into(),
            page: u32::from_le_bytes([a, b, c, d]),
            title: String::from_utf8_lossy(&tail[..end]).trim().to_owned(),
        });
        rest = &tail[end + 1..];
    }
    entries
}

impl Drop for Doc {
    fn drop(&mut self) {
        // SAFETY: opened by kk_doc_open and not closed before.
        unsafe { kk_doc_close(self.raw.as_ptr()) };
    }
}
