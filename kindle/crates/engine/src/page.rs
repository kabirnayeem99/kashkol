//! The pages of a document: drawing them, turning them, and the places they start at.

use crate::engine::{self, c, take};
use crate::page_style::WHITE;
use crate::{section, Document, Error, Result};

/// A page in grey, rows from the top
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Document {
    /// Draws the page that holds a place, and returns its number
    pub fn draw_place(&self, place: &str, buffer: &mut [u8]) -> Result<u32> {
        let pixels = self.pixels(buffer)?;
        let place = c(place);
        // SAFETY: see set_style in relayout.rs, and pixels has width * height bytes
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
    pub(crate) fn pixels(&self, buffer: &mut [u8]) -> Result<*mut u8> {
        let (width, height) = self.state().style.size();
        let length = width as usize * height as usize;
        Ok(buffer.get_mut(..length).ok_or(Error::Buffer)?.as_mut_ptr())
    }

    pub fn page_count(&self) -> Result<u32> {
        // SAFETY: see set_style in relayout.rs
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
                // SAFETY: see set_style in relayout.rs, and pixels has width * height bytes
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
        let mut pixels = vec![WHITE; width as usize * height as usize];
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

    pub(crate) fn raw_place(&self, page: u32) -> Result<String> {
        // SAFETY: see set_style in relayout.rs
        self.at(page, |raw, _| {
            take(unsafe { engine::kk_place(raw) }).unwrap_or_default()
        })
    }

    pub fn page_of_place(&self, place: &str) -> Option<u32> {
        let place = c(place);
        // SAFETY: see set_style in relayout.rs
        let page = self.run(|raw, _| unsafe { engine::kk_page_of_place(raw, place.as_ptr()) });
        u32::try_from(page.ok()?).ok()
    }
}
