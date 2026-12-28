//! Every page, built from the data as a list of nodes.

mod note;
pub(crate) use note::MOST as NOTE_MOST;

use std::ops::Range;

use crate::canvas::{BLACK, PALE, Rect, WHITE};
use crate::credits;
use crate::data::{Action, Data, Key, Language, List, Purpose, Shows, UpdateState, Value};
use crate::icons::{self, Icon, Shape};
use crate::keyboard::{self, Board, Layout as Script, Press, Shift};
use crate::quick;
use crate::rich;
use crate::text::Fonts;
use crate::widgets::{
    Act, Kind, Look, Node, ReadingLine, Row, StatusBar, Tail, height_of, row_button, row_text,
};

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

/// The rows of the reading defaults that lead to a font list, each the list's
/// heading too.
const FONT_ROWS: [(&str, Language); 3] = [
    ("English font", Language::English),
    ("Bangla font", Language::Bengali),
    ("Urdu font", Language::Urdu),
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

fn status_bar(data: &dyn Data, date: bool) -> StatusBar {
    let battery = data.get(Key::Battery).int();
    let charging = data.get(Key::Charging).on();
    StatusBar {
        time: data.get(Key::Clock).text().into(),
        date: date.then(|| data.get(Key::Date).text().into()),
        wifi: wifi_icon(data),
        battery: match data.get(Key::Battery) {
            Value::None => String::new(),
            _ => format!("{battery}%"),
        },
        battery_icon: icons::battery(battery, charging),
    }
}

/// Whether a keyboard language takes part: all do unless switched off.
pub fn language_on(data: &dyn Data, layout: Script) -> bool {
    data.get(Key::KeyboardLanguageOn(layout.number())) != Value::Bool(false)
}

/// The language a new text field starts in: the last used, but English for
/// passwords and addresses, and only one that is switched on.
pub fn starting_language(data: &dyn Data, purpose: Purpose) -> Script {
    let plain = matches!(purpose, Purpose::Password | Purpose::CatalogueAddress);
    let last = data.get(Key::KeyboardLanguage).int();
    let wanted = if plain {
        Script::English
    } else {
        Script::ALL[last.clamp(0, 2) as usize]
    };
    let on = |l: &Script| language_on(data, *l);
    Some(wanted)
        .filter(on)
        .or_else(|| Script::ALL.into_iter().find(on))
        .unwrap_or_default()
}

/// The text of a row, or what stands for one that is not ready.
fn ready(value: Value<'_>) -> &str {
    match value {
        Value::None => "…",
        value => value.text(),
    }
}

fn wifi_icon(data: &dyn Data) -> Icon {
    icons::wifi(
        data.get(Key::WifiOn).on(),
        data.get(Key::WifiConnecting).on(),
        data.get(Key::WifiNoInternet).on(),
        data.get(Key::WifiBars).int(),
    )
}

/// What the reading status line shows, after the user's switches.
pub fn reading_line(data: &dyn Data) -> ReadingLine {
    let shown = |key: Key| data.get(key).on();
    let battery = data.get(Key::Battery).int();
    let limit = [20, 30, 40, 100][(data.get(Key::BatteryShownBelow).int().clamp(0, 3)) as usize];
    let percent = data.get(Key::ReadPercent).int();
    ReadingLine {
        clock: shown(Key::ShowClock).then(|| data.get(Key::Clock).text().into()),
        percent: shown(Key::ShowRead).then_some(percent),
        chapter: shown(Key::ShowChapterLeft).then(|| data.get(Key::ChapterLeft).text().into()),
        book: shown(Key::ShowBookLeft).then(|| data.get(Key::BookLeft).text().into()),
        battery: (shown(Key::ShowLowBattery)
            && data.get(Key::Battery) != Value::None
            && battery <= limit)
            .then_some(battery),
        bar: shown(Key::ShowProgressBar).then_some(percent),
        inset: 70,
    }
}

impl Build<'_> {
    fn s(&self, v: i32) -> i32 {
        self.look.s(v)
    }

    /// The screen's width.
    fn w(&self) -> i32 {
        self.look.width
    }

    fn push(&mut self, height: i32, nodes: Vec<Node>) {
        self.layout.blocks.push(Block { height, nodes });
    }

    /// The rows of a long list, after whatever is in the body already. Only
    /// those from the top row to the end of the view are made (and, at the
    /// list's end, those before them that fit too); the others keep a place of
    /// their last known height, or `least`. `make` adds one row.
    fn list(&mut self, list: List, count: usize, least: i32, make: fn(&mut Self, usize)) {
        if count == 0 {
            return;
        }
        let (head, view, least) = (self.layout.blocks.len(), self.layout.body.h, self.s(least));
        let top = self.top.min(head + count - 1);
        let start = top.saturating_sub(head);
        let mut filled: i32 = self.layout.blocks.iter().skip(top).map(|b| b.height).sum();
        for i in 0..count {
            let height = match self.known.get(i) {
                Some(&h) if h > 0 => i32::from(h),
                _ => least,
            };
            self.push(height, Vec::new());
        }
        let build = |b: &mut Self, i: usize| {
            make(b, i);
            let block = b.layout.blocks.pop().expect("a row");
            let height = block.height;
            b.layout.measured.push((i, height.clamp(1, 0xffff) as u16));
            b.layout.blocks[head + i] = block;
            height
        };
        let mut end = start;
        while end < count && filled <= view {
            filled += build(self, end);
            end += 1;
        }
        let mut from = start;
        if end == count {
            while from > 0 && filled <= view {
                from -= 1;
                filled += build(self, from);
            }
        }
        self.layout.wanted = Some((list, from..end));
    }

    /// The top of a full page: the status line if asked, back arrow and title.
    /// The status line, whose touch opens the panel.
    fn head_status(&mut self, area: Rect) {
        let bar = status_bar(self.data, false);
        self.layout.fixed.push(Node::new(area, Kind::Status(bar)));
        let reach = Rect::new(0, 0, self.w(), area.h);
        self.layout
            .fixed
            .push(Node::new(reach, Kind::Hit).act(Act::Open(Page::Panel)));
    }

    fn head(&mut self, title: &str, status: bool) {
        self.head_beside(title, status, 0);
    }

    /// The same, with `room` design pixels left free right of the title.
    fn head_beside(&mut self, title: &str, status: bool, room: i32) {
        let mut y = 0;
        if status {
            let area = Rect::new(0, 0, self.w(), self.s(80));
            let bar = status_bar(self.data, false);
            self.layout.fixed.push(Node::new(area, Kind::Status(bar)));
            // A finger needs more height than the line has: it reaches down
            // beside the back arrow and any button at the right.
            let left = self.s(18 + 106);
            let right = self.w() - self.s(18 + room);
            let reach = Rect::new(left, 0, right - left, self.s(100));
            self.layout
                .fixed
                .push(Node::new(reach, Kind::Hit).act(Act::Open(Page::Panel)));
            y = area.h;
        }
        let side = self.s(106);
        let back = Rect::new(self.s(18), y + self.s(3), side, side);
        let icon = Kind::Icon(Icon(&icons::PREVP), self.s(64));
        self.layout.fixed.push(Node::new(back, icon).act(Act::Back));
        let x = back.right() - self.s(9);
        let title = Node::new(
            Rect::new(x, y, self.w() - x - self.s(24 + room), self.s(112)),
            Kind::Text {
                text: title.into(),
                px: 46,
                bold: true,
                centred: false,
                lines: 1,
            },
        );
        self.layout.fixed.push(title);
        let top = y + self.s(112);
        self.layout.body = Rect::new(0, top, self.w(), self.look.height - top);
    }

    /// A list row, at least `min` design pixels high.
    fn row(&mut self, row: Row, act: Option<Act>, min: i32) {
        let margin = self.s(50);
        let width = self.wide - 2 * margin;
        let text = row_text(self.look, self.fonts, &row, width);
        let inner = (text.title_height + text.sub_height).ceil() as i32 + self.s(24);
        let height = inner.max(self.s(min));
        let area = Rect::new(margin, 0, width, height);
        let mut node = Node::new(area, Kind::Row(row));
        node.act = act;
        self.push(height, vec![node]);
    }

    fn simple(&mut self, title: &str, value: &str, act: Option<Act>) {
        let mut row = Row::new(title);
        row.value = value.into();
        self.row(row, act, 110);
    }

    fn open(&mut self, title: &str, value: &str, act: Act) {
        self.open_at(title, value, act, 110);
    }

    /// The same, in a list of rows of another height.
    fn open_at(&mut self, title: &str, value: &str, act: Act, min: i32) {
        let mut row = Row::new(title);
        row.value = value.into();
        row.chevron = true;
        self.row(row, Some(act), min);
    }

    /// Whether the app has a use for the row of `key`.
    fn has(&self, key: Key) -> bool {
        self.data.shows(Shows::Setting(key))
    }

    fn switch(&mut self, title: &str, sub: &str, key: Key, min: i32) {
        if !self.has(key) {
            return;
        }
        let mut row = Row::new(title);
        row.sub = sub.into();
        row.tail = Tail::Switch(self.data.get(key).on());
        self.row(row, Some(Act::Toggle(key)), min);
    }

    /// A row that only names what is under it.
    fn heading(&mut self, title: &str) {
        let mut row = Row::new(title);
        row.rule = false;
        self.row(row, None, 80);
    }

    /// Text across the page, with room above and below (design pixels).
    fn para(&mut self, text: &str, px: i32, centred: bool, above: i32, below: i32) {
        let margin = if centred { 70 } else { 40 };
        self.para_at(margin, text, px, centred, above, below);
    }

    /// Text that starts where the rows do.
    fn aside(&mut self, text: &str, px: i32, above: i32, below: i32) {
        self.para_at(50, text, px, false, above, below);
    }

    fn para_at(&mut self, margin: i32, text: &str, px: i32, centred: bool, above: i32, below: i32) {
        let margin = self.s(margin);
        let width = self.wide - 2 * margin;
        let style = self.look.text(px);
        let lines = self.fonts.wrap(text, style, width as f32, 8);
        let each = 1.35 * style.px;
        let height = height_of(&lines, each).ceil() as i32;
        let area = Rect::new(margin, self.s(above), width, height);
        let kind = Kind::Text {
            text: text.into(),
            px,
            bold: false,
            centred,
            lines: 8,
        };
        self.push(area.bottom() + self.s(below), vec![Node::new(area, kind)]);
    }

    /// A segmented choice. It takes a second row of the page if too wide.
    fn segments(&mut self, labels: &[&str], key: Key, x: Option<i32>, above: i32, below: i32) {
        let chosen = self.data.get(key).int();
        let style = self.look.text(38);
        let pad = self.s(24);
        let mut widths: Vec<i32> = labels
            .iter()
            .map(|l| (self.fonts.single(l, style).width.ceil() as i32 + 2 * pad).max(self.s(106)))
            .collect();
        let room = self.wide - 2 * self.s(24);
        let mut total: i32 = widths.iter().sum();
        if total > room {
            widths = vec![room / labels.len() as i32; labels.len()];
            total = widths.iter().sum();
        }
        let mut left = x.map_or((self.wide - total) / 2, |x| {
            self.s(x).min(self.wide - total)
        });
        let (top, height) = (self.s(above), self.s(106) + 2 * self.s(4));
        let nodes = labels
            .iter()
            .zip(widths)
            .enumerate()
            .map(|(i, (label, width))| {
                let kind = Kind::Segment {
                    label: (*label).into(),
                    selected: chosen == i as i64,
                    first: i == 0,
                    last: i + 1 == labels.len(),
                };
                let node = Node::new(Rect::new(left, top, width, height), kind);
                left += width;
                node.act(Act::Choose(key, i))
            })
            .collect();
        self.push(top + height + self.s(below), nodes);
    }

    fn button(&mut self, label: &str, filled: bool, width: Option<i32>, act: Act, above: i32) {
        let style = self.look.text(42);
        let width = match width {
            Some(w) => self.s(w),
            None => self.fonts.single(label, style).width.ceil() as i32 + 2 * self.s(38),
        }
        .min(self.wide - 2 * self.s(40));
        let x = if filled {
            (self.wide - width) / 2
        } else {
            self.s(40)
        };
        let area = Rect::new(x, self.s(above), width, self.s(106));
        let kind = Kind::Button {
            label: label.into(),
            filled,
            icon: None,
        };
        self.push(area.bottom(), vec![Node::new(area, kind).act(act)]);
    }

    /// A [`Kind::Link`] in the middle, its area wider than its words.
    fn link(&mut self, label: &str, act: Act, above: i32) {
        let words = self.fonts.single(label, self.look.text(32)).width;
        let width = (words.ceil() as i32 + 2 * self.s(20))
            .max(self.s(90))
            .min(self.wide);
        let area = Rect::new((self.wide - width) / 2, self.s(above), width, self.s(100));
        let node = Node::new(area, Kind::Link(label.into())).act(act);
        self.push(area.bottom(), vec![node]);
    }

    fn art(&mut self, side: i32, above: i32, below: i32) {
        let side = self.s(side);
        let area = Rect::new((self.wide - side) / 2, self.s(above), side, side);
        let mut nodes = vec![Node::new(area, Kind::Art)];
        // The divider with a star under it.
        let y = area.bottom() + self.s(36);
        let (rule, gap, star) = (self.s(110), self.s(20), self.s(48));
        let x = self.wide / 2 - star / 2;
        for at in [x - gap - rule, x + star + gap] {
            let line = Rect::new(at, y, rule, self.s(4).max(1));
            nodes.push(Node::new(line, Kind::Fill(PALE)));
        }
        let area_star = Rect::new(x, y - star / 2, star, star);
        nodes.push(Node::new(area_star, Kind::Icon(Icon(&icons::STAR8), star)));
        self.push(area_star.bottom() + self.s(below), nodes);
    }

    fn settings(&mut self) {
        self.head("Settings", true);
        let on = |b: bool| if b { "On" } else { "Off" };
        let d = self.data;
        let battery = icons::battery(d.get(Key::Battery).int(), false);
        let light = icons::light(d.get(Key::Light).int(), d.get(Key::LightMax).int());
        let folder = d.get(Key::BooksFolder).text();
        let groups: [(&str, Icon, &str, Page); 11] = [
            (
                "Wi-Fi",
                wifi_icon(d),
                on(d.get(Key::WifiOn).on()),
                Page::Wifi,
            ),
            (
                "SSH",
                ssh_icon(d.get(Key::Ssh).on()),
                on(d.get(Key::Ssh).on()),
                Page::Ssh,
            ),
            ("Library", Icon(&icons::BOOKS), folder, Page::Library),
            ("Display", light, "", Page::Display),
            (
                "Reading defaults",
                Icon(&icons::TEXTSIZE),
                "",
                Page::ReadingDefaults,
            ),
            ("Dictionaries", Icon(&icons::BOOK), "", Page::Dictionaries),
            ("Gestures", Icon(&icons::TOUCH), "", Page::Gestures),
            ("Keyboard", Icon(&icons::GLOBE), "", Page::Keyboard),
            ("Sleep and battery", battery, "", Page::Sleep),
            ("Time sync", Icon(&icons::CLOCK), "", Page::TimeSync),
            ("About", Icon(&icons::INFO), "", Page::About),
        ];
        for (title, icon, value, page) in groups {
            if !d.shows(Shows::Group(page)) {
                continue;
            }
            let mut row = Row::new(title);
            row.icon = Some(icon);
            row.value = value.into();
            row.chevron = true;
            self.row(row, Some(Act::Open(page)), 110);
        }
    }

    fn wifi(&mut self) {
        self.head("Wi-Fi", true);
        self.switch("Wi-Fi", "", Key::WifiOn, 110);
        let d = self.data;
        let note = d.get(Key::NetworkNote).text();
        if !note.is_empty() {
            self.aside(note, 34, 20, 20);
        }
        for i in 0..d.get(Key::NetworkCount).count() {
            let mut row = Row::new(d.get(Key::NetworkName(i)).text());
            row.one_line = true;
            row.icon = Some(icons::wifi(
                true,
                false,
                false,
                d.get(Key::NetworkBars(i)).int().max(1),
            ));
            row.value = d.get(Key::NetworkState(i)).text().into();
            row.bold = d.get(Key::NetworkConnected(i)).on();
            if d.get(Key::NetworkLocked(i)).on() {
                row.tail = Tail::Lock;
            }
            self.row(row, Some(Act::Do(Action::OpenNetwork(i))), 110);
        }
        let on = d.get(Key::WifiOn).on();
        if on && d.shows(Shows::Action(Action::ScanNetworks)) {
            let scanning = d.get(Key::NetworkScanning).on();
            let mut again = Row::new("Search again");
            again.icon = Some(Icon(&icons::SEARCH));
            if scanning {
                again.value = "Searching…".into();
            }
            again.off = scanning;
            self.row(again, Some(Act::Do(Action::ScanNetworks)), 110);
        }
        self.switch(
            "Stop searching after 2 minutes",
            "When no known network is near",
            Key::WifiStopSearching,
            110,
        );
        self.switch(
            "Turn Wi-Fi off after use",
            "Saves battery",
            Key::WifiOffAfterUse,
            110,
        );
        let hidden = "Hidden networks are joined in the Kindle's own settings.";
        self.aside(hidden, 32, 20, 10);
        let hint = d.get(Key::NetworkHint).text();
        if !hint.is_empty() {
            self.aside(hint, 32, 10, 20);
        }
    }

    fn ssh(&mut self) {
        self.head("SSH", true);
        let d = self.data;
        self.switch("SSH server", "Off until you turn it on", Key::Ssh, 110);
        let mut login = Row::new("Login");
        login.sub = "Keys only. Passwords are always refused.".into();
        login.value = "Key only".into();
        self.row(login, None, 110);
        self.simple("Port", &d.get(Key::SshPort).int().to_string(), None);
        let mut keys = Row::new("Allowed keys");
        keys.sub = "Read from the authorized_keys file".into();
        let count = d.get(Key::SshKeys).int();
        keys.value = format!("{count} key{}", if count == 1 { "" } else { "s" });
        self.row(keys, None, 110);
        self.switch("Turn off when the app closes", "", Key::SshStopOnExit, 110);
        self.para(
            "Turning SSH on opens only its own port. Turning it off or closing the app closes it.",
            34,
            false,
            30,
            0,
        );
        let address = d.get(Key::SshAddress).text();
        let text = if address.is_empty() {
            "When the server is on, the address to connect to is shown here. Wi-Fi must be on."
                .to_owned()
        } else {
            format!("Connect to {address}")
        };
        self.para(&text, 34, false, 30, 30);
    }

    fn catalogues(&mut self) {
        self.head("Get books", true);
        let d = self.data;
        for i in 0..d.get(Key::CatalogueCount).count() {
            let mut row = Row::new(d.get(Key::CatalogueName(i)).text());
            row.sub = d.get(Key::CatalogueNote(i)).text().into();
            row.chevron = true;
            self.row(row, Some(Act::Do(Action::OpenCatalogue(i))), 110);
        }
        let mut add = Row::new("Add a catalogue…");
        add.icon = Some(Icon(&icons::PLUS));
        self.row(add, Some(Act::Do(Action::AddCatalogue)), 110);
    }

    fn catalogue(&mut self) {
        let d = self.data;
        self.head_beside(d.get(Key::CatalogueTitle).text(), true, 106);
        let search = Act::Open(Page::TextEntry(Purpose::CatalogueSearch));
        let side = self.s(106);
        let x = self.w() - side - self.s(18);
        let area = Rect::new(x, self.s(83), side, side);
        self.layout
            .fixed
            .push(Node::new(area, Kind::Icon(Icon(&icons::SEARCH), self.s(64))).act(search));
        let count = d.get(Key::ResultCount).count();
        self.list(List::Results, count, 190, Self::result);
    }

    fn result(&mut self, i: usize) {
        let d = self.data;
        let side = self.s(106);
        let margin = self.s(50);
        let width = self.wide - 2 * margin;
        let cover = Rect::new(margin, 0, self.s(104), self.s(156));
        let right = margin + width;
        let state = d.get(Key::ResultState(i)).int();
        let wide = match state {
            1 | 2 => self.s(200),
            3 => self.s(240),
            4 => self.s(230),
            _ => self.s(150),
        };
        let x = cover.right() + self.s(28);
        let free = right - wide - self.s(28) - x;
        let mut texts = Vec::new();
        for (text, px, lines) in [
            (ready(d.get(Key::ResultTitle(i))), 40, 2),
            (d.get(Key::ResultNote(i)).text(), 32, 1),
        ] {
            let style = self.look.text(px);
            let shaped = self.fonts.wrap(text, style, free as f32, lines);
            let high = height_of(&shaped, 1.35 * style.px).ceil() as i32;
            texts.push((text, px, lines, high));
        }
        let words: i32 = texts.iter().map(|t| t.3).sum();
        let height = self.s(190).max(words + self.s(32));
        let line = Rect::new(margin, height - self.s(4), width, self.s(4).max(1));
        let mut nodes = vec![Node::new(line, Kind::Fill(PALE))];
        let cover = Rect::new(cover.x, (height - cover.h) / 2, cover.w, cover.h);
        nodes.push(Node::new(cover, Kind::Cover(i)));
        let mut y = (height - words) / 2;
        for (text, px, lines, high) in texts {
            let area = Rect::new(x, y, free, high);
            nodes.push(Node::new(area, label_text(text, px, lines)));
            y += high;
        }
        let place = Rect::new(right - wide, (height - side) / 2, wide, side);
        let fetch = Act::Do(Action::Download(i));
        match state {
            1..=3 => {
                let (icon, label) = match state {
                    1 => (&icons::DLDONE, "Saved".to_owned()),
                    2 => (
                        &icons::DLRUN,
                        format!("{}%", d.get(Key::ResultProgress(i)).int()),
                    ),
                    _ => (&icons::DLWAIT, "Waiting".to_owned()),
                };
                let glyph = self.s(64);
                let at = Rect::new(place.x, place.y, glyph, side);
                nodes.push(Node::new(at, Kind::Icon(Icon(icon), glyph)));
                let free = wide - glyph - self.s(10);
                let text = Rect::new(at.right() + self.s(10), place.y, free, side);
                nodes.push(Node::new(text, label_text(&label, 40, 1)));
            }
            _ => {
                let (label, icon) = if state == 4 {
                    ("Retry", Some(Icon(&icons::DLFAIL)))
                } else {
                    ("Get", None)
                };
                let at = (right, 0, height - self.s(4));
                nodes.push(row_button(self.look, self.fonts, label, icon, at).act(fetch));
            }
        }
        self.push(height, nodes);
    }

    fn display(&mut self) {
        self.head("Display", true);
        if self.has(Key::ScreenRefresh) {
            let mut row = Row::new("Screen refresh");
            row.sub = "Faster may leave faint marks".into();
            row.rule = false;
            self.row(row, None, 140);
            let labels = ["Clean", "Faster"];
            self.segments(&labels, Key::ScreenRefresh, Some(50), 16, 30);
        }
        if self.has(Key::RefreshEvery) {
            let mut row = Row::new("Full page refresh");
            row.sub = "Clears faint marks on the screen".into();
            row.rule = false;
            self.row(row, None, 110);
            let labels = ["Every page", "Every 12", "Chapter only"];
            self.segments(&labels, Key::RefreshEvery, Some(50), 16, 30);
        }
        self.switch(
            "Also refresh at a new chapter",
            "",
            Key::RefreshAtChapter,
            110,
        );
        self.switch(
            "Also refresh pages with pictures",
            "",
            Key::RefreshPictures,
            110,
        );
        self.switch(
            "Swipe on left edge changes light",
            "",
            Key::EdgeSwipeLight,
            110,
        );
    }

    fn reading_defaults(&mut self) {
        self.head("Reading defaults", true);
        let d = self.data;
        for (title, key, language) in [
            ("English books", Key::EnglishLook, Language::English),
            ("বাংলা books", Key::BengaliLook, Language::Bengali),
            ("\u{200e}اردو books", Key::UrduLook, Language::Urdu),
        ] {
            if !self.has(key) {
                continue;
            }
            let act = Act::Do(Action::ReadingFont(language));
            self.open_at(title, d.get(key).text(), act, 100);
        }
        let sub = "Fonts the publisher put in the book";
        self.switch("Use fonts from books", sub, Key::BookFonts, 100);
        if self.has(Key::BookFonts) && d.get(Key::BookFonts).on() {
            self.note("The fonts below are used for books that bring none.", 8, 0);
        }
        for (title, language) in FONT_ROWS {
            if self.has(Key::Font(language)) {
                let value = d.get(Key::Font(language)).text();
                let open = Act::Open(Page::FontList(language));
                self.open_at(title, value, open, 100);
            }
        }
        self.switch("Show close button", "", Key::CloseButton, 100);
        if d.shows(Shows::Group(Page::StatusLine)) {
            let open = Act::Open(Page::StatusLine);
            self.open_at("Status line", "", open, 100);
        }
        if d.shows(Shows::Action(Action::ChangeHighlightStyle)) {
            let act = Act::Do(Action::ChangeHighlightStyle);
            let mut row = Row::new("Highlight style");
            row.value = d.get(Key::HighlightStyle).text().into();
            self.row(row, Some(act), 100);
        }
        self.switch("Hyphenation", "English books", Key::Hyphenation, 100);
        if self.has(Key::Boldness) {
            self.heading("Bold");
            self.segments(&["1", "2", "3", "4", "5"], Key::Boldness, Some(50), 0, 20);
        }
        if self.has(Key::Alignment) {
            self.heading("Alignment");
            let labels = ["Justified", "Left"];
            self.segments(&labels, Key::Alignment, Some(50), 0, 20);
        }
    }

    /// Dark grey words across the page, with room above and below.
    fn note(&mut self, text: &str, above: i32, below: i32) {
        let margin = self.s(50);
        let width = self.wide - 2 * margin;
        let style = self.look.text(32);
        let lines = self.fonts.wrap(text, style, width as f32, 3);
        let height = height_of(&lines, 1.35 * style.px).ceil() as i32;
        let area = Rect::new(margin, self.s(above), width, height);
        let kind = Kind::Note {
            text: text.into(),
            centred: false,
        };
        let node = Node::new(area, kind);
        self.push(area.bottom() + self.s(below), vec![node]);
    }

    fn font_list(&mut self, language: Language) {
        let title = FONT_ROWS.iter().find(|row| row.1 == language);
        self.head(title.map_or("Font", |row| row.0), true);
        let d = self.data;
        let chosen = d.get(Key::FontChosen(language)).int();
        for i in 0..d.get(Key::FontCount(language)).count() {
            let (margin, height) = (self.s(50), self.s(190));
            let width = self.wide - 2 * margin;
            let mut row = Row::new("");
            row.tail = Tail::Radio(chosen == i as i64);
            let area = Rect::new(margin, 0, width, height);
            let act = Act::Choose(Key::FontChosen(language), i);
            // The radio button keeps to the right of the words.
            let free = width - self.s(100);
            let name = d.get(Key::FontName(language, i)).text();
            let name_at = Rect::new(margin, self.s(10), free, self.s(90));
            let sample = Rect::new(margin, self.s(104), free, self.s(76));
            let nodes = vec![
                Node::new(area, Kind::Row(row)).act(act),
                Node::new(name_at, label_text(name, 40, 1)),
                Node::new(sample, Kind::Sample(language, i)),
            ];
            self.push(height, nodes);
        }
        let later =
            "Your own fonts will go in the fonts folder, /mnt/us/fonts, in a later version.";
        self.note(later, 24, 24);
    }

    fn status_line(&mut self) {
        self.head("Status line", false);
        for (title, key) in [
            ("Clock", Key::ShowClock),
            ("Read so far", Key::ShowRead),
            ("Left in chapter", Key::ShowChapterLeft),
            ("Left in book", Key::ShowBookLeft),
            ("Progress bar", Key::ShowProgressBar),
            ("Battery when 40% or less", Key::ShowLowBattery),
        ] {
            self.switch(title, "", key, 110);
        }
        let area = Rect::new(0, self.s(80), self.wide, self.s(110));
        let line = Kind::ReadingLine(reading_line(self.data));
        self.push(area.bottom(), vec![Node::new(area, line)]);
    }

    fn dictionaries(&mut self) {
        self.head("Dictionaries", true);
        self.para(
            "The first one that is on is shown first. A Bengali or Urdu book puts its own dictionary on top.",
            34,
            false,
            20,
            20,
        );
        let d = self.data;
        for i in 0..d.get(Key::DictionaryCount).count() {
            let name = d.get(Key::DictionaryName(i)).text();
            let note = d.get(Key::DictionaryNote(i)).text();
            self.switch(name, note, Key::DictionaryOn(i), 110);
        }
        let title = "Try the base form of a word";
        self.switch(title, "If the tapped word is not found", Key::BaseForm, 110);
    }

    fn gestures(&mut self) {
        self.head("Gestures", true);
        for (i, (title, what)) in GESTURES.iter().enumerate() {
            if !self.data.shows(Shows::Gesture(i)) {
                continue;
            }
            if i == 0 {
                let mut row = Row::new(title);
                row.sub = (*what).into();
                self.row(row, None, 120);
            } else {
                self.switch(title, what, Key::Gesture(i), 120);
            }
        }
    }

    fn sleep(&mut self) {
        self.head("Sleep and battery", true);
        let d = self.data;
        let chosen = d
            .get(Key::SleepScreen)
            .int()
            .clamp(0, SLEEP_SCREENS.len() as i64 - 1) as usize;
        if d.get(Key::SystemSleepScreen).on() {
            self.heading("This Kindle shows its own sleep screen, with ads");
        } else if self.has(Key::SleepScreen) {
            let act = Act::Open(Page::SleepPicture);
            self.open("Sleep screen", SLEEP_SCREENS[chosen], act);
        }
        if self.has(Key::SleepAfter) {
            self.heading("Sleep after");
            let labels = ["5 min", "10 min", "15 min", "30 min"];
            self.segments(&labels, Key::SleepAfter, Some(50), 16, 24);
        }
        if self.has(Key::BatteryShownBelow) {
            self.heading("Show battery when at or below");
            let labels = ["20%", "30%", "40%", "Always"];
            self.segments(&labels, Key::BatteryShownBelow, Some(50), 16, 24);
        }
        self.switch("Warn me at 15%", "", Key::WarnAtLow, 110);
        self.switch("Sleep when the cover closes", "", Key::SleepOnCover, 110);
    }

    fn sleep_picture(&mut self) {
        self.head("Sleep screen", false);
        let d = self.data;
        let chosen = d.get(Key::SleepScreen).int();
        for (i, name) in SLEEP_SCREENS.iter().enumerate() {
            let mut row = Row::new(name);
            row.tail = Tail::Radio(chosen == i as i64);
            self.row(row, Some(Act::Choose(Key::SleepScreen, i)), 106);
        }
        let act = Act::Do(Action::ChoosePicture);
        let name = d.get(Key::PictureName);
        self.open("Choose a picture", name.text(), act);
        let folder = d.get(Key::PictureFolder).text();
        let from = format!("From {folder}");
        self.switch(
            "A different picture each time",
            &from,
            Key::PictureMode,
            106,
        );
        self.switch(
            "Show statistics on the picture",
            "",
            Key::StatsOnPicture,
            106,
        );
        self.switch("Show whole picture", "", Key::WholePicture, 106);
    }

    fn time_sync(&mut self) {
        self.head("Time sync", true);
        let d = self.data;
        self.simple("Time now", d.get(Key::Clock).text(), None);
        self.simple("Date", d.get(Key::Date).text(), None);
        self.switch("Set the clock when Wi-Fi connects", "", Key::SyncClock, 110);
        let zone = Act::Do(Action::ChangeTimeZone);
        self.simple("Time zone", d.get(Key::TimeZone).text(), Some(zone));
        let style = Act::Do(Action::ChangeClockStyle);
        self.simple("Clock style", d.get(Key::ClockStyle).text(), Some(style));
        self.button(
            "Set the time now",
            false,
            None,
            Act::Do(Action::SetTimeNow),
            40,
        );
    }

    fn usb(&mut self) {
        self.head("Connect to computer", true);
        let side = self.s(150);
        let area = Rect::new((self.wide - side) / 2, self.s(60), side, side);
        let icon = Node::new(area, Kind::Icon(Icon(&icons::USB), side));
        self.push(area.bottom() + self.s(40), vec![icon]);
        self.para("USB is paused while Kashkol is open.", 40, true, 0, 0);
        self.para(
            "Kashkol will first close your book and save your place. Then you can use the USB cable.",
            40,
            true,
            30,
            0,
        );
        let act = Act::Do(Action::AllowUsb);
        self.button("Close book and allow USB", true, Some(700), act, 70);
    }

    fn about(&mut self) {
        self.head("About", true);
        self.art(160, 12, 12);
        let d = self.data;
        let version = format!("version {}", d.get(Key::Version).text());
        let row = |title: &str, value: String| {
            let mut row = Row::new(title);
            row.value = value;
            row
        };
        if self.has(Key::Version) {
            match d.get(Key::UpdateState) {
                Value::Int(state) => {
                    let named = format!("Version {}", d.get(Key::Version).text());
                    self.update_rows(&named, state);
                }
                _ => self.row(row("Kashkol", version), None, 96),
            }
        }
        if self.has(Key::StartedWith) {
            let mut started = row("Started with", d.get(Key::StartedWith).text().into());
            started.sub = "Chosen in the KUAL menu".into();
            self.row(started, None, 96);
        }
        for (title, key, value) in [
            ("Device", Key::Device, d.get(Key::Device).text().to_owned()),
            ("Screen", Key::Screen, d.get(Key::Screen).text().to_owned()),
            (
                "Storage free",
                Key::StorageFree,
                d.get(Key::StorageFree).text().to_owned(),
            ),
            ("Books", Key::Books, d.get(Key::Books).int().to_string()),
            (
                "Battery",
                Key::Battery,
                format!("{}%", d.get(Key::Battery).int()),
            ),
        ] {
            let unknown = key == Key::Battery && d.get(key) == Value::None;
            if self.has(key) && !unknown {
                self.row(row(title, value), None, 96);
            }
        }
        if d.get(Key::HasTestPage).on() {
            let open = Act::Do(Action::TestPage);
            self.link("Test page", open, 12);
        }
        if d.shows(Shows::Group(Page::Credits)) {
            let open = Act::Open(Page::Credits);
            self.link("Credits and licences", open, 12);
        }
        // The licence asks that the source can be found from the program.
        let words = Kind::Text {
            text: credits::SOURCE.into(),
            px: 28,
            bold: false,
            centred: true,
            lines: 1,
        };
        let area = Rect::new(0, 0, self.wide, self.s(48));
        self.push(area.bottom(), vec![Node::new(area, words)]);
    }

    /// The app's row on About and, once a check was asked for, the line under
    /// it. Nothing is checked or fetched without a tap.
    fn update_rows(&mut self, version: &str, state: i64) {
        use UpdateState as State;
        let states = [
            State::Idle,
            State::Checking,
            State::Newest,
            State::Available,
            State::Downloading,
            State::Ready,
            State::Failed,
            State::NoInternet,
            State::LowBattery,
            State::DidNotStart,
        ];
        let state = usize::try_from(state).ok().and_then(|i| states.get(i));
        let state = state.copied().unwrap_or(State::Idle);
        let d = self.data;
        let text = |key| d.get(key).text();
        let check = ("Check for update", Action::CheckUpdate);
        let retry = |action| ("Retry", action);
        let (line, buttons): (String, Vec<(&str, Action)>) = match state {
            State::Idle => (String::new(), vec![]),
            State::Checking => ("Checking for an update…".into(), vec![]),
            State::Newest => ("This is the newest version.".into(), vec![check]),
            State::Available => (
                format!(
                    "Version {} is available · {}",
                    text(Key::UpdateVersion),
                    text(Key::UpdateSize)
                ),
                vec![("Download", Action::DownloadUpdate)],
            ),
            State::Downloading => (
                format!(
                    "Downloading version {} · {}%",
                    text(Key::UpdateVersion),
                    d.get(Key::UpdateProgress).int()
                ),
                vec![("Cancel", Action::CancelUpdate)],
            ),
            State::Ready => (
                "Ready. Installs when Kashkol restarts.".into(),
                vec![
                    ("Restart now", Action::RestartNow),
                    ("Later", Action::UpdateLater),
                ],
            ),
            State::Failed => (
                format!("The download failed: {}.", text(Key::UpdateError)),
                vec![retry(Action::DownloadUpdate)],
            ),
            State::NoInternet => (
                "No internet. Connect to Wi-Fi, then try again.".into(),
                vec![retry(Action::CheckUpdate)],
            ),
            State::LowBattery => (
                format!(
                    "Battery {}%. Charge your Kindle first.",
                    d.get(Key::Battery).int()
                ),
                vec![retry(Action::CheckUpdate)],
            ),
            State::DidNotStart => (
                "The update did not start. The earlier version is back.".into(),
                vec![check],
            ),
        };
        let mut first = Row::new("Kashkol");
        first.sub = version.into();
        first.rule = line.is_empty();
        if state == State::Idle {
            first.reserve = 340;
        }
        self.row(first, None, 96);
        if state == State::Idle {
            let block = self.layout.blocks.last_mut().expect("just pushed");
            let (row, height) = (block.nodes[0].area, block.height);
            let at = (row.right(), 0, height - self.look.s(4));
            let button = row_button(self.look, self.fonts, check.0, None, at);
            block.nodes.push(button.act(Act::Do(check.1)));
            return;
        }
        let margin = self.s(50);
        let width = self.wide - 2 * margin;
        let height = self.s(96);
        // The buttons from the right, the words in what they leave.
        let mut nodes = Vec::new();
        let mut right = margin + width;
        for &(label, action) in buttons.iter().rev() {
            let at = (right, 0, height - self.s(4));
            let button = row_button(self.look, self.fonts, label, None, at);
            right = button.area.x - self.s(20);
            nodes.push(button.act(Act::Do(action)));
        }
        let words = Rect::new(margin, 0, right - margin, height - self.s(4));
        nodes.push(Node::new(words, label_text(&line, 32, 2)));
        let mut total = height;
        if state == State::Available && !text(Key::UpdateNews).is_empty() {
            let news = format!("What’s new: {}", text(Key::UpdateNews));
            let style = self.look.text(32);
            let lines = self.fonts.wrap(&news, style, width as f32, 3);
            let high = height_of(&lines, 1.35 * style.px).ceil() as i32;
            let kind = Kind::Note {
                text: news,
                centred: false,
            };
            nodes.push(Node::new(Rect::new(margin, height, width, high), kind));
            total += high + self.s(12);
        }
        let rule = self.s(4).max(1);
        let line = Rect::new(margin, total - rule, width, rule);
        nodes.push(Node::new(line, Kind::Fill(PALE)));
        self.push(total, nodes);
    }

    fn credits(&mut self) {
        self.head("Credits and licences", true);
        let top = self.layout.body.y;
        self.layout.body = Rect::new(0, top, self.w(), self.look.height - top);
        // Rows from 60 to 60 from the edges, narrower beside the scroll bar.
        let x = self.s(60);
        let width = self.wide - x - self.s(48);
        self.credit(&credits::KOREADER, x, width);
        for (heading, entries) in credits::GROUPS {
            let (above, high) = (self.s(20), self.s(56));
            let title = Kind::Text {
                text: heading.into(),
                px: 36,
                bold: true,
                centred: false,
                lines: 1,
            };
            let rule = self.s(4).max(1);
            let title = Node::new(Rect::new(x, above, width, high), title);
            let line = Rect::new(x, above + high, width, rule);
            let nodes = vec![title, Node::new(line, Kind::Fill(BLACK))];
            self.push(above + high + rule, nodes);
            for entry in entries {
                self.credit(entry, x, width);
            }
        }
        let words = Kind::Text {
            text: "Not connected with Amazon".into(),
            px: 28,
            bold: false,
            centred: true,
            lines: 1,
        };
        let above = self.s(24);
        let area = Rect::new(x, above, width, self.s(48));
        self.push(area.bottom(), vec![Node::new(area, words)]);
        self.link("Licences", Act::Open(Page::Licences), 0);
    }

    fn credit(&mut self, entry: &credits::Entry, x: i32, width: i32) {
        let address = entry.url.trim_start_matches("https://");
        let address = address.trim_start_matches("www.").trim_end_matches('/');
        let kind = Kind::Credit {
            name: entry.name.into(),
            line: entry.line.into(),
            address: address.into(),
        };
        let high = self.s(64);
        let node = Node::new(Rect::new(x, 0, width, high), kind);
        self.push(high, vec![node]);
    }

    /// Every licence text, and what the licences ask to be said.
    fn licences(&mut self) {
        self.head("Licences", true);
        let top = self.layout.body.y;
        self.layout.body = Rect::new(0, top, self.w(), self.look.height - top);
        let x = self.s(60);
        let width = self.wide - x - self.s(48);
        for (number, entry) in credits::licensed() {
            let mut row = Row::new(entry.name);
            row.value = entry.licence.into();
            row.quiet = true;
            row.chevron = true;
            let height = self.s(100);
            let mut node = Node::new(Rect::new(x, 0, width, height), Kind::Row(row));
            node.act = Some(Act::Open(Page::Licence(number)));
            self.push(height, vec![node]);
        }
        let style = self.look.text(28);
        let lines = self.fonts.wrap(credits::CLOSING, style, width as f32, 4);
        let high = height_of(&lines, 1.35 * style.px).ceil() as i32 + self.s(8);
        let words = Kind::Text {
            text: credits::CLOSING.into(),
            px: 28,
            bold: false,
            centred: true,
            lines: 4,
        };
        let above = self.s(30);
        let node = Node::new(Rect::new(x, above, width, high), words);
        self.push(high + 2 * above, vec![node]);
    }

    fn licence(&mut self, i: usize, state: &State) {
        let Some(entry) = credits::get(i) else {
            return;
        };
        self.head(entry.name, true);
        let top = self.layout.body.y;
        let view = self.look.height - top;
        self.layout.body = Rect::new(0, top, self.w(), view);
        let text = match self.data.get(Key::LicenceText(i)) {
            Value::Text(text) => text,
            _ => "…",
        };
        // The files are wrapped by hand: a blank line ends a paragraph.
        let paragraphs: Vec<_> = text
            .replace('\r', "")
            .split("\n\n")
            .flat_map(|p| rich::plain(&p.replace('\n', " ")))
            .collect();
        let x = self.s(60);
        let width = self.wide - x - self.s(48);
        let mut counts = state.counts.clone();
        let (blocks, _) = rich::window(
            self.look,
            self.fonts,
            &paragraphs,
            x,
            width,
            &mut counts,
            state.top,
            view,
        );
        self.layout.blocks = blocks;
        self.layout.counts = counts;
    }

    fn text_entry(&mut self, purpose: Purpose, state: &State) {
        if purpose == Purpose::Note {
            return self.note_entry(state);
        }
        let (title, enter) = match purpose {
            Purpose::Search | Purpose::CatalogueSearch => ("Search", "Search"),
            Purpose::BookSearch => ("Search in book", "Search"),
            Purpose::Password => ("Password", "Join"),
            Purpose::NetworkName => ("Other network", "OK"),
            Purpose::CatalogueAddress => ("Add a catalogue", "Save"),
            // Has a page of its own.
            Purpose::Note => ("Note", "Save"),
        };
        let named = self.data.get(Key::ActionName).text();
        let enter = if named.is_empty() { enter } else { named };
        let library = purpose == Purpose::Search;
        // A search of books has its field beside the back arrow, with no title.
        let beside = matches!(purpose, Purpose::Search | Purpose::BookSearch);
        // A password is asked under the network's name.
        let network = match purpose {
            Purpose::Password => self.data.get(Key::PasswordFor).text(),
            _ => "",
        };
        let heading = if network.is_empty() { title } else { network };
        self.head(if beside { "" } else { heading }, true);
        if beside {
            // The arrow comes down to the middle of the field beside it.
            let y = self.s(100);
            let back = |n: &&mut Node| matches!(n.act, Some(Act::Back));
            if let Some(node) = self.layout.fixed.iter_mut().find(back) {
                node.area.y = y;
            }
        }
        let margin = self.s(60);
        let field = if beside {
            let x = self.s(18 + 106);
            Rect::new(x, self.s(100), self.w() - x - margin, self.s(106))
        } else {
            let mut y = self.layout.body.y + self.s(6);
            if !network.is_empty() {
                let label = Rect::new(margin, y, self.w() - 2 * margin, self.s(50));
                let kind = label_text("Password", 34, 1);
                self.layout.fixed.push(Node::new(label, kind));
                y += label.h + self.s(8);
            }
            Rect::new(margin, y, self.w() - 2 * margin, self.s(106))
        };
        self.field(field, purpose, state);
        let note = self.data.get(Key::EntryNote).text();
        if !note.is_empty() {
            let under = field.bottom() + self.s(12);
            let line = Rect::new(field.x, under, field.w, self.s(50));
            self.layout
                .fixed
                .push(Node::new(line, label_text(note, 34, 1)));
        }
        if matches!(purpose, Purpose::Search | Purpose::BookSearch)
            && self.data.get(Key::Entry).text().is_empty()
        {
            let gap = if beside { 0 } else { self.s(8) };
            self.past_searches(field.bottom() + gap);
        }
        let above = if state.hidden {
            self.look.height
        } else {
            self.keyboard(state.board, enter, purpose)
        };
        self.layout.body = Rect::default();
        if library {
            let top = field.bottom() + self.s(14);
            self.layout.body = Rect::new(0, top, self.w(), (above - top).max(0));
        }
    }

    /// What was searched for before, under an empty field: a heading with
    /// "Clear", then a chip for each, over as many lines as they need.
    fn past_searches(&mut self, top: i32) {
        let data = self.data;
        let past: Vec<&str> = (0..)
            .map_while(|i| match data.get(Key::PastSearch(i)) {
                Value::Text(text) => Some(text),
                _ => None,
            })
            .collect();
        if past.is_empty() {
            return;
        }
        let margin = self.s(60);
        let heading = Rect::new(margin, top + self.s(25), self.s(600), self.s(50));
        let kind = label_text("Recent searches", 36, 1);
        self.layout.fixed.push(Node::new(heading, kind));
        let link = Rect::new(self.w() - self.s(180), top, self.s(140), self.s(100));
        let clear = Node::new(link, Kind::Link("Clear".into()));
        let clear = clear.act(Act::Do(Action::ForgetSearches));
        self.layout.fixed.push(clear);
        // A chip is drawn 12 inside its box, above and below.
        let (mut x, mut y) = (margin, top + self.s(100 - 12));
        for (i, text) in past.into_iter().enumerate() {
            let width = self.fonts.single(text, self.look.text(34)).width.ceil() as i32;
            let width = (width.min(self.s(420)) + self.s(2 * 17)).max(self.s(92));
            if x + width > self.w() - margin {
                (x, y) = (margin, y + self.s(96));
            }
            let area = Rect::new(x, y, width, self.s(104));
            let chip = Node::new(area, Kind::Chip(text.into()));
            self.layout
                .fixed
                .push(chip.act(Act::Do(Action::SearchPast(i))));
            x += width + self.s(16);
        }
    }

    /// The box with the text and its cursor, a cross that empties it and, for a
    /// password, "Show".
    fn field(&mut self, area: Rect, purpose: Purpose, state: &State) {
        let frame = Kind::Panel {
            radius: area.h / 2,
            border: self.s(4).max(1),
            ink: BLACK,
        };
        self.layout.fixed.push(Node::new(area, frame));
        let typed = self.data.get(Key::Entry).text();
        let password = purpose == Purpose::Password;
        let search = matches!(
            purpose,
            Purpose::Search | Purpose::CatalogueSearch | Purpose::BookSearch
        );
        // Right-to-left text has the glass at the right and the cross at the left.
        let rtl = self.fonts.single(typed, self.look.text(40)).rtl;
        let turn = |r: Rect| {
            if rtl {
                Rect::new(area.x + area.right() - r.right(), r.y, r.w, r.h)
            } else {
                r
            }
        };
        let mut left = area.x + self.s(36);
        if search {
            let side = self.s(64);
            let at = Rect::new(left, area.y, side, area.h);
            let glass = Kind::Icon(Icon(&icons::SEARCH), side);
            self.layout.fixed.push(Node::new(turn(at), glass));
            left = at.right() + self.s(10);
        }
        let mut right = area.right() - self.s(12);
        if password {
            let wide = self.s(200);
            right -= wide;
            let at = Rect::new(right, area.y, wide, area.h);
            let label = if state.reveal { "Hide" } else { "Show" };
            let kind = Kind::Plain {
                label: label.into(),
                bold: true,
                centred: true,
            };
            let node = Node::new(at, kind).act(Act::Key(Press::Reveal));
            self.layout.fixed.push(node);
            let thick = self.s(4).max(1);
            let divider = Rect::new(right - thick, area.y + thick, thick, area.h - 2 * thick);
            self.layout.fixed.push(Node::new(divider, Kind::Fill(PALE)));
            right -= thick;
        }
        if !typed.is_empty() {
            right -= area.h;
            let at = Rect::new(right, area.y, area.h, area.h);
            let cross = Kind::Icon(Icon(&icons::CLOSE), self.s(48));
            let node = Node::new(turn(at), cross).act(Act::Key(Press::Clear));
            self.layout.fixed.push(node);
        }
        let inner = turn(Rect::new(left, area.y, (right - left).max(1), area.h));
        let cursor = state.cursor.unwrap_or(typed.len()).min(typed.len());
        let cursor = (0..=cursor)
            .rev()
            .find(|&i| typed.is_char_boundary(i))
            .unwrap_or(0);
        // A masked password has a dot for each character.
        let masked = password && !state.reveal;
        let shown = if masked {
            "•".repeat(typed.chars().count())
        } else {
            typed.to_owned()
        };
        let in_shown = |byte: usize| {
            if masked {
                typed[..byte].chars().count() * '•'.len_utf8()
            } else {
                byte
            }
        };
        let line = self.fonts.single(&shown, self.look.text(40));
        let width = line.width.ceil() as i32;
        let mut stops: Vec<(f32, usize)> = Fonts::stops(&shown, &line);
        if masked {
            for stop in &mut stops {
                let chars = stop.1 / '•'.len_utf8();
                stop.1 = typed.char_indices().nth(chars).map_or(typed.len(), |c| c.0);
            }
        }
        let want = in_shown(cursor);
        let at = Fonts::stops(&shown, &line)
            .into_iter()
            .rfind(|s| s.1 <= want)
            .map_or(0.0, |s| s.0)
            .round() as i32;
        let edge = self.s(4).max(1);
        let room = inner.w - 2 * edge;
        // Right-to-left text hugs the right; a long one keeps the cursor in sight.
        let start = if width <= room {
            if line.rtl {
                inner.w - width - edge
            } else {
                edge
            }
        } else {
            (inner.w / 2 - at).clamp(inner.w - width - edge, edge)
        };
        let kind = Kind::Field {
            text: shown,
            start,
            cursor: start + at,
            stops: stops
                .into_iter()
                .map(|s| (start + s.0.round() as i32, s.1))
                .collect(),
        };
        self.layout
            .fixed
            .push(Node::new(inner, kind).act(Act::Cursor));
        // With nothing typed, the field says what is searched.
        if purpose == Purpose::BookSearch && typed.is_empty() {
            let high = self.s(44);
            let y = area.y + (area.h - high) / 2;
            let at = Rect::new(inner.x + self.s(20), y, inner.w - self.s(20), high);
            let words = Kind::Note {
                text: "Search in book".into(),
                centred: false,
            };
            self.layout.fixed.push(Node::new(at, words));
        }
    }

    /// What the search has found so far.
    fn found(&mut self) {
        let d = self.data;
        let count = d.get(Key::FoundCount).count();
        self.list(List::Found, count, 110, |b, i| {
            let d = b.data;
            let title = d.get(Key::FoundTitle(i));
            let act = (title != Value::None).then_some(Act::Do(Action::OpenFound(i)));
            let mut row = Row::new(ready(title));
            row.sub = d.get(Key::FoundNote(i)).text().into();
            row.chevron = true;
            b.row(row, act, 110);
        });
    }

    /// Returns where the keyboard begins.
    fn keyboard(&mut self, board: Board, enter: &str, purpose: Purpose) -> i32 {
        let rows = keyboard::rows(board);
        // Keys keep the design's proportions and never outgrow the screen.
        let unit = |v: i32| (v * self.look.width / 1072).min(v * self.look.dpi * 3 / 600);
        let (key, gap) = (unit(101), unit(4));
        let (height, above) = (self.s(106), self.s(8));
        let total = self.s(12 + 20) + (rows.len() as i32 + 1) * (height + above);
        let mut y = self.look.height - total;
        let board_top = y;
        let line = Rect::new(0, y, self.w(), self.s(2).max(1));
        self.layout.fixed.push(Node::new(line, Kind::Fill(BLACK)));
        y += self.s(12) + above;
        let cap =
            |label: String, icon: Option<&'static Shape>, small: bool, dark: bool| Kind::Key {
                label,
                icon: icon.map(Icon),
                small,
                dark,
            };
        for row in rows {
            let count = keyboard::keys(row).count() as i32;
            let mut x = (self.w() - count * key - (count - 1) * gap) / 2;
            for c in keyboard::keys(row) {
                let area = Rect::new(x, y, key, height);
                let (label, icon, press) = match c {
                    '⇧' => {
                        let icon = if board.shift == Shift::Locked {
                            &icons::SHIFT_LOCKED
                        } else {
                            &icons::SHIFT
                        };
                        (String::new(), Some(icon), Press::Shift)
                    }
                    '⌫' => (String::new(), Some(&icons::BACKSPACE), Press::Backspace),
                    c => (keyboard::label(c), None, Press::Char(c)),
                };
                let dark = press == Press::Shift && board.shift != Shift::Off;
                self.layout
                    .fixed
                    .push(Node::new(area, cap(label, icon, false, dark)).act(Act::Key(press)));
                x += key + gap;
            }
            y += height + above;
        }
        let symbols = if board.symbols { "ABC" } else { "123" };
        type Spec<'a> = (&'a str, Option<&'static Shape>, i32, Press);
        let mut bottom: Vec<Spec> = vec![(symbols, None, unit(150), Press::Symbols)];
        // With one language there is nothing to change to.
        let several = Script::ALL
            .into_iter()
            .filter(|&l| language_on(self.data, l))
            .count()
            > 1;
        let mut space = unit(544);
        if several {
            bottom.push(("", Some(&icons::GLOBE), unit(130), Press::Language));
        } else {
            space += unit(130) + gap;
        }
        bottom.extend([
            ("", None, space, Press::Char(' ')),
            (enter, None, unit(220), Press::Enter),
        ]);
        let width: i32 = bottom.iter().map(|k| k.2).sum::<i32>() + (bottom.len() as i32 - 1) * gap;
        let mut x = (self.w() - width) / 2;
        for (label, icon, wide, press) in bottom {
            let area = Rect::new(x, y, wide, height);
            let act = match press {
                // In a note it starts a line.
                Press::Enter if purpose == Purpose::Note => Act::Key(Press::Char('\n')),
                Press::Enter => Act::Do(Action::Entered(purpose)),
                press => Act::Key(press),
            };
            let small = press != Press::Char(' ');
            self.layout.fixed.push(
                Node::new(area, cap(label.into(), icon, small, press == Press::Enter)).act(act),
            );
            x += wide + gap;
        }
        let (tab_wide, tab_high) = (self.s(150), self.s(100));
        let tab = Rect::new(
            self.w() - tab_wide - self.s(4),
            board_top - tab_high,
            tab_wide,
            tab_high + self.s(2).max(1),
        );
        let hide = Node::new(tab, Kind::Tab).act(Act::Key(Press::Hide));
        self.layout.fixed.push(hide);
        tab.y
    }

    fn library(&mut self) {
        self.head("Library", true);
        let d = self.data;
        let folder = d.get(Key::BooksFolder).text();
        if d.shows(Shows::Action(Action::ChooseFolder)) {
            self.open("Books folder", folder, Act::Do(Action::ChooseFolder));
        } else {
            let mut row = Row::new("Books folder");
            row.sub = folder.into();
            self.row(row, None, 110);
        }
        let scanning = d.get(Key::Scanning).int();
        let done = d.get(Key::ScanDone).int();
        let total = d.get(Key::ScanTotal).int();
        let progress = format!("Reading books: {done} of {total}");
        for (which, title, action) in [
            (1, "Update library", Act::Do(Action::UpdateLibrary)),
            (2, "Rebuild library", Act::Open(Page::Rebuild)),
        ] {
            let what = match action {
                Act::Open(page) => Shows::Group(page),
                _ => Shows::Action(Action::UpdateLibrary),
            };
            if !d.shows(what) {
                continue;
            }
            let mut row = Row::new(title);
            if which == 1 {
                row.sub = d.get(Key::LibraryNote).text().into();
            }
            row.off = scanning != 0 && scanning != which;
            let running = scanning == which;
            if running {
                row.sub = progress.clone();
                row.reserve = 260;
            }
            let act = (scanning == 0).then_some(action);
            self.row(row, act, 110);
            if running {
                let block = self.layout.blocks.last_mut().expect("just pushed");
                let (row, height) = (block.nodes[0].area, block.height);
                let at = (row.right(), 0, height - self.look.s(4));
                let cancel = row_button(self.look, self.fonts, "Cancel", None, at);
                block.nodes.push(cancel.act(Act::Do(Action::CancelScan)));
            }
        }
        if self.has(Key::LibraryView) {
            self.view_row();
            self.switch(
                "Series number",
                "On covers and in the list",
                Key::SeriesNumber,
                110,
            );
            self.switch("Shadow", "Behind covers of the grid", Key::CoverShadow, 110);
            self.switch("Description in list", "", Key::ListDescription, 110);
        }
        let failed = d.get(Key::FailedCount).count();
        if failed > 0 && scanning == 0 && d.shows(Shows::Group(Page::Unreadable)) {
            let words = if failed == 1 { "book" } else { "books" };
            let title = format!("{failed} {words} could not be read");
            self.open(&title, "", Act::Open(Page::Unreadable));
        }
    }

    /// The library's view: its name at the left, the choice at the right.
    fn view_row(&mut self) {
        self.row(Row::new("View"), None, 140);
        self.segments(&["Grid", "List"], Key::LibraryView, None, 0, 0);
        let choice = self.layout.blocks.pop().expect("just pushed");
        let block = self.layout.blocks.last_mut().expect("the row");
        let (row, height) = (block.nodes[0].area, block.height);
        let wide: i32 = choice.nodes.iter().map(|n| n.area.w).sum();
        let mut left = row.right() - wide;
        for mut node in choice.nodes {
            node.area.x = left;
            node.area.y = row.y + (height - node.area.h) / 2;
            left += node.area.w;
            block.nodes.push(node);
        }
    }

    fn unreadable(&mut self) {
        self.head("Not read", true);
        let d = self.data;
        let count = d.get(Key::FailedCount).count();
        self.list(List::Failed, count, 110, |b, i| {
            let mut row = Row::new(ready(b.data.get(Key::FailedName(i))));
            row.one_line = true;
            b.row(row, None, 110);
        });
    }

    fn folder_picker(&mut self) {
        self.head("Books folder", true);
        let d = self.data;
        let margin = self.s(50);
        let top = self.layout.body.y;
        let path = Rect::new(margin, top, self.w() - 2 * margin, self.s(80));
        let kind = label_text(d.get(Key::FolderPath).text(), 34, 1);
        self.layout.fixed.push(Node::new(path, kind));
        let button = Rect::new(
            margin,
            self.look.height - self.s(106 + 30),
            self.w() - 2 * margin,
            self.s(106),
        );
        let missing = d.get(Key::FolderMissing).on();
        if !missing {
            let kind = Kind::Button {
                label: "Use this folder".into(),
                filled: true,
                icon: None,
            };
            let node = Node::new(button, kind).act(Act::Finish(Action::UseFolder));
            self.layout.fixed.push(node);
        }
        let height = button.y - self.s(20) - path.bottom();
        self.layout.body = Rect::new(0, path.bottom(), self.w(), height.max(0));
        if d.get(Key::FolderHasParent).on() {
            let mut up = Row::new("Up one folder");
            up.icon = Some(Icon(&icons::UP));
            self.row(up, Some(Act::Do(Action::FolderUp)), 110);
        }
        let count = d.get(Key::SubfolderCount).count();
        if missing {
            self.para("This folder is missing.", 40, true, 60, 0);
            return;
        }
        self.list(List::Folders, count, 110, |b, i| {
            let d = b.data;
            let name = d.get(Key::SubfolderName(i));
            let act = (name != Value::None).then_some(Act::Do(Action::OpenFolder(i)));
            let mut row = Row::new(ready(name));
            row.icon = Some(Icon(&icons::FOLDER));
            row.one_line = true;
            row.chevron = true;
            if let Value::Int(n) = d.get(Key::SubfolderBooks(i)) {
                row.value = format!("{n} book{}", if n == 1 { "" } else { "s" });
            }
            b.row(row, act, 110);
        });
        if count == 0 {
            self.para("No folders here.", 40, true, 60, 0);
        }
    }

    fn keyboard_settings(&mut self) {
        self.head("Keyboard", true);
        self.para(
            "Languages the keyboard's language key goes through.",
            34,
            false,
            20,
            20,
        );
        let on: Vec<bool> = Script::ALL
            .iter()
            .map(|&l| language_on(self.data, l))
            .collect();
        for (layout, &shown) in Script::ALL.iter().zip(&on) {
            let mut row = Row::new(layout.name());
            row.tail = Tail::Switch(shown);
            // The last one stays.
            let last = shown && on.iter().filter(|&&o| o).count() == 1;
            let key = Key::KeyboardLanguageOn(layout.number());
            self.row(row, (!last).then_some(Act::Set(key, !shown)), 110);
        }
    }

    /// The quick panel, its taps turned into what the pages' controls do.
    fn panel(&mut self) {
        let mut panel = panel_of(self.data);
        if !self.data.shows(Shows::Group(Page::Ssh)) {
            panel.ssh = None;
        }
        if !self.data.shows(Shows::Group(Page::Usb)) {
            panel.usb = None;
        }
        let (w, height) = (self.w(), quick::height(self.look, &panel));
        let mut nodes = quick::panel(self.look, self.fonts, &panel);
        for node in &mut nodes {
            let Some(Act::Quick(tap)) = node.act else {
                continue;
            };
            node.act = match tap {
                quick::Tap::Close => Some(Act::Back),
                quick::Tap::Wifi => Some(Act::Toggle(Key::WifiOn)),
                quick::Tap::Night => Some(Act::Toggle(Key::NightMode)),
                quick::Tap::Ssh => Some(Act::Toggle(Key::Ssh)),
                quick::Tap::Usb => Some(Act::Open(Page::Usb)),
                quick::Tap::Sleep => Some(Act::Do(Action::Sleep)),
                quick::Tap::Settings => Some(Act::Open(Page::Settings)),
                quick::Tap::LightStep(by) => Some(Act::Step(Key::Light, by.into())),
                quick::Tap::WarmStep(by) => Some(Act::Step(Key::Warmth, by.into())),
                quick::Tap::ClearNotice(i) => Some(Act::Do(Action::ClearNotice(i))),
                quick::Tap::ClearAll => Some(Act::Do(Action::ClearNotices)),
                // Where on a bar, the finger tells.
                quick::Tap::Light(_) | quick::Tap::Warm(_) => Some(Act::Quick(tap)),
                quick::Tap::Inside => None,
            };
        }
        if self.data.get(Key::Battery) == Value::None {
            for node in &mut nodes {
                if let Kind::Status(status) = &mut node.kind {
                    status.battery.clear();
                }
            }
        }
        // A tap on the page below closes the panel.
        if height < self.look.height {
            let below = Rect::new(0, height, w, self.look.height - height);
            nodes.push(Node::new(below, Kind::Hit).act(Act::Back));
        }
        self.layout.fixed.extend(nodes);
    }

    /// A box on top of the page: a title and the choices under each other. A
    /// tap outside it goes back.
    fn dialog(&mut self, title: &str, body: &str, choices: &[(&str, bool, Act)]) {
        let w = self.w();
        let wide = self.s(800).min(w - 2 * self.s(20));
        let style = self.look.text(50).bold();
        let lines = self
            .fonts
            .wrap(title, style, (wide - 2 * self.s(50)) as f32, 3);
        let title_height = (lines.len() as f32 * 1.35 * style.px).ceil() as i32;
        let each = self.s(116);
        let small = self.look.text(40);
        let body_lines = self
            .fonts
            .wrap(body, small, (wide - 2 * self.s(60)) as f32, 6);
        let body_height = height_of(&body_lines, 1.35 * small.px).ceil() as i32;
        let height = body_height
            + self.s(30 + 10)
            + title_height
            + self.s(30)
            + choices.len() as i32 * each
            + self.s(30);
        let area = Rect::new(
            (w - wide) / 2,
            self.s(440).min((self.look.height - height) / 2),
            wide,
            height,
        );
        let outside = Node::new(Rect::new(0, 0, w, self.look.height), Kind::Hit);
        self.layout.fixed.push(outside.act(Act::Back));
        let frame = Kind::Panel {
            radius: self.s(36),
            border: self.s(4).max(1),
            ink: BLACK,
        };
        self.layout.fixed.push(Node::new(area, frame));
        let head = Rect::new(
            area.x + self.s(50),
            area.y + self.s(40),
            wide - 2 * self.s(50),
            title_height,
        );
        let kind = Kind::Text {
            text: title.into(),
            px: 50,
            bold: true,
            centred: true,
            lines: 3,
        };
        self.layout.fixed.push(Node::new(head, kind));
        let mut y = head.bottom();
        if !body.is_empty() {
            let inner = wide - 2 * self.s(60);
            let at = Rect::new(area.x + self.s(60), y + self.s(10), inner, body_height);
            let kind = Kind::Text {
                text: body.into(),
                px: 40,
                bold: false,
                centred: true,
                lines: 6,
            };
            self.layout.fixed.push(Node::new(at, kind));
            y = at.bottom();
        }
        y += self.s(30);
        for &(label, bold, act) in choices {
            let at = Rect::new(area.x + self.s(8), y, wide - 2 * self.s(8), each);
            let kind = Kind::Plain {
                label: label.into(),
                bold,
                centred: true,
            };
            self.layout.fixed.push(Node::new(at, kind).act(act));
            y += each;
        }
    }

    fn menu(&mut self) {
        let w = self.w();
        let (wide, each) = (self.s(640).min(w - 2 * self.s(24)), self.s(112));
        let entries = [
            ("Highlights", Act::Do(Action::Highlights)),
            ("Statistics", Act::Do(Action::Statistics)),
            ("Get books", Act::Open(Page::Catalogues)),
            ("Exit Kashkol", Act::Open(Page::Exit)),
        ];
        let area = Rect::new(
            w - self.s(24) - wide,
            self.s(196),
            wide,
            each * 4 + 2 * self.s(4),
        );
        let outside = Node::new(Rect::new(0, 0, w, self.look.height), Kind::Hit);
        self.layout.fixed.push(outside.act(Act::Back));
        let frame = Kind::Panel {
            radius: self.s(36),
            border: self.s(4).max(1),
            ink: BLACK,
        };
        self.layout.fixed.push(Node::new(area, frame));
        let mut y = area.y + self.s(4);
        for (i, (label, act)) in entries.into_iter().enumerate() {
            let at = Rect::new(area.x + self.s(4), y, wide - 2 * self.s(4), each);
            if i > 0 {
                let line = Rect::new(at.x, at.y, at.w, self.s(4).max(1));
                self.layout.over.push(Node::new(line, Kind::Fill(PALE)));
            }
            let kind = Kind::Plain {
                label: label.into(),
                bold: false,
                centred: false,
            };
            self.layout.fixed.push(Node::new(at, kind).act(act));
            y += each;
        }
    }
}

fn ssh_icon(on: bool) -> Icon {
    Icon(if on { &icons::SSHON } else { &icons::SSHOFF })
}

fn label_text(text: &str, px: i32, lines: usize) -> Kind {
    Kind::Text {
        text: text.into(),
        px,
        bold: false,
        centred: false,
        lines,
    }
}

/// What the quick panel shows, from the app's data.
fn panel_of(d: &dyn Data) -> quick::Panel {
    let small = |key| u8::try_from(d.get(key).int().clamp(0, 255)).unwrap_or(0);
    let wifi = if d.get(Key::WifiConnecting).on() {
        quick::Wifi::Connecting
    } else if d.get(Key::WifiFailed).on() {
        quick::Wifi::Failed
    } else if d.get(Key::WifiOn).on() {
        quick::Wifi::Connected {
            bars: small(Key::WifiBars),
            no_internet: d.get(Key::WifiNoInternet).on(),
        }
    } else {
        quick::Wifi::Off
    };
    let toggle = |on| {
        if on {
            quick::Toggle::On
        } else {
            quick::Toggle::Off
        }
    };
    let ssh = if d.get(Key::SshBusy).on() {
        quick::Toggle::Busy
    } else if d.get(Key::SshFailed).on() {
        quick::Toggle::Failed
    } else {
        toggle(d.get(Key::Ssh).on())
    };
    let warm = matches!(d.get(Key::Warmth), Value::Int(_)).then(|| quick::Light {
        level: Some(small(Key::Warmth)),
        max: small(Key::WarmthMax),
    });
    let count = d.get(Key::NoticeCount).count().min(quick::NOTICES);
    let notices = (0..count)
        .map(|i| quick::Notice {
            icon: match d.get(Key::NoticeKind(i)).int() {
                1 => quick::NoticeIcon::Battery,
                2 => quick::NoticeIcon::Books,
                3 => quick::NoticeIcon::Downloaded,
                _ => quick::NoticeIcon::Info,
            },
            text: ready(d.get(Key::NoticeText(i))).into(),
        })
        .collect();
    quick::Panel {
        time: d.get(Key::Clock).text().into(),
        date: d.get(Key::Date).text().into(),
        battery: small(Key::Battery),
        charging: d.get(Key::Charging).on(),
        wifi,
        night: toggle(d.get(Key::NightMode).on()),
        light: quick::Light {
            level: Some(small(Key::Light)),
            max: small(Key::LightMax),
        },
        warm,
        ssh: Some(ssh),
        usb: Some(quick::Toggle::Off),
        notices,
    }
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
