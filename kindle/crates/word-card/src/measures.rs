//! The sizes of the card's parts in the design's measure.

use super::STATUS;

/// Between the card's sides and its text.
pub(crate) const MARGIN: i32 = 60;
/// Between the card's edge and an icon to touch at it.
pub(crate) const EDGE: i32 = 18;
/// Between the card's edge and a footer's rule, icon or button.
pub(crate) const FOOT_INSET: i32 = 36;
/// The cross that closes the card.
pub(crate) const CROSS_ICON: i32 = 56;
/// An arrow to the dictionary before or after.
pub(crate) const ARROW_ICON: i32 = 48;
/// The size of all the card's text, the same whatever the book's is: that of
/// a book at its default size, with English x-height 20 pixels at 300 ppi and
/// Bangla letters 26. Its Urdu is as large as a book's too; see
/// [`ui::rich::LARGE_URDU`].
pub(crate) const TEXT_PX: i32 = 40;
/// The names of the tabs, smaller than the text under them.
pub(crate) const TAB_PX: i32 = 34;
/// Room at the right for the scroll bar.
pub(crate) const SCROLL_ROOM: i32 = 100;
pub(crate) const BACK_SIDE: i32 = 106;
pub(crate) const BACK_ICON: i32 = 64;
pub(crate) const BELOW_STATUS: i32 = 16;
pub(crate) const TITLE_GAP: i32 = 10;
/// The line that names the source, under the title.
pub(crate) const SOURCE_TOP: i32 = STATUS + 130;
pub(crate) const SOURCE_HEIGHT: i32 = 60;
pub(crate) const BOTTOM_ROOM: i32 = 40;
/// The bar under the chosen tab.
pub(crate) const TAB_MARK: i32 = 10;
pub(crate) const ART_SIDE: i32 = 128;
pub(crate) const ART_TOP: i32 = 90;
/// Above the line and above the button.
pub(crate) const GAP: i32 = 36;
pub(crate) const LINE_HEIGHT: i32 = 90;
pub(crate) const BUTTON_WIDTH: i32 = 560;
pub(crate) const BUTTON_HEIGHT: i32 = 106;
pub(crate) const TEXT_PAD: i32 = 18;
pub(crate) const ICON_BOX: i32 = 100;
pub(crate) const BOOK_ICON: i32 = 56;
/// The arrows and the number between them.
pub(crate) const PAGER_WIDTH: i32 = 340;
pub(crate) const NAME_GAP: i32 = 12;
/// What the name leaves free on both sides of it.
pub(crate) const NAME_ROOM: i32 = 48;
pub(crate) const MATCH_HEIGHT: i32 = 190;
pub(crate) const LANGUAGE_WIDTH: i32 = 300;
pub(crate) const READ_MORE_WIDTH: i32 = 320;
pub(crate) const READ_MORE_HEIGHT: i32 = 96;
