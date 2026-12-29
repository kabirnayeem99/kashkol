//! Where text is typed: the field, the keyboard and its settings, and what a
//! search has found.

use super::parts::{label_text, ready};
use super::{Build, State};
use crate::canvas::{BLACK, PALE, Rect};
use crate::data::{Action, Data, Key, List, Purpose, Value};
use crate::icons::{self, Icon, Shape};
use crate::keyboard::{self, Board, KeyboardLanguage as Script, Press, Shift};
use crate::size::{self, height, icon, line, space, text as sizes};
use crate::text::Fonts;
use crate::widgets::{Act, Kind, Node, Row, Tail, corner};

/// A search field beside the back arrow: its top.
const BESIDE_TOP: i32 = 100;
/// A field under a title: the room above it, and the word over a password's
/// with its height and size.
const FIELD_ABOVE: i32 = 6;
const LABEL_HIGH: i32 = 50;
const LABEL_PX: i32 = 34;
/// Under the field: a note about what was typed, and the list of what was
/// found.
const NOTE_UNDER: i32 = 12;
const FOUND_UNDER: i32 = 14;
/// What was searched for before: the heading's place and size, the "Clear"
/// link, and the chips. A chip is drawn inside its box, above and below.
const RECENT_DOWN: i32 = 25;
const RECENT_WIDE: i32 = 600;
const CLEAR_FROM_RIGHT: i32 = 180;
const CLEAR: (i32, i32) = (140, 100);
const CHIP_INSIDE: i32 = 12;
const CHIP_WORDS_MOST: i32 = 420;
const CHIP_PAD: i32 = 17;
const CHIP_LEAST: i32 = 92;
const CHIP_LINE: i32 = 96;
const CHIP_HIGH: i32 = 104;
/// In the field: the room before what is typed and after the last button,
/// "Show" of a password, the cross, and the words of an empty field.
const FIELD_LEFT: i32 = 36;
const FIELD_RIGHT: i32 = 12;
const SHOW_WIDE: i32 = 200;
const CROSS: i32 = 48;
const HINT_HIGH: i32 = 44;
const HINT_INSET: i32 = 20;
/// Keys on a dense screen are no larger than at this many dots to an inch for
/// each design pixel.
const LARGEST_KEY_DPI: i32 = 200;
/// The keys: a letter's width, the room between keys and above a row, the
/// board's room above and below, and the wide keys of the bottom row.
const KEY_WIDE: i32 = 101;
const KEY_GAP: i32 = 4;
const BOARD_ABOVE: i32 = 12;
const BOARD_BELOW: i32 = 20;
const SYMBOLS_WIDE: i32 = 150;
const GLOBE_WIDE: i32 = 130;
const SPACE_WIDE: i32 = 544;
const ENTER_WIDE: i32 = 220;
/// The tab that puts the keyboard away, and its room from the right.
const TAB: (i32, i32) = (150, 100);
const TAB_FROM_RIGHT: i32 = 4;
/// The room around the words of the keyboard's own page.
const PAGE_NOTE_PX: i32 = 34;
const PAGE_NOTE_ROOM: i32 = 20;

/// Whether a keyboard language takes part: all do unless switched off.
pub fn language_on(data: &dyn Data, language: Script) -> bool {
    data.get(Key::KeyboardLanguageOn(language.number())) != Value::Bool(false)
}

/// The language a new text field starts in: the last used, but English for
/// passwords and addresses, and only one that is switched on.
pub fn starting_language(data: &dyn Data, purpose: Purpose) -> Script {
    let plain = matches!(purpose, Purpose::Password | Purpose::BookSourceAddress);
    let last = data.get(Key::KeyboardLanguage).int();
    let wanted = if plain {
        Script::English
    } else {
        Script::ALL[last.clamp(0, Script::ALL.len() as i64 - 1) as usize]
    };
    let on = |l: &Script| language_on(data, *l);
    Some(wanted)
        .filter(on)
        .or_else(|| Script::ALL.into_iter().find(on))
        .unwrap_or_default()
}

impl Build<'_> {
    pub(super) fn text_entry(&mut self, purpose: Purpose, state: &State) {
        if purpose == Purpose::Note {
            return self.note_entry(state);
        }
        let (title, enter) = match purpose {
            Purpose::Search | Purpose::BookSourceSearch => ("Search", "Search"),
            Purpose::BookSearch => ("Search in book", "Search"),
            Purpose::Password => ("Password", "Join"),
            Purpose::NetworkName => ("Other network", "OK"),
            Purpose::BookSourceAddress => ("Add a book source", "Save"),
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
            let y = self.scaled(BESIDE_TOP);
            let back = |n: &&mut Node| matches!(n.act, Some(Act::Back));
            if let Some(node) = self.built.fixed.iter_mut().find(back) {
                node.area.y = y;
            }
        }
        let margin = self.scaled(size::MARGIN);
        let field = if beside {
            let x = self.scaled(size::EDGE + height::TOUCH);
            Rect::new(
                x,
                self.scaled(BESIDE_TOP),
                self.screen_width() - x - margin,
                self.scaled(height::TOUCH),
            )
        } else {
            let mut y = self.built.body.y + self.scaled(FIELD_ABOVE);
            if !network.is_empty() {
                let wide = self.screen_width() - 2 * margin;
                let label = Rect::new(margin, y, wide, self.scaled(LABEL_HIGH));
                let kind = label_text("Password", LABEL_PX, 1);
                self.built.fixed.push(Node::new(label, kind));
                y += label.h + self.scaled(space::XS);
            }
            Rect::new(
                margin,
                y,
                self.screen_width() - 2 * margin,
                self.scaled(height::TOUCH),
            )
        };
        self.field(field, purpose, state);
        let note = self.data.get(Key::EntryNote).text();
        if !note.is_empty() {
            let under = field.bottom() + self.scaled(NOTE_UNDER);
            let line = Rect::new(field.x, under, field.w, self.scaled(LABEL_HIGH));
            self.built
                .fixed
                .push(Node::new(line, label_text(note, LABEL_PX, 1)));
        }
        if matches!(purpose, Purpose::Search | Purpose::BookSearch)
            && self.data.get(Key::Entry).text().is_empty()
        {
            let gap = if beside { 0 } else { self.scaled(space::XS) };
            self.past_searches(field.bottom() + gap);
        }
        let above = if state.hidden {
            self.screen_size.height
        } else {
            self.keyboard(state.board, enter, purpose)
        };
        self.built.body = Rect::default();
        if library {
            let top = field.bottom() + self.scaled(FOUND_UNDER);
            self.built.body = Rect::new(0, top, self.screen_width(), (above - top).max(0));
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
        let margin = self.scaled(size::MARGIN);
        let heading = Rect::new(
            margin,
            top + self.scaled(RECENT_DOWN),
            self.scaled(RECENT_WIDE),
            self.scaled(LABEL_HIGH),
        );
        let kind = label_text("Recent searches", sizes::MINOR, 1);
        self.built.fixed.push(Node::new(heading, kind));
        let link = Rect::new(
            self.screen_width() - self.scaled(CLEAR_FROM_RIGHT),
            top,
            self.scaled(CLEAR.0),
            self.scaled(CLEAR.1),
        );
        let clear = Node::new(link, Kind::Link("Clear".into()));
        let clear = clear.act(Act::Do(Action::ForgetSearches));
        self.built.fixed.push(clear);
        let (mut x, mut y) = (margin, top + self.scaled(CLEAR.1 - CHIP_INSIDE));
        for (i, text) in past.into_iter().enumerate() {
            let width = self
                .fonts
                .single(text, self.screen_size.text(sizes::CHIP))
                .width
                .ceil() as i32;
            let width = width.min(self.scaled(CHIP_WORDS_MOST)) + self.scaled(2 * CHIP_PAD);
            let width = width.max(self.scaled(CHIP_LEAST));
            if x + width > self.screen_width() - margin {
                (x, y) = (margin, y + self.scaled(CHIP_LINE));
            }
            let area = Rect::new(x, y, width, self.scaled(CHIP_HIGH));
            let chip = Node::new(area, Kind::Chip(text.into()));
            self.built
                .fixed
                .push(chip.act(Act::Do(Action::SearchPast(i))));
            x += width + self.scaled(space::S);
        }
    }

    /// The box with the text and its cursor, a cross that empties it and, for a
    /// password, "Show".
    fn field(&mut self, area: Rect, purpose: Purpose, state: &State) {
        let frame = Kind::Box {
            radius: self.scaled(corner::BUTTON),
            border: self.scaled(line::RULE).max(1),
            ink: BLACK,
        };
        self.built.fixed.push(Node::new(area, frame));
        let typed = self.data.get(Key::Entry).text();
        let password = purpose == Purpose::Password;
        let search = matches!(
            purpose,
            Purpose::Search | Purpose::BookSourceSearch | Purpose::BookSearch
        );
        // Right-to-left text has the glass at the right and the cross at the left.
        let rtl = self
            .fonts
            .single(typed, self.screen_size.text(sizes::BODY))
            .rtl;
        let turn = |r: Rect| {
            if rtl {
                Rect::new(area.x + area.right() - r.right(), r.y, r.w, r.h)
            } else {
                r
            }
        };
        let mut left = area.x + self.scaled(FIELD_LEFT);
        if search {
            let side = self.scaled(icon::ARROW);
            let at = Rect::new(left, area.y, side, area.h);
            let glass = Kind::Icon(Icon(&icons::SEARCH), side);
            self.built.fixed.push(Node::new(turn(at), glass));
            left = at.right() + self.scaled(icon::GAP);
        }
        let mut right = area.right() - self.scaled(FIELD_RIGHT);
        if password {
            let wide = self.scaled(SHOW_WIDE);
            right -= wide;
            let at = Rect::new(right, area.y, wide, area.h);
            let label = if state.reveal { "Hide" } else { "Show" };
            let kind = Kind::Plain {
                label: label.into(),
                bold: true,
                centred: true,
            };
            let node = Node::new(turn(at), kind).act(Act::Key(Press::Reveal));
            self.built.fixed.push(node);
            let thick = self.scaled(line::RULE).max(1);
            let divider = Rect::new(right - thick, area.y + thick, thick, area.h - 2 * thick);
            self.built
                .fixed
                .push(Node::new(turn(divider), Kind::Fill(PALE)));
            right -= thick;
        }
        if !typed.is_empty() {
            right -= area.h;
            let at = Rect::new(right, area.y, area.h, area.h);
            let cross = Kind::Icon(Icon(&icons::CLOSE), self.scaled(CROSS));
            let node = Node::new(turn(at), cross).act(Act::Key(Press::Clear));
            self.built.fixed.push(node);
        }
        let inner = turn(Rect::new(left, area.y, (right - left).max(1), area.h));
        self.field_text(inner, typed, password, state);
        // With nothing typed, the field says what is searched.
        if purpose == Purpose::BookSearch && typed.is_empty() {
            let high = self.scaled(HINT_HIGH);
            let y = area.y + (area.h - high) / 2;
            let inset = self.scaled(HINT_INSET);
            let at = Rect::new(inner.x + inset, y, inner.w - inset, high);
            let words = Kind::Note {
                text: "Search in book".into(),
                centred: false,
            };
            self.built.fixed.push(Node::new(at, words));
        }
    }

    /// What is typed, in the room the field's signs leave, with its cursor.
    fn field_text(&mut self, inner: Rect, typed: &str, password: bool, state: &State) {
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
        let line = self
            .fonts
            .single(&shown, self.screen_size.text(sizes::BODY));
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
        let edge = self.scaled(line::RULE).max(1);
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
        self.built
            .fixed
            .push(Node::new(inner, kind).act(Act::Cursor));
    }

    /// What the search has found so far.
    pub(super) fn found(&mut self) {
        let d = self.data;
        let count = d.get(Key::FoundCount).count();
        self.list(List::Found, count, height::ROW, |b, i| {
            let d = b.data;
            let title = d.get(Key::FoundTitle(i));
            let act = (title != Value::None).then_some(Act::Do(Action::OpenFound(i)));
            let mut row = Row::new(ready(title));
            row.sub = d.get(Key::FoundNote(i)).text().into();
            row.chevron = true;
            b.row(row, act, height::ROW);
        });
    }

    /// Returns where the keyboard begins.
    pub(super) fn keyboard(&mut self, board: Board, enter: &str, purpose: Purpose) -> i32 {
        let rows = keyboard::rows(board);
        // Keys keep the design's proportions and never outgrow the screen.
        let unit = |v: i32| {
            let fits = v * self.screen_size.width / size::PAGE;
            fits.min(v * self.screen_size.dpi / LARGEST_KEY_DPI)
        };
        let (key, gap) = (unit(KEY_WIDE), unit(KEY_GAP));
        let (height, above) = (self.scaled(height::TOUCH), self.scaled(space::XS));
        let room = self.scaled(BOARD_ABOVE + BOARD_BELOW);
        let total = room + (rows.len() as i32 + 1) * (height + above);
        let mut y = self.screen_size.height - total;
        let board_top = y;
        let thin = self.scaled(line::THIN).max(1);
        let line = Rect::new(0, y, self.screen_width(), thin);
        self.built.fixed.push(Node::new(line, Kind::Fill(BLACK)));
        y += self.scaled(BOARD_ABOVE) + above;
        let cap =
            |label: String, icon: Option<&'static Shape>, small: bool, dark: bool| Kind::Key {
                label,
                icon: icon.map(Icon),
                small,
                dark,
            };
        for row in rows {
            let count = keyboard::keys(row).count() as i32;
            let mut x = (self.screen_width() - count * key - (count - 1) * gap) / 2;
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
                self.built
                    .fixed
                    .push(Node::new(area, cap(label, icon, false, dark)).act(Act::Key(press)));
                x += key + gap;
            }
            y += height + above;
        }
        let symbols = if board.symbols { "ABC" } else { "123" };
        type Spec<'a> = (&'a str, Option<&'static Shape>, i32, Press);
        let mut bottom: Vec<Spec> = vec![(symbols, None, unit(SYMBOLS_WIDE), Press::Symbols)];
        // With one language there is nothing to change to.
        let several = Script::ALL
            .into_iter()
            .filter(|&l| language_on(self.data, l))
            .count()
            > 1;
        let mut space_wide = unit(SPACE_WIDE);
        if several {
            bottom.push(("", Some(&icons::GLOBE), unit(GLOBE_WIDE), Press::Language));
        } else {
            space_wide += unit(GLOBE_WIDE) + gap;
        }
        bottom.extend([
            ("", None, space_wide, Press::Char(' ')),
            (enter, None, unit(ENTER_WIDE), Press::Enter),
        ]);
        let width: i32 = bottom.iter().map(|k| k.2).sum::<i32>() + (bottom.len() as i32 - 1) * gap;
        let mut x = (self.screen_width() - width) / 2;
        for (label, icon, wide, press) in bottom {
            let area = Rect::new(x, y, wide, height);
            let act = match press {
                // In a note it starts a line.
                Press::Enter if purpose == Purpose::Note => Act::Key(Press::Char('\n')),
                Press::Enter => Act::Do(Action::Entered(purpose)),
                press => Act::Key(press),
            };
            let small = press != Press::Char(' ');
            self.built.fixed.push(
                Node::new(area, cap(label.into(), icon, small, press == Press::Enter)).act(act),
            );
            x += wide + gap;
        }
        let (tab_wide, tab_high) = (self.scaled(TAB.0), self.scaled(TAB.1));
        let tab = Rect::new(
            self.screen_width() - tab_wide - self.scaled(TAB_FROM_RIGHT),
            board_top - tab_high,
            tab_wide,
            tab_high + thin,
        );
        let hide = Node::new(tab, Kind::Tab).act(Act::Key(Press::Hide));
        self.built.fixed.push(hide);
        tab.y
    }

    pub(super) fn keyboard_settings(&mut self) {
        self.head("Keyboard", true);
        self.para(
            "Languages the keyboard's language key goes through.",
            PAGE_NOTE_PX,
            false,
            PAGE_NOTE_ROOM,
            PAGE_NOTE_ROOM,
        );
        let on: Vec<bool> = Script::ALL
            .iter()
            .map(|&l| language_on(self.data, l))
            .collect();
        for (language, &shown) in Script::ALL.iter().zip(&on) {
            let mut row = Row::new(language.name());
            row.tail = Tail::Switch(shown);
            // The last one stays.
            let last = shown && on.iter().filter(|&&o| o).count() == 1;
            let key = Key::KeyboardLanguageOn(language.number());
            self.row(row, (!last).then_some(Act::Set(key, !shown)), height::ROW);
        }
    }
}
