//! Which waveform the display is asked for, by what its panel knows.
//!
//! REAGL, its colour kind (GLRC16) and its night kind (GLKW16) are sent as full
//! updates, which do not flash. `fbink` does not do so by itself: the update
//! is full only with `-f`. So it is asked for here.
//!
//! That is "Clean", the default. "Faster" in the settings leaves those turns
//! as partial updates; the full refresh every few pages stays in both.

use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::device::model::Panel;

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
/// Without a panel that is known, the driver is left to choose.
pub fn mode(
    refresh: Refresh,
    panel: Option<Panel>,
    night: bool,
    faster: bool,
) -> (&'static str, bool) {
    if refresh == Refresh::Fast {
        return ("DU", false);
    }
    match panel {
        Some(Panel::ImxNight) => imx_night(refresh, night, faster),
        // Night is inverted by the app, so it needs a waveform for any grey.
        Some(Panel::Imx) if night => match refresh {
            Refresh::Full => ("GC16", true),
            _ => ("GL16", false),
        },
        Some(Panel::Imx) => imx_night(refresh, false, faster),
        Some(Panel::Mediatek) => match refresh {
            Refresh::Page => ("REAGL", !faster),
            Refresh::Full => ("GC16", true),
            _ => ("GL16", false),
        },
        Some(Panel::MediatekColour) => match refresh {
            Refresh::Page => ("GLRC16", !faster),
            Refresh::Full => ("GCC16", true),
            _ => ("GL16", false),
        },
        None => match refresh {
            Refresh::Full => ("GC16", true),
            _ => ("AUTO", false),
        },
    }
}

/// With the night waveforms of this platform.
fn imx_night(refresh: Refresh, night: bool, faster: bool) -> (&'static str, bool) {
    match refresh {
        Refresh::Partial | Refresh::Page if night => ("GLKW16", !faster),
        Refresh::Full if night => ("GCK16", true),
        Refresh::Partial => ("AUTO", false),
        Refresh::Fast => ("DU", false),
        Refresh::Page => ("REAGL", !faster),
        Refresh::Full => ("GC16", true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the display is asked for over a few page turns, the last of them
    /// the full refresh that comes every few pages, then a change on screen.
    fn reading(night: bool, faster: bool) -> Vec<(&'static str, bool)> {
        on(Some(Panel::ImxNight), night, faster)
    }

    fn on(panel: Option<Panel>, night: bool, faster: bool) -> Vec<(&'static str, bool)> {
        use Refresh::{Fast, Full, Page, Partial};
        [Page, Page, Full, Partial, Fast]
            .map(|refresh| mode(refresh, panel, night, faster))
            .into()
    }

    #[test]
    fn clean_turns_with_full_updates_that_do_not_flash() {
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
    }

    #[test]
    fn older_panels_are_inverted_at_night_and_turn_as_the_others_by_day() {
        for faster in [false, true] {
            assert_eq!(on(Some(Panel::Imx), false, faster), reading(false, faster));
            assert_eq!(
                on(Some(Panel::Imx), true, faster),
                [
                    ("GL16", false),
                    ("GL16", false),
                    ("GC16", true),
                    ("GL16", false),
                    ("DU", false)
                ]
            );
        }
    }

    #[test]
    fn mediatek_panels_refresh_the_same_by_day_and_night() {
        for night in [false, true] {
            for faster in [false, true] {
                assert_eq!(
                    on(Some(Panel::Mediatek), night, faster),
                    [
                        ("REAGL", !faster),
                        ("REAGL", !faster),
                        ("GC16", true),
                        ("GL16", false),
                        ("DU", false)
                    ]
                );
                assert_eq!(
                    on(Some(Panel::MediatekColour), night, faster),
                    [
                        ("GLRC16", !faster),
                        ("GLRC16", !faster),
                        ("GCC16", true),
                        ("GL16", false),
                        ("DU", false)
                    ]
                );
            }
        }
    }

    #[test]
    fn an_unknown_panel_is_left_to_its_driver() {
        for night in [false, true] {
            assert_eq!(
                on(None, night, false),
                [
                    ("AUTO", false),
                    ("AUTO", false),
                    ("GC16", true),
                    ("AUTO", false),
                    ("DU", false)
                ]
            );
        }
    }
}
