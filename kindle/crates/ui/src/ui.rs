//! The open pages, taps and swipes.
//!
//! There is no animation and no timer: every control goes from one state to the
//! next in one step, and long lists move by screenfuls of whole rows. After each change
//! [`Ui::render`] says exactly which rectangles differ, and whether they were
//! and are pure black and white, so that the app can pick the panel's mode.

use crate::canvas::{BLACK, Canvas, Rect};
use crate::quick;
use crate::widgets::row_button_box;
use std::ops::Range;

use crate::data::{Action, Data, Key, List, Value};
pub use crate::draw::{Damage, Refresh, Retained};
use crate::keyboard::{self, KeyboardLanguage as Script, Press, Shift};
use crate::screens::{PageNodes, ScreenId, State, build, language_on, starting_language};
use crate::scroll;
use crate::size::{line, text};
use crate::text::Fonts;
use crate::widgets::{Act, Kind, Node, ScreenSize, corner};

/// What a tap led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Nothing,
    /// Something in the interface changed: call `render`.
    Redraw,
    /// A setting was changed through [`Data::set`]; also call `render`.
    Changed(Key),
    /// For the app to carry out; also call `render`.
    Do(Action),
    /// The last page was closed: draw your own screen again in this area.
    Closed(Rect),
    /// A menu or dialog over your screen gave way to another: draw your screen
    /// again in this area, then call `render`.
    Replaced(Rect),
}

pub struct Ui {
    size: ScreenSize,
    pages: Vec<State>,
    screen: Retained,
    /// Where in the nodes the page on top begins; what is before lies under it.
    floor: usize,
    damage: Vec<Damage>,
    refresh: Refresh,
    wanted: Option<(List, Range<usize>)>,
}

/// A tap at `x` on one of the lights' lines. How bright the light was before it
/// went off, the app itself remembers.
fn quick_tap(tap: quick::Tap, area: Rect, x: i32, data: &mut dyn Data) -> Reply {
    let (key, level) = match tap {
        quick::Tap::LightSwitch if data.get(Key::Light).int() > 0 => (Key::Light, 0),
        quick::Tap::LightSwitch => (Key::Light, data.get(Key::LightMax).int()),
        quick::Tap::Light(most) => (Key::Light, quick::along(area, x, most).into()),
        quick::Tap::Warm(most) => (Key::Warmth, quick::along(area, x, most).into()),
        _ => return Reply::Nothing,
    };
    data.set(key, Value::Int(level));
    Reply::Changed(key)
}

/// A short message over the page: room round its words and from the screen's
/// edges, and its height, more while something is being done.
const TOAST_PAD: i32 = 60;
const TOAST_AWAY: i32 = 30;
const TOAST_HIGH: i32 = 110;
const BUSY_HIGH: i32 = 160;
const TOAST_INSIDE: i32 = 20;
/// How far above the keyboard a tap still means a key.
const KEY_REACH: i32 = 12;
/// How far inside its area a pressed key or control turns over.
const KEY_PRESS: i32 = 2;
const CONTROL_PRESS: i32 = 6;
/// The most letters of a field that is not a note.
const TYPED_MOST: usize = 200;

impl Ui {
    pub fn new(screen_size: ScreenSize) -> Self {
        Ui {
            size: screen_size,
            pages: Vec::new(),
            screen: Retained::default(),
            floor: 0,
            damage: Vec::new(),
            refresh: Refresh::Normal,
            wanted: None,
        }
    }

    pub fn screen_size(&self) -> ScreenSize {
        self.size
    }

    /// The page on top, if the interface is showing anything.
    pub fn page(&self) -> Option<ScreenId> {
        self.pages.last().map(|s| s.page)
    }

    pub fn open(&mut self, page: ScreenId) {
        self.pages.push(State::new(page));
        self.refresh = Refresh::Normal;
    }

    pub fn close_all(&mut self) {
        self.pages.clear();
        self.forget();
    }

    /// Call after anything else has drawn on the canvas.
    pub fn forget(&mut self) {
        self.screen.forget();
        self.floor = 0;
    }

    /// Makes the next picture a flashing one of the whole screen, to clear ghosts.
    pub fn flash(&mut self) {
        self.forget();
        self.refresh = Refresh::Full;
    }

    /// The nodes of the page on top, as last drawn.
    pub fn nodes(&self) -> &[Node] {
        &self.screen.nodes()[self.floor..]
    }

    fn layout(&mut self, at: usize, fonts: &mut Fonts, data: &dyn Data, nodes: &mut Vec<Node>) {
        let size = self.size;
        let state = &mut self.pages[at];
        if let ScreenId::TextEntry(purpose) = state.page
            && !state.ready
        {
            state.board.language = starting_language(data, purpose);
            state.ready = true;
        }
        let PageNodes {
            fixed,
            blocks,
            body,
            over,
            wanted,
            measured,
            counts,
        } = build(size, fonts, data, state);
        for (i, height) in measured {
            if state.heights.len() <= i {
                state.heights.resize(i + 1, 0);
            }
            state.heights[i] = height;
        }
        if wanted.is_some() {
            self.wanted = wanted;
        }
        state.counts = counts;
        nodes.extend(fixed);
        scroll::lay(size, body, blocks, &mut state.top, nodes);
        nodes.extend(over);
    }

    /// The long list on the screen and the rows of it that the last render
    /// asked for.
    pub fn wanted(&self) -> Option<(List, Range<usize>)> {
        self.wanted.clone()
    }

    /// Brings the canvas up to date and says which parts changed.
    pub fn render(&mut self, canvas: &mut Canvas, fonts: &mut Fonts, data: &dyn Data) -> &[Damage] {
        self.damage = Vec::new();
        self.wanted = None;
        let Some(top) = self.page() else {
            self.forget();
            // A screen with nothing on it.
            fonts.start_screen();
            fonts.end_screen();
            return &self.damage;
        };
        fonts.start_screen();
        let mut nodes = Vec::with_capacity(self.screen.nodes().len());
        // A menu or dialog lies over the page it was opened from, if that is one
        // of ours; over the app's own screen it lies over what is on the canvas.
        let count = self.pages.len();
        if top.is_overlay() && count > 1 {
            self.layout(count - 2, fonts, data, &mut nodes);
        }
        self.floor = nodes.len();
        self.layout(count - 1, fonts, data, &mut nodes);
        if !top.is_overlay() {
            for line in [(Key::Busy, true), (Key::Message, false)] {
                self.note(fonts, data, line, &mut nodes);
            }
        }
        self.damage = self
            .screen
            .render(self.size, canvas, fonts, data, nodes, self.refresh);
        fonts.end_screen();
        self.refresh = Refresh::Normal;
        &self.damage
    }

    /// The busy box in the middle, or the message line at the bottom.
    fn note(
        &self,
        fonts: &mut Fonts,
        data: &dyn Data,
        (key, busy): (Key, bool),
        nodes: &mut Vec<Node>,
    ) {
        let text = data.get(key).text();
        if text.is_empty() {
            return;
        }
        let size = self.size;
        let width = fonts.single(text, size.text(text::BODY)).width.ceil() as i32;
        let wide = (width + 2 * size.s(TOAST_PAD)).min(size.width - 2 * size.s(TOAST_AWAY));
        let tall = size.s(if busy { BUSY_HIGH } else { TOAST_HIGH });
        let y = if busy {
            (size.height - tall) / 2
        } else {
            size.height - tall - size.s(TOAST_AWAY)
        };
        let area = Rect::new((size.width - wide) / 2, y, wide, tall);
        let frame = Kind::Box {
            radius: size.s(corner::BOX),
            border: size.s(line::RULE).max(1),
            ink: BLACK,
        };
        nodes.push(Node::new(area, frame));
        let words = Kind::Text {
            text: text.into(),
            px: text::BODY,
            bold: false,
            centred: true,
            lines: 2,
        };
        nodes.push(Node::new(area.inset(size.s(TOAST_INSIDE)), words));
    }

    /// The topmost thing that can be tapped at (`x`, `y`). The gaps of the
    /// keyboard belong to the nearest key.
    fn target(&self, x: i32, y: i32) -> Option<&Node> {
        let hit = self
            .nodes()
            .iter()
            .rev()
            .find(|n| n.act.is_some() && n.area.contains(x, y));
        if hit.is_some() {
            return hit;
        }
        let keys = || {
            self.nodes()
                .iter()
                .filter(|n| matches!(n.kind, Kind::Key { .. }))
        };
        let top = keys().map(|n| n.area.y).min()?;
        if y < top - self.size.s(KEY_REACH) {
            return None;
        }
        keys().min_by_key(|n| {
            let dx = (n.area.x - x).max(x - n.area.right()).max(0);
            let dy = (n.area.y - y).max(y - n.area.bottom()).max(0);
            dx * dx + dy * dy
        })
    }

    /// A finger came down at `from` and lifted at `to`: a tap if both belong to
    /// the same control, so that sliding off a key types nothing. Call it for
    /// every lift, also while the panel is still refreshing.
    pub fn touch(&mut self, from: (i32, i32), to: (i32, i32), data: &mut dyn Data) -> Reply {
        let act = |p: (i32, i32)| self.target(p.0, p.1).map(|n| n.act);
        if act(from) != act(to) {
            return Reply::Nothing;
        }
        self.tap(from.0, from.1, data)
    }

    /// A finger held still. On delete it takes a word: call it again, as often
    /// as the screen follows, while the finger stays, and do not report the lift.
    /// On the language key it lists the languages.
    pub fn long_press(&mut self, x: i32, y: i32, data: &mut dyn Data) -> Reply {
        match self.target(x, y).and_then(|n| n.act) {
            Some(Act::Key(Press::Backspace)) => self.delete(data, keyboard::word_before),
            Some(Act::Key(Press::Language)) => {
                self.open(ScreenId::Languages);
                Reply::Redraw
            }
            _ => Reply::Nothing,
        }
    }

    /// Shows that the control under a finger that has just come down is pressed.
    /// The next `render` takes the mark off again.
    pub fn press(&mut self, canvas: &mut Canvas, x: i32, y: i32) -> Option<Damage> {
        let area = self
            .target(x, y)
            .filter(|n| !matches!(n.kind, Kind::Hit | Kind::Field { .. }))?;
        // A row button's area is taller than what shows of it.
        if let Kind::RowButton { width, .. } = area.kind {
            let (tap, shape) = (area.area, row_button_box(self.size, area.area, width));
            return self.screen.press(canvas, tap, shape);
        }
        let (area, key) = (area.area, matches!(area.kind, Kind::Key { .. }));
        // Rows are too large to flash.
        if area.w > self.size.width / 2 {
            return None;
        }
        // A key turns over whole; its corners stay white.
        let inset = if key { KEY_PRESS } else { CONTROL_PRESS };
        self.screen
            .press(canvas, area, area.inset(self.size.s(inset)))
    }

    pub fn tap(&mut self, x: i32, y: i32, data: &mut dyn Data) -> Reply {
        let Some(node) = self.target(x, y) else {
            return Reply::Nothing;
        };
        let act = node.act.expect("a target");
        let node_area = node.area;
        // The whole-screen "outside" node lies under a dialog's box.
        if act == Act::Back && node.area.w == self.size.width && node.area.h == self.size.height {
            let inside = self
                .nodes()
                .iter()
                .any(|n| matches!(n.kind, Kind::Box { .. }) && n.area.contains(x, y));
            if inside {
                return Reply::Nothing;
            }
        }
        // Where in a field the tap was.
        let place = match &node.kind {
            Kind::Field { stops, .. } => stops
                .iter()
                .min_by_key(|s| (node.area.x + s.0 - x).abs())
                .map(|s| s.1),
            _ => None,
        };
        match act {
            Act::Back => self.back(),
            Act::Open(page) => {
                if matches!(page, ScreenId::TextEntry(_)) {
                    data.set(Key::Entry, Value::Text(""));
                }
                // What is on top gives way to what it leads to.
                let mut replaced = None;
                if self.page().is_some_and(ScreenId::is_overlay) {
                    if self.pages.len() == 1 && page.is_overlay() {
                        replaced = Some(self.covered());
                        self.forget();
                    }
                    self.pages.pop();
                }
                self.open(page);
                replaced.map_or(Reply::Redraw, Reply::Replaced)
            }
            Act::Toggle(key) => {
                let on = data.get(key).on();
                data.set(key, Value::Bool(!on));
                Reply::Changed(key)
            }
            Act::Quick(tap) => quick_tap(tap, node_area, x, data),
            Act::Set(key, on) => {
                data.set(key, Value::Bool(on));
                Reply::Changed(key)
            }
            Act::Choose(key, i) => {
                let value = Value::Int(i as i64);
                if data.get(key) == value {
                    return Reply::Nothing;
                }
                data.set(key, value);
                Reply::Changed(key)
            }
            Act::Step(key, by) => {
                let now = data.get(key).int();
                let most = match key {
                    Key::Warmth => Key::WarmthMax,
                    _ => Key::LightMax,
                };
                let next = (now + by).clamp(0, data.get(most).int().max(0));
                if next == now {
                    return Reply::Nothing;
                }
                data.set(key, Value::Int(next));
                self.refresh = Refresh::Fast;
                Reply::Changed(key)
            }
            Act::Do(action) => {
                // Another folder's list starts at its top.
                if matches!(action, Action::OpenFolder(_) | Action::FolderUp)
                    && let Some(state) = self.pages.last_mut()
                {
                    state.top = 0;
                    state.heights = Vec::new();
                }
                Reply::Do(action)
            }
            Act::Finish(action) => {
                self.back();
                Reply::Do(action)
            }
            Act::Key(press) => self.key(press, data),
            Act::Cursor => {
                if let (Some(state), Some(byte)) = (self.pages.last_mut(), place) {
                    state.cursor = Some(byte);
                    state.hidden = false;
                    state.scrolled = false;
                }
                self.refresh = Refresh::Fast;
                Reply::Redraw
            }
            Act::Language(language) => {
                self.back();
                self.speak(language, data);
                Reply::Changed(Key::KeyboardLanguage)
            }
            Act::Scroll { to } => self.scroll(to),
            // Only on the app's own reading screen.
            Act::Reading(_) => Reply::Nothing,
        }
    }

    /// The part of the screen the page on top has drawn over.
    fn covered(&self) -> Rect {
        self.nodes()
            .iter()
            .filter(|n| n.kind != Kind::Hit)
            .fold(Rect::default(), |all, n| all.union(n.area))
    }

    /// One step back; also for a button that closes what is on top.
    pub fn back(&mut self) -> Reply {
        let covered = self.covered();
        self.pages.pop();
        self.refresh = Refresh::Normal;
        if self.pages.is_empty() {
            self.forget();
            return Reply::Closed(covered);
        }
        Reply::Redraw
    }

    /// Takes the keyboard to `language` and remembers it.
    fn speak(&mut self, language: Script, data: &mut dyn Data) {
        if let Some(state) = self.pages.last_mut() {
            state.board.language = language;
            state.board.shift = Shift::Off;
            state.board.symbols = false;
        }
        data.set(Key::KeyboardLanguage, Value::Int(language.number() as i64));
    }

    /// The entry and the cursor's byte in it.
    fn entry(&self, data: &dyn Data) -> (String, usize) {
        let text = data.get(Key::Entry).text().to_owned();
        let cursor = self.pages.last().and_then(|s| s.cursor);
        let mut cursor = cursor.unwrap_or(text.len()).min(text.len());
        while !text.is_char_boundary(cursor) {
            cursor -= 1;
        }
        (text, cursor)
    }

    fn put(&mut self, text: &str, cursor: usize, data: &mut dyn Data) -> Reply {
        if let Some(state) = self.pages.last_mut() {
            state.cursor = (cursor < text.len()).then_some(cursor);
            state.scrolled = false;
        }
        // New results are shown from the first.
        if let Some(state) = self.pages.last_mut() {
            state.top = 0;
            state.heights = Vec::new();
        }
        data.set(Key::Entry, Value::Text(text));
        self.refresh = Refresh::Fast;
        Reply::Changed(Key::Entry)
    }

    fn delete(&mut self, data: &mut dyn Data, how: fn(&str, usize) -> usize) -> Reply {
        let (mut text, cursor) = self.entry(data);
        let from = cursor - how(&text, cursor);
        if from == cursor {
            return Reply::Nothing;
        }
        text.replace_range(from..cursor, "");
        self.put(&text, from, data)
    }

    fn key(&mut self, press: Press, data: &mut dyn Data) -> Reply {
        let (text, cursor) = self.entry(data);
        let Some(state) = self.pages.last_mut() else {
            return Reply::Nothing;
        };
        self.refresh = Refresh::Fast;
        match press {
            Press::Char(shown) => {
                let most = if state.page == ScreenId::TextEntry(crate::data::Purpose::Note) {
                    crate::screens::NOTE_MOST
                } else {
                    TYPED_MOST
                };
                if text.chars().count() >= most {
                    return Reply::Nothing;
                }
                let c = keyboard::resolve(state.board, shown);
                // One capital, then small letters again.
                if state.board.shift == Shift::Once {
                    state.board.shift = Shift::Off;
                }
                let head = keyboard::normalise(&format!("{}{c}", &text[..cursor]));
                let whole = format!("{head}{}", &text[cursor..]);
                self.put(&whole, head.len(), data)
            }
            Press::Backspace => self.delete(data, keyboard::before),
            Press::Clear => self.put("", 0, data),
            Press::Shift => {
                state.board.shift = state.board.shift.tapped();
                Reply::Redraw
            }
            Press::Symbols => {
                state.board.symbols = !state.board.symbols;
                Reply::Redraw
            }
            Press::Language => {
                let now = state.board.language.number();
                let all = Script::ALL.len();
                let next = (1..=all)
                    .map(|i| Script::ALL[(now + i) % all])
                    .find(|&l| language_on(data, l));
                match next {
                    Some(next) => {
                        self.speak(next, data);
                        Reply::Changed(Key::KeyboardLanguage)
                    }
                    None => Reply::Nothing,
                }
            }
            Press::Hide => {
                state.hidden = true;
                Reply::Redraw
            }
            Press::Reveal => {
                state.reveal = !state.reveal;
                Reply::Redraw
            }
            Press::Enter => Reply::Nothing,
        }
    }

    /// A swipe does what the triangle in its direction does. `dy` is the
    /// finger's travel, negative upwards, and `y` where it began. The panel is
    /// closed by swiping it up.
    pub fn swipe(&mut self, _y: i32, dy: i32) -> Reply {
        if self.page() == Some(ScreenId::Panel) {
            return if dy < 0 { self.back() } else { Reply::Nothing };
        }
        let to = self.nodes().iter().find_map(|n| match (&n.kind, n.act) {
            (Kind::Arrow { up, .. }, Some(Act::Scroll { to })) if *up == (dy > 0) => Some(to),
            _ => None,
        });
        match to {
            Some(to) => self.scroll(to),
            None => Reply::Nothing,
        }
    }

    fn scroll(&mut self, to: usize) -> Reply {
        let Some(state) = self.pages.last_mut() else {
            return Reply::Nothing;
        };
        state.top = to;
        state.note_top.set(to);
        state.scrolled = true;
        self.refresh = Refresh::Normal;
        Reply::Redraw
    }
}
