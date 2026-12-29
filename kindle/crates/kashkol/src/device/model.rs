//! Everything particular to a Kindle model.

/// The model this is made for, as `fbink -e` names it.
const TESTED_CODENAME: &str = "Moonshine";
const TESTED_NAME: &str = "PaperWhite 4";

/// The touchscreen of the Paperwhite 4, preferred when several devices report
/// touches, and where it usually is when none does.
pub const TOUCH_NAME: &str = "goodix-ts";
pub const TOUCH_FALLBACK: &str = "/dev/input/event2";

/// The Paperwhite 4's screen, in pixels
pub const SCREEN_WIDTH: i32 = 1072;
pub const SCREEN_HEIGHT: i32 = 1448;

/// Whether this is the Kindle the app was tried on.
pub fn tested(name: &str, codename: &str, width: i32, height: i32) -> bool {
    (codename == TESTED_CODENAME || name == TESTED_NAME)
        && (width, height) == (SCREEN_WIDTH, SCREEN_HEIGHT)
}
