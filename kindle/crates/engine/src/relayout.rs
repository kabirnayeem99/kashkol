//! Laying an open document out again in a new style, all at once or section by section.

use crate::engine::{self, failed, lock};
use crate::{Document, PageStyle, Result};

impl Document {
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

    /// Whether all of the book is laid out, so that page numbers, the contents
    /// and searching are of the whole book
    pub fn is_whole(&self) -> bool {
        self.section.is_none() && !self.is_partial()
    }
}
