//! Which waveform the panel is asked for, as KOReader chooses them in
//! `ffi/framebuffer_mxcfb.lua`: REAGL for a turned page, AUTO for the
//! interface, a flashing GC16 to clear the screen.
//!
//! KOReader sends REAGL, day and night (GLKW16), as a full update, which does
//! not flash. `fbink` (the commit KOReader v2026.07.1 builds, `92e12700`,
//! `refresh_kindle_rex`) does not promote either by itself: the update is full
//! only with `-f`. So it is asked for here.

use crate::screens::Refresh;

/// The waveform's name as `fbink -W` takes it, and whether the update is full.
pub fn mode(refresh: Refresh, reagl: bool, night: bool) -> (&'static str, bool) {
    match refresh {
        // KOReader's night waveforms for this platform.
        Refresh::Partial | Refresh::Page if night && reagl => ("GLKW16", true),
        Refresh::Full if night && reagl => ("GCK16", true),
        Refresh::Partial => ("AUTO", false),
        Refresh::Fast => ("DU", false),
        // The Paperwhite 4's platform. On a Kindle not tried, the driver chooses.
        Refresh::Page if reagl => ("REAGL", true),
        Refresh::Page => ("AUTO", false),
        Refresh::Full => ("GC16", true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_modes_are_koreaders() {
        // From framebuffer_mxcfb.lua for Rex: waveform_partial is GLR16
        // (REAGL), waveform_ui AUTO, waveform_full GC16 with a full update.
        for (refresh, wanted) in [
            (Refresh::Page, ("REAGL", true)),
            (Refresh::Partial, ("AUTO", false)),
            (Refresh::Full, ("GC16", true)),
            (Refresh::Fast, ("DU", false)),
        ] {
            assert_eq!(mode(refresh, true, false), wanted, "{refresh:?}");
        }
        assert_eq!(mode(Refresh::Page, false, false), ("AUTO", false));
        // waveform_night and waveform_flashnight.
        assert_eq!(mode(Refresh::Page, true, true), ("GLKW16", true));
        assert_eq!(mode(Refresh::Full, true, true), ("GCK16", true));
    }
}
