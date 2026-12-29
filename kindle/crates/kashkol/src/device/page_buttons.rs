//! What a press of a page button means. Which devices are read is the
//! Kindle's business; this is only the rule.

use crate::device::model::PageButtons;
use crate::device::touch::RECORD;

/// The keys the buttons send, as Linux numbers them.
pub const KEY_PAGE_UP: u16 = 104;
pub const KEY_PAGE_DOWN: u16 = 109;
pub const KEY_YEN: u16 = 124;
pub const KEY_F23: u16 = 193;
/// A device with this key is never taken for the app alone: the Kindle must
/// still hear its power button.
pub const KEY_POWER: u16 = 116;
/// A device with any of these has page buttons.
pub const KEYS: [u16; 4] = [KEY_PAGE_UP, KEY_PAGE_DOWN, KEY_YEN, KEY_F23];

const EV_KEY: u16 = 1;
/// A key going down; 0 is its release and 2 a repeat while it is held.
const PRESSED: i32 = 1;

/// Whether an input record is a press that goes on (`true`) or back. `turned`
/// is a Kindle held upside down, which swaps the two ends.
pub fn record(buttons: PageButtons, turned: bool, record: &[u8; RECORD]) -> Option<bool> {
    let kind = u16::from_le_bytes([record[8], record[9]]);
    let code = u16::from_le_bytes([record[10], record[11]]);
    let value = i32::from_le_bytes([record[12], record[13], record[14], record[15]]);
    (kind == EV_KEY)
        .then(|| forward(buttons, turned, code, value))
        .flatten()
}

fn forward(buttons: PageButtons, turned: bool, code: u16, value: i32) -> Option<bool> {
    let named = match code {
        KEY_PAGE_UP | KEY_F23 => false,
        KEY_PAGE_DOWN | KEY_YEN => true,
        _ => return None,
    };
    if value != PRESSED {
        return None;
    }
    match buttons {
        PageButtons::None => None,
        PageButtons::AsNamed => Some(named != turned),
        PageButtons::UpperGoesOn => Some(named == turned),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: u16, value: i32) -> [u8; RECORD] {
        let mut bytes = [0; RECORD];
        bytes[8..10].copy_from_slice(&EV_KEY.to_le_bytes());
        bytes[10..12].copy_from_slice(&code.to_le_bytes());
        bytes[12..].copy_from_slice(&value.to_le_bytes());
        bytes
    }

    #[test]
    fn each_layout_and_way_up_turns_its_own_way() {
        use PageButtons::{AsNamed, UpperGoesOn};
        for (buttons, turned, up) in [
            (AsNamed, false, false),
            (AsNamed, true, true),
            (UpperGoesOn, false, true),
            (UpperGoesOn, true, false),
        ] {
            for code in [KEY_PAGE_UP, KEY_F23] {
                assert_eq!(record(buttons, turned, &key(code, 1)), Some(up));
            }
            for code in [KEY_PAGE_DOWN, KEY_YEN] {
                assert_eq!(record(buttons, turned, &key(code, 1)), Some(!up));
            }
        }
    }

    #[test]
    fn only_a_press_of_a_page_key_counts() {
        let named = |bytes| record(PageButtons::AsNamed, false, &bytes);
        for value in [0, 2] {
            assert_eq!(named(key(KEY_PAGE_DOWN, value)), None);
        }
        assert_eq!(named(key(KEY_POWER, 1)), None);
        assert_eq!(named([0; RECORD]), None);
        assert_eq!(record(PageButtons::None, false, &key(KEY_PAGE_UP, 1)), None);
    }
}
