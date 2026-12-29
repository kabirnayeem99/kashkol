//! Which waveform the display is asked for, as KOReader chooses them in
//! `ffi/framebuffer_mxcfb.lua`: REAGL for a turned page, AUTO for the
//! interface, a flashing GC16 to clear the screen.
//!
//! KOReader sends REAGL, day and night (GLKW16), as a full update, which does
//! not flash. `fbink` (the commit KOReader v2026.07.1 builds, `92e12700`,
//! `refresh_kindle_rex`) does not promote either by itself: the update is full
//! only with `-f`. So it is asked for here.
//!
//! That is "Clean", the default. "Faster" in the settings leaves those turns
//! as partial updates; the full refresh every few pages stays in both.

use crate::canvas::{BLACK, Canvas, Rect, WHITE};

/// How the panel should show a new picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// Quick, for the interface.
    Partial,
    /// A turned page.
    Page,
    /// Flashing, clears ghosts.
    Full,
    /// DU: quick, but it can only show black and white, and grey comes out
    /// broken. Never for an area with grey in it, so never for one with text,
    /// whose edges are grey.
    Fast,
}

/// Whether there is no grey in `area`, so that DU can show it as it is.
pub(crate) fn black_and_white(canvas: &Canvas, area: Rect) -> bool {
    let width = canvas.width.max(0) as usize;
    let (left, right) = (area.x.max(0), (area.x + area.w).min(canvas.width));
    (area.y.max(0)..(area.y + area.h).min(canvas.height)).all(|y| {
        let row = y as usize * width;
        canvas.pixels[row + left as usize..row + right.max(left) as usize]
            .iter()
            .all(|&grey| grey == BLACK || grey == WHITE)
    })
}

/// The waveform's name as `fbink -W` takes it, and whether the update is full.
pub fn mode(refresh: Refresh, reagl: bool, night: bool, faster: bool) -> (&'static str, bool) {
    match refresh {
        // KOReader's night waveforms for this platform.
        Refresh::Partial | Refresh::Page if night && reagl => ("GLKW16", !faster),
        Refresh::Full if night && reagl => ("GCK16", true),
        Refresh::Partial => ("AUTO", false),
        Refresh::Fast => ("DU", false),
        // The Paperwhite 4's platform. On a Kindle not tried, the driver chooses.
        Refresh::Page if reagl => ("REAGL", !faster),
        Refresh::Page => ("AUTO", false),
        Refresh::Full => ("GC16", true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the display is asked for over a few page turns, the last of them
    /// the full refresh that comes every few pages, then a change on screen.
    fn reading(night: bool, faster: bool) -> Vec<(&'static str, bool)> {
        use Refresh::{Fast, Full, Page, Partial};
        [Page, Page, Full, Partial, Fast]
            .map(|refresh| mode(refresh, true, night, faster))
            .into()
    }

    #[test]
    fn clean_is_what_koreader_does() {
        // From framebuffer_mxcfb.lua for Rex: waveform_partial is GLR16
        // (REAGL), waveform_ui AUTO, waveform_full GC16 with a full update,
        // and waveform_night and waveform_flashnight.
        assert_eq!(
            reading(false, false),
            [
                ("REAGL", true),
                ("REAGL", true),
                ("GC16", true),
                ("AUTO", false),
                ("DU", false)
            ]
        );
        assert_eq!(
            reading(true, false),
            [
                ("GLKW16", true),
                ("GLKW16", true),
                ("GCK16", true),
                ("GLKW16", true),
                ("DU", false)
            ]
        );
    }

    #[test]
    fn faster_turns_partially_and_still_clears_every_few_pages() {
        assert_eq!(
            reading(false, true),
            [
                ("REAGL", false),
                ("REAGL", false),
                ("GC16", true),
                ("AUTO", false),
                ("DU", false)
            ]
        );
        assert_eq!(
            reading(true, true),
            [
                ("GLKW16", false),
                ("GLKW16", false),
                ("GCK16", true),
                ("GLKW16", false),
                ("DU", false)
            ]
        );
        // A Kindle not tried is left to its driver either way.
        for faster in [false, true] {
            assert_eq!(mode(Refresh::Page, false, false, faster), ("AUTO", false));
        }
    }
}
