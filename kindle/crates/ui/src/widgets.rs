//! The pieces screens are made of. A screen is a list of [`Node`]s: each has a
//! place, a look and perhaps something to do when tapped. Nodes are compared
//! between two pictures of a screen, and only those that changed are drawn.

mod controls;
mod figures;
mod measure;
mod paint;
mod rows;
mod status;
pub use measure::{
    RowText, excerpt_row, height_of, line_height, row_button, row_button_box, row_text,
};
pub use paint::Painting;

use std::ops::Range;

use crate::canvas::Rect;
use crate::data::{Key, Language};
use crate::icons::Icon;
use crate::keyboard::Press;
use crate::screens::ScreenId;
use crate::text::Style;

/// How round corners are, in the design's pixels.
pub mod corner {
    /// A box over a page: a dialog, menu, sheet or card.
    pub const BOX: i32 = 16;
    /// A button, segment, choice, field or chip.
    pub const BUTTON: i32 = 12;
    /// A small part: a key, or a button in a row or bar.
    pub const SMALL: i32 = 8;
}

/// The density the design is drawn at.
pub(crate) const DESIGN_DPI: i32 = 300;

/// The screen's size and density. Figures are written for 300 ppi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenSize {
    pub width: i32,
    pub height: i32,
    pub dpi: i32,
}

impl ScreenSize {
    pub const PW4: ScreenSize = ScreenSize {
        width: 1072,
        height: 1448,
        dpi: 300,
    };

    pub const fn new(width: i32, height: i32, dpi: i32) -> Self {
        ScreenSize { width, height, dpi }
    }

    /// A length of the design, at this density.
    pub fn s(&self, v: i32) -> i32 {
        (v * self.dpi + DESIGN_DPI / 2) / DESIGN_DPI
    }

    /// Text of the design's size.
    pub fn text(&self, px: i32) -> Style {
        Style::new(px as f32 * self.dpi as f32 / DESIGN_DPI as f32)
    }
}

/// What a tap does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Go on to another page or open something on top of this one.
    Open(ScreenId),
    /// One step back; also closes a dialog, menu or panel.
    Back,
    Toggle(Key),
    Choose(Key, usize),
    Step(Key, i64),
    Do(crate::data::Action),
    Key(Press),
    /// Move a list so that row `to` is first.
    Scroll {
        to: usize,
    },
    /// Do it and close the dialog or page.
    Finish(crate::data::Action),
    Set(Key, bool),
    /// Put the cursor where the tap is.
    Cursor,
    Language(crate::keyboard::KeyboardLanguage),
    /// On the reading toolbar, which the app handles.
    Reading(crate::reading::Tap),
    /// On the quick panel.
    Quick(crate::quick::Tap),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tail {
    None,
    Switch(bool),
    Radio(bool),
    /// A closed lock.
    Lock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    pub sub: String,
    pub value: String,
    pub icon: Option<Icon>,
    pub tail: Tail,
    pub chevron: bool,
    pub bold: bool,
    /// The pale line under it.
    pub rule: bool,
    /// The line under the title and the value are dark grey.
    pub quiet: bool,
    /// Greyed: it cannot be tapped now.
    pub off: bool,
    /// Design pixels kept free at the right for a control of its own.
    pub reserve: i32,
    /// The title is cut to one line.
    pub one_line: bool,
    /// Read from the right: the words end at the right edge and the value
    /// is at the left. For rows without icon, switch, radio or chevron.
    pub rtl: bool,
}

impl Row {
    pub fn new(title: &str) -> Self {
        Row {
            title: title.into(),
            sub: String::new(),
            value: String::new(),
            icon: None,
            tail: Tail::None,
            chevron: false,
            bold: false,
            rule: true,
            off: false,
            quiet: false,
            reserve: 0,
            one_line: false,
            rtl: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusBar {
    pub time: String,
    /// Set in the panel, which shows no handle.
    pub date: Option<String>,
    pub wifi: Icon,
    pub battery: String,
    pub battery_icon: Icon,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingLine {
    pub clock: Option<String>,
    pub percent: Option<i64>,
    pub chapter: Option<String>,
    pub book: Option<String>,
    pub battery: Option<i64>,
    /// Per cent read, for the bar.
    pub bar: Option<i64>,
    /// How far the words stand in from both ends, as the text above does.
    pub inset: i32,
}

/// The cursor of a [`Kind::Field`] that shows none.
pub const NO_CURSOR: i32 = i32::MIN;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Words found in a book, `strong` bytes of it in bold, with where they
    /// stand under them. See [`excerpt_row`] for the height it needs.
    Excerpt {
        text: String,
        strong: Range<usize>,
        place: String,
    },
    /// A plain area of one grey.
    Fill(u8),
    /// A rounded box: white inside, with a border.
    Box {
        radius: i32,
        border: i32,
        ink: u8,
    },
    Text {
        text: String,
        px: i32,
        bold: bool,
        centred: bool,
        lines: usize,
    },
    /// An icon centred in the node.
    Icon(Icon, i32),
    Status(StatusBar),
    Row(Row),
    Segment {
        label: String,
        selected: bool,
        first: bool,
        last: bool,
    },
    Button {
        label: String,
        filled: bool,
        icon: Option<Icon>,
    },
    /// A button with a bold label `px` high: the main action of a screen, or
    /// a small one in a header.
    Strong {
        label: String,
        filled: bool,
        px: i32,
    },
    /// A round button of the quick panel with its name under it.
    Quick {
        icon: Icon,
        label: &'static str,
        /// Filled black, its name bold.
        on: bool,
        /// Its state is not known.
        faint: bool,
    },
    /// Small underlined words that open a page, in the middle of an area a
    /// finger can hit.
    Link(String),
    /// A small button in a row of a list. The node's area is what a finger can
    /// hit, the whole height of the row; the button, `width` pixels wide and
    /// low, is in its middle. Made by [`row_button`].
    RowButton {
        label: String,
        icon: Option<Icon>,
        width: i32,
    },
    /// A choice in a dialog or an entry of a menu.
    Plain {
        label: String,
        bold: bool,
        centred: bool,
    },
    Handle {
        up: bool,
    },
    /// The thumb of a scroll bar: where it starts and ends in the node.
    ScrollBar {
        thumb: (i32, i32),
    },
    /// The triangle above or below a scroll bar; outlined if there is no more.
    Arrow {
        up: bool,
        on: bool,
    },
    /// The text of a field, the cursor in it, and where else it may go.
    Field {
        text: String,
        /// From the node's left to the text's left end.
        start: i32,
        cursor: i32,
        stops: Vec<(i32, usize)>,
    },
    Key {
        label: String,
        /// In place of the label.
        icon: Option<Icon>,
        small: bool,
        dark: bool,
    },
    Cover(usize),
    /// The drawing of the bowl of books.
    Art,
    ReadingLine(ReadingLine),
    /// Draws nothing: only takes taps.
    Hit,
    /// The tab above the keyboard that puts it away.
    Tab,
    /// An icon in one grey.
    Tinted(Icon, i32, u8),
    /// The reading position: a bar with a gap at each chapter's start and an
    /// upright block at the place, 0 to 1000.
    Position {
        at: Option<u16>,
        chapters: std::rc::Rc<[u16]>,
        rtl: bool,
    },
    /// One line of a formatted text; right-to-left lines hug the right edge.
    Rich {
        flat: std::rc::Rc<crate::rich::Flat>,
        range: std::ops::Range<usize>,
        px: i32,
        bold: bool,
        rtl: bool,
    },
    /// A pill with a word in it.
    Chip(String),
    /// The category that is chosen: a filled chip.
    Chosen(String),
    /// How far a book is, over its cover.
    CoverBadge(crate::badges::CoverBadge),
    /// The sheets of a folder; its name or covers are nodes of their own.
    Stack,
    /// One line of the credits: a name in bold, what it is for and, where
    /// there is room, its address at the right.
    Credit {
        name: String,
        line: String,
        address: String,
    },
    /// Small dark grey words that explain the rows by them.
    Note {
        text: String,
        centred: bool,
    },
    /// A font's sample line.
    Sample(Language, usize),
    /// Five stars, filled by halves.
    Stars(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub area: Rect,
    pub kind: Kind,
    pub act: Option<Act>,
    /// Before the words of a button, segment, dialog choice, menu row or line
    /// of text; see [`Node::icon`].
    pub icon: Option<Icon>,
}

impl Node {
    pub fn new(area: Rect, kind: Kind) -> Self {
        Node {
            area,
            kind,
            act: None,
            icon: None,
        }
    }

    /// The icon before the words, after them where they are read from the
    /// right. It is left out where both do not fit, so that no word is cut.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn act(mut self, act: Act) -> Self {
        self.act = Some(act);
        self
    }
}
