//! Where text is typed: the field, the keyboard and its settings, and what a
//! search has found.

use super::parts::{label_text, ready};
use super::{Build, State};
use crate::canvas::{BLACK, PALE, Rect};
use crate::data::{Action, Data, Key, List, Purpose, Value};
use crate::icons::{self, Icon, Shape};
use crate::keyboard::{self, Board, KeyboardLanguage as Script, Press, Shift};
use crate::text::Fonts;
use crate::widgets::{Act, Kind, Node, Row, Tail, corner};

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
        Script::ALL[last.clamp(0, 2) as usize]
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
            let y = self.scaled(100);
            let back = |n: &&mut Node| matches!(n.act, Some(Act::Back));
            if let Some(node) = self.built.fixed.iter_mut().find(back) {
                node.area.y = y;
            }
        }
        let margin = self.scaled(60);
        let field = if beside {
            let x = self.scaled(18 + 106);
            Rect::new(
                x,
                self.scaled(100),
                self.screen_width() - x - margin,
                self.scaled(106),
            )
        } else {
            let mut y = self.built.body.y + self.scaled(6);
            if !network.is_empty() {
                let label = Rect::new(margin, y, self.screen_width() - 2 * margin, self.scaled(50));
                let kind = label_text("Password", 34, 1);
                self.built.fixed.push(Node::new(label, kind));
                y += label.h + self.scaled(8);
            }
            Rect::new(
                margin,
                y,
                self.screen_width() - 2 * margin,
                self.scaled(106),
            )
        };
        self.field(field, purpose, state);
        let note = self.data.get(Key::EntryNote).text();
        if !note.is_empty() {
            let under = field.bottom() + self.scaled(12);
            let line = Rect::new(field.x, under, field.w, self.scaled(50));
            self.built
                .fixed
                .push(Node::new(line, label_text(note, 34, 1)));
        }
        if matches!(purpose, Purpose::Search | Purpose::BookSearch)
            && self.data.get(Key::Entry).text().is_empty()
        {
            let gap = if beside { 0 } else { self.scaled(8) };
            self.past_searches(field.bottom() + gap);
        }
        let above = if state.hidden {
            self.screen_size.height
        } else {
            self.keyboard(state.board, enter, purpose)
        };
        self.built.body = Rect::default();
        if library {
            let top = field.bottom() + self.scaled(14);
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
        let margin = self.scaled(60);
        let heading = Rect::new(
            margin,
            top + self.scaled(25),
            self.scaled(600),
            self.scaled(50),
        );
        let kind = label_text("Recent searches", 36, 1);
        self.built.fixed.push(Node::new(heading, kind));
        let link = Rect::new(
            self.screen_width() - self.scaled(180),
            top,
            self.scaled(140),
            self.scaled(100),
        );
        let clear = Node::new(link, Kind::Link("Clear".into()));
        let clear = clear.act(Act::Do(Action::ForgetSearches));
        self.built.fixed.push(clear);
        // A chip is drawn 12 inside its box, above and below.
        let (mut x, mut y) = (margin, top + self.scaled(100 - 12));
        for (i, text) in past.into_iter().enumerate() {
            let width = self
                .fonts
                .single(text, self.screen_size.text(34))
                .width
                .ceil() as i32;
            let width = (width.min(self.scaled(420)) + self.scaled(2 * 17)).max(self.scaled(92));
            if x + width > self.screen_width() - margin {
                (x, y) = (margin, y + self.scaled(96));
            }
            let area = Rect::new(x, y, width, self.scaled(104));
            let chip = Node::new(area, Kind::Chip(text.into()));
            self.built
                .fixed
                .push(chip.act(Act::Do(Action::SearchPast(i))));
            x += width + self.scaled(16);
        }
    }

    /// The box with the text and its cursor, a cross that empties it and, for a
    /// password, "Show".
    fn field(&mut self, area: Rect, purpose: Purpose, state: &State) {
        let frame = Kind::Box {
            radius: self.scaled(corner::BUTTON),
            border: self.scaled(4).max(1),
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
        let rtl = self.fonts.single(typed, self.screen_size.text(40)).rtl;
        let turn = |r: Rect| {
            if rtl {
                Rect::new(area.x + area.right() - r.right(), r.y, r.w, r.h)
            } else {
                r
            }
        };
        let mut left = area.x + self.scaled(36);
        if search {
            let side = self.scaled(64);
            let at = Rect::new(left, area.y, side, area.h);
            let glass = Kind::Icon(Icon(&icons::SEARCH), side);
            self.built.fixed.push(Node::new(turn(at), glass));
            left = at.right() + self.scaled(10);
        }
        let mut right = area.right() - self.scaled(12);
        if password {
            let wide = self.scaled(200);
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
            let thick = self.scaled(4).max(1);
            let divider = Rect::new(right - thick, area.y + thick, thick, area.h - 2 * thick);
            self.built
                .fixed
                .push(Node::new(turn(divider), Kind::Fill(PALE)));
            right -= thick;
        }
        if !typed.is_empty() {
            right -= area.h;
            let at = Rect::new(right, area.y, area.h, area.h);
            let cross = Kind::Icon(Icon(&icons::CLOSE), self.scaled(48));
            let node = Node::new(turn(at), cross).act(Act::Key(Press::Clear));
            self.built.fixed.push(node);
        }
        let inner = turn(Rect::new(left, area.y, (right - left).max(1), area.h));
        self.field_text(inner, typed, password, state);
        // With nothing typed, the field says what is searched.
        if purpose == Purpose::BookSearch && typed.is_empty() {
            let high = self.scaled(44);
            let y = area.y + (area.h - high) / 2;
            let at = Rect::new(
                inner.x + self.scaled(20),
                y,
                inner.w - self.scaled(20),
                high,
            );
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
        let line = self.fonts.single(&shown, self.screen_size.text(40));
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
        let edge = self.scaled(4).max(1);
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
    pub(super) fn keyboard(&mut self, board: Board, enter: &str, purpose: Purpose) -> i32 {
        let rows = keyboard::rows(board);
        // Keys keep the design's proportions and never outgrow the screen.
        let unit =
            |v: i32| (v * self.screen_size.width / 1072).min(v * self.screen_size.dpi * 3 / 600);
        let (key, gap) = (unit(101), unit(4));
        let (height, above) = (self.scaled(106), self.scaled(8));
        let total = self.scaled(12 + 20) + (rows.len() as i32 + 1) * (height + above);
        let mut y = self.screen_size.height - total;
        let board_top = y;
        let line = Rect::new(0, y, self.screen_width(), self.scaled(2).max(1));
        self.built.fixed.push(Node::new(line, Kind::Fill(BLACK)));
        y += self.scaled(12) + above;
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
        let (tab_wide, tab_high) = (self.scaled(150), self.scaled(100));
        let tab = Rect::new(
            self.screen_width() - tab_wide - self.scaled(4),
            board_top - tab_high,
            tab_wide,
            tab_high + self.scaled(2).max(1),
        );
        let hide = Node::new(tab, Kind::Tab).act(Act::Key(Press::Hide));
        self.built.fixed.push(hide);
        tab.y
    }

    pub(super) fn keyboard_settings(&mut self) {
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
        for (language, &shown) in Script::ALL.iter().zip(&on) {
            let mut row = Row::new(language.name());
            row.tail = Tail::Switch(shown);
            // The last one stays.
            let last = shown && on.iter().filter(|&&o| o).count() == 1;
            let key = Key::KeyboardLanguageOn(language.number());
            self.row(row, (!last).then_some(Act::Set(key, !shown)), 110);
        }
    }
}
