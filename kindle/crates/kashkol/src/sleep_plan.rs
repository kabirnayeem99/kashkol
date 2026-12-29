//! What the sleep screen is made of, without drawing it: whose turn it is, the
//! pictures kept for it, the sticker's size and the figures of the week.

use std::path::Path;

use reading_data::{AppSettings, SleepScreen};

use crate::decorations;
use crate::picture::{self, Grey};
use crate::sleep_screen::{self, week};
use crate::statistics::{Overview, weekday};

/// The patterns in the order a setting numbers them.
const PATTERNS: [ornament::Pattern; 4] = [
    ornament::Pattern::Eight,
    ornament::Pattern::Ten,
    ornament::Pattern::Twelve,
    ornament::Pattern::Sixteen,
];
/// The page of the book of the last sleep with one open, as it looked.
const PAGE: &str = "sleep-page.grey";
/// The line drawing with its white edge, made by `pictures/draw.py` for a
/// screen this wide.
const STICKER: &[u8] = include_bytes!("../pictures/sticker.png");
const STICKER_FOR: usize = 1072;
const DAYS_A_WEEK: usize = 7;

/// This sleep's settings and its place in the turns.
pub(crate) struct Plan {
    pub(crate) settings: AppSettings,
    pub(crate) turn: u32,
}

impl Plan {
    /// Takes this sleep's turn; the settings are the caller's to save.
    pub(crate) fn next(settings: &mut AppSettings) -> Plan {
        let plan = Plan {
            settings: settings.clone(),
            turn: settings.sleep_turn,
        };
        settings.sleep_turn = plan.turn.wrapping_add(1);
        plan
    }

    /// Which pattern gives way for what cannot be shown.
    pub(crate) fn pattern(&self) -> usize {
        sleep_screen::pattern(self.settings.sleep_pattern, self.turn)
    }

    /// Whether the box of figures goes over the picture.
    pub(crate) fn takes_card(&self) -> bool {
        let pictures = matches!(
            self.settings.sleep_screen,
            SleepScreen::Cover
                | SleepScreen::Overlay
                | SleepScreen::Pictures
                | SleepScreen::Patterns
        );
        pictures && self.settings.statistics_on_picture
    }
}

/// The pattern's pixels, drawn once for a screen and then kept.
pub(crate) fn pattern_pixels(
    cache: Option<&Path>,
    index: usize,
    (width, height): (usize, usize),
    dpi: u32,
    paper: u8,
) -> Vec<u8> {
    let name = format!("sleep-pattern-{index}-{width}x{height}.grey");
    decorations::kept(cache, &name, width * height, || {
        let mut pixels = vec![paper; width * height];
        let pattern = PATTERNS[index % PATTERNS.len()];
        ornament::draw_pattern(&mut pixels, width, height, dpi, pattern);
        pixels
    })
}

/// Keeps the last page slept on, for a later sleep with no book open.
pub(crate) fn keep_page(cache: Option<&Path>, pixels: &[u8]) {
    if let Some(cache) = cache {
        decorations::store(&cache.join(PAGE), pixels);
    }
}

/// That page, if it was kept for a screen of `length` pixels.
pub(crate) fn kept_page(cache: Option<&Path>, length: usize) -> Option<Vec<u8>> {
    decorations::read(&cache?.join(PAGE), length)
}

/// The drawing as a sticker for a screen: its width, greys and alphas. None if
/// it cannot be read or does not fit.
pub(crate) fn sticker((width, height): (usize, usize)) -> Option<(Grey, Vec<u8>)> {
    let Ok((art, Some(alpha))) = picture::png_layers(STICKER) else {
        return None;
    };
    let (w, h) = (
        art.width * width / STICKER_FOR,
        art.height * width / STICKER_FOR,
    );
    if w == 0 || h == 0 || w > width || h > height {
        return None;
    }
    if w == art.width {
        return Some((art, alpha));
    }
    let shown = Grey {
        width: art.width,
        height: art.height,
        pixels: alpha,
    };
    let greys = Grey {
        width: w,
        height: h,
        pixels: picture::shrink(&art, w, h),
    };
    Some((greys, picture::shrink(&shown, w, h)))
}

/// One day of the week's bars.
pub(crate) struct Day {
    /// Its weekday, from 0 as [`weekday`] counts.
    pub(crate) weekday: usize,
    /// Of the most read day's height.
    pub(crate) pages: u64,
}

/// The figures of the statistics box.
pub(crate) struct Figures {
    pub(crate) today: u64,
    pub(crate) week: u64,
    /// The pages of the most read day, at least 1.
    pub(crate) most: u64,
    pub(crate) days: Vec<Day>,
}

impl Figures {
    pub(crate) fn of(found: &Overview) -> Figures {
        let most = found.week.iter().map(|d| d.1.pages).max().unwrap_or(0);
        let days = found.week.iter().take(DAYS_A_WEEK);
        Figures {
            today: found.today.pages,
            week: week(found).pages,
            most: most.max(1),
            days: days
                .map(|(date, day)| Day {
                    weekday: weekday(*date),
                    pages: day.pages,
                })
                .collect(),
        }
    }
}
