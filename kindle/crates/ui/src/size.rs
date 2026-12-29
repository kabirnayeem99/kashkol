//! The one scale of sizes and greys of the interface, in design pixels of
//! 300 ppi. [`ScreenSize::s`](crate::widgets::ScreenSize::s) turns them into
//! the screen's own. Corner radii are in [`corner`](crate::widgets::corner).

/// The greys that lines, fills and words are drawn in.
pub mod grey {
    pub use crate::canvas::{BLACK, DARK, MID, PALE, WHITE};
}

/// Sizes of text.
pub mod text {
    /// Names under pictures and counts.
    pub const SMALL: i32 = 28;
    /// Explanations, captions and chart labels.
    pub const NOTE: i32 = 32;
    /// Words on a chip.
    pub const CHIP: i32 = 34;
    /// Section headings and second lines.
    pub const MINOR: i32 = 36;
    /// Rows, tabs and controls.
    pub const BODY: i32 = 40;
    /// The title of a page, sheet or card.
    pub const TITLE: i32 = 48;
    /// A large number.
    pub const BIG: i32 = 60;

    /// A line of wrapped words is this many times its size high.
    pub const LINE_APART: f32 = 1.35;
    /// The height of a box for one line of words.
    #[must_use]
    pub const fn line(px: i32) -> i32 {
        px + px / 2
    }
}

/// Room between things.
pub mod space {
    pub const XS: i32 = 8;
    pub const S: i32 = 16;
    pub const M: i32 = 24;
    pub const L: i32 = 32;
    pub const XL: i32 = 40;
}

/// Heights and widths that parts share.
pub mod height {
    /// The status line.
    pub const STATUS: i32 = 80;
    /// The title bar of a page.
    pub const TITLE_BAR: i32 = 112;
    /// The least a finger needs: 9 mm.
    pub const TOUCH: i32 = 106;
    /// A row of a list, and a row of tabs.
    pub const ROW: i32 = 110;
    /// A choice of a dialog and a line at the foot.
    pub const BAND: i32 = 116;
}

/// Thickness of lines.
pub mod line {
    /// A thin edge, as of a small square.
    pub const THIN: i32 = 2;
    /// Dividers and the borders of boxes.
    pub const RULE: i32 = 4;
    /// The line under the chosen tab.
    pub const MARK: i32 = 10;
}

/// The width of the design's page.
pub const PAGE: i32 = 1072;
/// The room left and right of a page's own things.
pub const MARGIN: i32 = 60;
/// The width between the margins.
pub const INSIDE: i32 = PAGE - 2 * MARGIN;
/// The room between the screen's edge and a title bar's button.
pub const EDGE: i32 = 18;

/// The sides of icons.
pub mod icon {
    /// Arrows, and the icon of a row.
    pub const ARROW: i32 = 64;
    /// Closing crosses, and the − and + of a stepper.
    pub const CONTROL: i32 = 56;
    /// Over the words of an empty page.
    pub const LARGE: i32 = 128;
    /// Between an icon and the word after it.
    pub const GAP: i32 = 10;

    /// The side of the icon before words `px` high.
    pub const fn beside(px: i32) -> i32 {
        px + super::space::XS
    }
}
