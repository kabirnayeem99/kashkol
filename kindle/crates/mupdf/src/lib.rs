// SPDX-License-Identifier: AGPL-3.0-only
//! Pictures and PDF pages as greys, through MuPDF. A damaged or huge file
//! gives None.

pub mod doc;

use libz_sys as _;
use std::ffi::{c_char, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// The C functions, for the book engine to call
pub mod raw {
    extern "C" {
        pub fn kk_picture_page(width: u32, height: u32);
        pub fn kk_picture_size(
            data: *const u8,
            length: usize,
            width: *mut u32,
            height: *mut u32,
        ) -> i32;
        pub fn kk_picture_decode(
            data: *const u8,
            length: usize,
            out: *mut u8,
            width: u32,
            height: u32,
        ) -> i32;
    }
}

extern "C" {
    fn kk_picture_cover(
        data: *const u8,
        length: usize,
        out: *mut u8,
        width: u32,
        height: u32,
    ) -> i32;
    fn kk_pdf_draw(path: *const c_char, page: i32, out: *mut u8, width: u32, height: u32) -> i32;
}

fn buffer(width: u32, height: u32) -> Option<Vec<u8>> {
    const MAX_WIDTH: u32 = 4000;
    const MAX_HEIGHT: u32 = 8000;
    let fits = (1..=MAX_WIDTH).contains(&width) && (1..=MAX_HEIGHT).contains(&height);
    fits.then(|| vec![u8::MAX; width as usize * height as usize])
}

/// The picture filling width x height, cropped from the centre, one byte a pixel
pub fn cover_grey(data: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut out = buffer(width, height)?;
    // SAFETY: data is as long as said, and out has width * height bytes
    let ok =
        unsafe { kk_picture_cover(data.as_ptr(), data.len(), out.as_mut_ptr(), width, height) };
    (ok != 0).then_some(out)
}

/// The picture at exactly width x height, a grey and an alpha byte a pixel
pub fn grey_alpha(data: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut out = buffer(width, height.checked_mul(2)?)?;
    // SAFETY: data is as long as said, and out has width * height * 2 bytes
    let ok = unsafe {
        raw::kk_picture_decode(data.as_ptr(), data.len(), out.as_mut_ptr(), width, height)
    };
    (ok != 0).then_some(out)
}

/// A page of a PDF fitted into width x height, and the number of pages
pub fn pdf_page_grey(path: &Path, page: u32, width: u32, height: u32) -> Option<(u32, Vec<u8>)> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut out = buffer(width, height)?;
    let page = i32::try_from(page).ok()?;
    // SAFETY: path is zero terminated, and out has width * height bytes
    let pages = unsafe { kk_pdf_draw(path.as_ptr(), page, out.as_mut_ptr(), width, height) };
    (pages > 0).then_some((pages as u32, out))
}
