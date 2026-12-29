//! The library's settings, the choice of its folder and the books not read.

use super::Build;
use super::ScreenId;
use super::parts::{label_text, ready};
use crate::canvas::Rect;
use crate::data::{Action, Key, List, Shows, Value};
use crate::icons::{self, Icon};
use crate::parts::sign;
use crate::widgets::{Act, Kind, Node, Row, row_button};

impl Build<'_> {
    pub(super) fn library(&mut self) {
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
            (2, "Rebuild library", Act::Open(ScreenId::Rebuild)),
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
                let block = self.built.blocks.last_mut().expect("just pushed");
                let (row, height) = (block.nodes[0].area, block.height);
                let at = (row.right(), 0, height - self.screen_size.s(4));
                let cancel = row_button(self.screen_size, self.fonts, "Cancel", None, at);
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
        if failed > 0 && scanning == 0 && d.shows(Shows::Group(ScreenId::Unreadable)) {
            let words = if failed == 1 { "book" } else { "books" };
            let title = format!("{failed} {words} could not be read");
            self.open(&title, "", Act::Open(ScreenId::Unreadable));
        }
    }

    /// The library's view: its name at the left, the choice at the right.
    fn view_row(&mut self) {
        self.row(Row::new("View"), None, 140);
        self.segments(&["Grid", "List"], Key::LibraryView, None, 0, 0);
        let choice = self.built.blocks.pop().expect("just pushed");
        let block = self.built.blocks.last_mut().expect("the row");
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

    pub(super) fn unreadable(&mut self) {
        self.head("Not read", true);
        let d = self.data;
        let count = d.get(Key::FailedCount).count();
        self.list(List::Failed, count, 110, |b, i| {
            let mut row = Row::new(ready(b.data.get(Key::FailedName(i))));
            row.one_line = true;
            b.row(row, None, 110);
        });
    }

    pub(super) fn folder_picker(&mut self) {
        self.head("Books folder", true);
        let d = self.data;
        let margin = self.scaled(50);
        let top = self.built.body.y;
        let path = Rect::new(
            margin,
            top,
            self.screen_width() - 2 * margin,
            self.scaled(80),
        );
        let kind = label_text(d.get(Key::FolderPath).text(), 34, 1);
        self.built.fixed.push(Node::new(path, kind));
        let button = Rect::new(
            margin,
            self.screen_size.height - self.scaled(106 + 30),
            self.screen_width() - 2 * margin,
            self.scaled(106),
        );
        let missing = d.get(Key::FolderMissing).on();
        if !missing {
            let kind = Kind::Button {
                label: "Use this folder".into(),
                filled: true,
                icon: None,
            };
            let mut node = Node::new(button, kind).act(Act::Finish(Action::UseFolder));
            node.icon = sign("Use this folder");
            self.built.fixed.push(node);
        }
        let height = button.y - self.scaled(20) - path.bottom();
        self.built.body = Rect::new(0, path.bottom(), self.screen_width(), height.max(0));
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
}
