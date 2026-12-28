//! Every page, built from the data as a list of nodes.

mod about;
mod device;
mod entry;
mod library;
mod network;
mod note;
mod overlay;
mod parts;
mod reading;
pub use entry::{language_on, starting_language};
pub(crate) use note::MOST as NOTE_MOST;
pub use reading::reading_line;

use std::ops::Range;

use crate::canvas::{Rect, WHITE};
use crate::data::{Action, Data, Key, Language, List, Purpose};
use crate::keyboard::{Board, Layout as Script};
use crate::text::Fonts;
use crate::widgets::{Act, Kind, Look, Node};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Settings,
    Wifi,
    ForgetNetwork,
    Ssh,
    Catalogues,
    Catalogue,
    Display,
    ReadingDefaults,
    StatusLine,
    Dictionaries,
    Gestures,
    Sleep,
    SleepPicture,
    TimeSync,
    Usb,
    About,
    Credits,
    /// The list of licence texts.
    Licences,
    /// The licence text of one of [`credits::get`]'s entries.
    Licence(usize),
    /// The fonts to choose from for one language.
    FontList(Language),
    TextEntry(Purpose),
    /// The library's own settings.
    Library,
    FolderPicker,
    /// The files that could not be read.
    Unreadable,
    /// Which keyboard languages take part.
    Keyboard,
    /// "Rebuild library?", on top.
    Rebuild,
    /// The keyboard's languages, on top.
    Languages,
    /// The pull-down panel, on top of whatever is shown.
    Panel,
    /// "Close Kashkol?", on top.
    Exit,
    /// The three-dot menu of the library, on top.
    Menu,
}

impl Page {
    pub fn is_overlay(self) -> bool {
        matches!(
            self,
            Page::Panel
                | Page::Exit
                | Page::Menu
                | Page::Rebuild
                | Page::ForgetNetwork
                | Page::Languages
        )
    }
}

/// Name and what it does.
/// The first is always on; the others have a switch, [`Key::Gesture`].
pub const GESTURES: [(&str, &str); 10] = [
    ("Tap left / right side", "Previous / next page"),
    ("Swipe to turn pages", "Swipe left or right"),
    ("Swipe down from the top", "Quick panel"),
    ("Tap the middle or near the top", "Open the reading toolbar"),
    ("Tap the top-left corner", "Close the book"),
    ("Tap bottom-left corner", "Light"),
    ("Tap bottom-right corner", "Contents"),
    ("Swipe up or down, left edge", "Brighter / dimmer"),
    ("Two fingers swipe down", "Hide the status line"),
    ("Short slanted swipe", "Full refresh"),
];

pub const SLEEP_SCREENS: [&str; 8] = [
    "Reading statistics",
    "Book cover",
    "My pictures",
    "Current page",
    "Kashkol drawing",
    "Drawing over the page",
    "Patterns",
    "Blank",
];

/// A piece of the scrolling part of a page. Its nodes' places are from its top.
pub struct Block {
    pub height: i32,
    pub nodes: Vec<Node>,
}

pub struct Layout {
    /// Drawn first and never scrolled.
    pub fixed: Vec<Node>,
    pub blocks: Vec<Block>,
    pub body: Rect,
    /// Drawn last, over the blocks.
    pub over: Vec<Node>,
    /// The rows of a long list that were built, and their heights.
    pub wanted: Option<(List, Range<usize>)>,
    pub measured: Vec<(usize, u16)>,
    /// The lines of each paragraph of a long text seen so far.
    pub counts: Vec<u16>,
}

pub struct State {
    pub page: Page,
    /// The first visible row of a long page or list.
    pub top: usize,
    pub board: Board,
    /// The board's language has been taken from the data.
    pub ready: bool,
    /// The cursor's byte in the entry; none is at the end.
    pub cursor: Option<usize>,
    /// The keyboard is put away.
    pub hidden: bool,
    /// A password is shown as typed.
    pub reveal: bool,
    /// The heights of the list's rows seen so far; 0 is not seen.
    pub heights: Vec<u16>,
    pub counts: Vec<u16>,
    /// The first line shown of a note.
    pub note_top: std::cell::Cell<usize>,
    /// The note was moved by its scroll bar, away from the cursor.
    pub scrolled: bool,
    /// How wide each word of a note is, as shaping them all at every key
    /// would be slow.
    pub widths: std::cell::RefCell<std::collections::HashMap<String, f32>>,
}

impl State {
    pub fn new(page: Page) -> Self {
        State {
            page,
            top: 0,
            board: Board::default(),
            ready: false,
            cursor: None,
            hidden: false,
            reveal: false,
            heights: Vec::new(),
            counts: Vec::new(),
            note_top: std::cell::Cell::new(0),
            widths: Default::default(),
            scrolled: false,
        }
    }
}

struct Build<'a> {
    look: Look,
    fonts: &'a mut Fonts,
    data: &'a dyn Data,
    layout: Layout,
    /// The width the rows of the body have: less beside a scroll bar.
    wide: i32,
    top: usize,
    known: &'a [u16],
}

pub fn build(look: Look, fonts: &mut Fonts, data: &dyn Data, state: &State) -> Layout {
    let layout = build_at(look, fonts, data, state, look.width);
    let total: i32 = layout.blocks.iter().map(|b| b.height).sum();
    if total <= layout.body.h {
        return layout;
    }
    // Again, leaving the right edge to the scroll bar.
    build_at(look, fonts, data, state, look.width - look.s(100 - 40))
}

fn build_at(look: Look, fonts: &mut Fonts, data: &dyn Data, state: &State, wide: i32) -> Layout {
    let mut b = Build {
        look,
        fonts,
        data,
        layout: Layout {
            fixed: Vec::new(),
            blocks: Vec::new(),
            body: Rect::default(),
            over: Vec::new(),
            wanted: None,
            measured: Vec::new(),
            counts: Vec::new(),
        },
        wide,
        top: state.top,
        known: &state.heights,
    };
    if !state.page.is_overlay() {
        let whole = Rect::new(0, 0, look.width, look.height);
        b.layout.fixed.push(Node::new(whole, Kind::Fill(WHITE)));
    }
    match state.page {
        Page::Settings => b.settings(),
        Page::Wifi => b.wifi(),
        Page::Ssh => b.ssh(),
        Page::Catalogues => b.catalogues(),
        Page::Catalogue => b.catalogue(),
        Page::Display => b.display(),
        Page::ReadingDefaults => b.reading_defaults(),
        Page::FontList(language) => b.font_list(language),
        Page::StatusLine => b.status_line(),
        Page::Dictionaries => b.dictionaries(),
        Page::Gestures => b.gestures(),
        Page::Sleep => b.sleep(),
        Page::SleepPicture => b.sleep_picture(),
        Page::TimeSync => b.time_sync(),
        Page::Usb => b.usb(),
        Page::About => b.about(),
        Page::Credits => b.credits(),
        Page::Licences => b.licences(),
        Page::Licence(i) => b.licence(i, state),
        Page::TextEntry(purpose) => {
            b.text_entry(purpose, state);
            if purpose == Purpose::Search {
                b.found();
            }
        }
        Page::Library => b.library(),
        Page::FolderPicker => b.folder_picker(),
        Page::Unreadable => b.unreadable(),
        Page::Keyboard => b.keyboard_settings(),
        Page::Rebuild => b.dialog(
            "Rebuild library?",
            "Reads every book again. Your places, highlights and statistics are kept.",
            &[
                ("Cancel", true, Act::Back),
                ("Rebuild", false, Act::Finish(Action::RebuildLibrary)),
            ],
        ),
        Page::ForgetNetwork => b.dialog(
            "Forget this network?",
            data.get(Key::PasswordFor).text(),
            &[
                ("Cancel", true, Act::Back),
                ("Forget", false, Act::Finish(Action::ForgetNetwork)),
            ],
        ),
        Page::Languages => {
            let choices: Vec<(&str, bool, Act)> = Script::ALL
                .into_iter()
                .filter(|&l| language_on(data, l))
                .map(|l| (l.name(), false, Act::Language(l)))
                .chain([("Cancel", true, Act::Back)])
                .collect();
            b.dialog("Keyboard language", "", &choices);
        }
        Page::Panel => b.panel(),
        Page::Exit => {
            let mut choices = vec![("Exit to Kindle", true, Act::Do(Action::Exit))];
            if !data.get(Key::NoRestart).on() {
                choices.push(("Restart", true, Act::Do(Action::Restart)));
            }
            choices.push(("Cancel", false, Act::Back));
            b.dialog("Close Kashkol?", "", &choices);
        }
        Page::Menu => b.menu(),
    }
    b.layout
}
