//! What a tap does, what is at a point, the rows moved by a screenful, and a
//! book found gone.

use std::path::{Path, PathBuf};

use ui::screens::Page;

use super::layout::{folder_search, menu_area, none_buttons, search_area, strip_area};
use super::menu::SortMenu;
use super::{Chip, LibraryScreen};
use crate::canvas::Rect;
use crate::screens::{Context, Outcome, Place, head_back_area, overlay, settings};
use crate::view::{Filter, Item};

impl LibraryScreen {
    /// Asks for the folder to be read again, once, if `book` is not there.
    pub(super) fn look_again(&mut self, context: &mut Context, book: &Path) {
        if self.gone.as_deref() != Some(book) && !book.is_file() {
            self.gone = Some(book.to_owned());
            context.library.shelf.check(false);
        }
    }

    /// Moves a screenful of rows. False at the end.
    pub(super) fn step(&mut self, context: &Context, down: bool) -> bool {
        let shown = self.shown(context);
        if down {
            if self.top_row + shown.rows(self.top_row, &context.layout) >= shown.heights.len() {
                return false;
            }
            if shown.head {
                // The book being read goes first; the rows stay.
                self.past_head = true;
            } else {
                self.top_row = ui::scroll::down(&shown.heights, shown.view, self.top_row);
            }
        } else if self.top_row == 0 {
            if !self.past_head || shown.current.is_none() {
                return false;
            }
            self.past_head = false;
        } else {
            self.top_row = ui::scroll::up(&shown.heights, shown.view, self.top_row);
        }
        true
    }

    /// The item of the grid at a point.
    pub(super) fn item_at(&self, x: i32, y: i32, context: &Context) -> Option<usize> {
        let layout = context.layout;
        let shown = self.shown(context);
        shown
            .drawn(self.top_row, &layout)
            .enumerate()
            .find(|&(slot, _)| {
                let mut area = shown.cell(self.top_row, slot, &layout);
                if !shown.list {
                    area.h += layout.scale(58);
                }
                area.contains(x, y)
            })
            .map(|(_, at)| shown.items[at])
    }

    /// The book being read, or the one in the grid, at a point.
    pub(super) fn book_at(&self, x: i32, y: i32, context: &Context) -> Option<PathBuf> {
        let shown = self.shown(context);
        let index = match shown.current {
            Some(current) if shown.head && strip_area(&context.layout).contains(x, y) => current,
            _ => Self::book_of(context, self.item_at(x, y, context)?)?,
        };
        context.library.books.get(index).cloned()
    }

    /// A tap on the status line.
    pub(super) fn tap_status(&mut self, x: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        // The clock goes back to the top; the rest is the panel.
        if x < layout.scale(200) && (self.past_head || self.top_row > 0) {
            (self.top_row, self.past_head) = (0, false);
            return self.redraw();
        }
        Outcome::Open(Place::QuickPanel)
    }

    /// A tap on the header: the menu, the way back or the search. `None` if
    /// it was on none of them.
    pub(super) fn tap_header(&mut self, x: i32, y: i32, context: &mut Context) -> Option<Outcome> {
        let layout = context.layout;
        if menu_area(&layout).contains(x, y) {
            return Some(Outcome::Push(Box::new(overlay::open(&layout, Page::Menu))));
        }
        if context.library.shelf.filter.group.is_some() && head_back_area(&layout).contains(x, y) {
            let shelf = &mut context.library.shelf;
            shelf.filter.group = None;
            shelf.arrange();
            return Some(self.redraw());
        }
        let within = !context.library.shelf.filter.folder.as_os_str().is_empty();
        if within && head_back_area(&layout).contains(x, y) {
            let shelf = &mut context.library.shelf;
            shelf.filter.folder.pop();
            shelf.arrange();
            return Some(self.redraw());
        }
        let search = if within {
            folder_search(&layout)
        } else {
            search_area(&layout)
        };
        if search.contains(x, y) && context.library.shelf.filter.group.is_none() {
            return Some(Outcome::Open(Place::Search));
        }
        None
    }

    /// A tap with no books at all.
    pub(super) fn tap_no_books(x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        let [get, computer] = none_buttons(&layout);
        if get.contains(x, y) {
            return Outcome::Open(Place::Calibre);
        }
        if computer.contains(x, y) {
            return Outcome::Push(settings::open_at(context, Page::Usb));
        }
        Outcome::Nothing
    }

    /// A tap on a chip.
    pub(super) fn tap_chip(&mut self, chip: Chip, context: &mut Context) -> Outcome {
        let shelf = &mut context.library.shelf;
        match chip {
            Chip::Category(category) => {
                shelf.filter = Filter {
                    folder: shelf.filter.folder.clone(),
                    category,
                    ..Filter::default()
                };
            }
            Chip::More => return Outcome::Open(Place::Collections),
            Chip::Sort => {
                let button = self.chips.iter().find(|c| c.1 == Chip::Sort);
                let button = button.map_or_else(|| Rect::new(0, 0, 0, 0), |c| c.0);
                return Outcome::Push(Box::new(SortMenu { button }));
            }
        }
        shelf.arrange();
        self.redraw()
    }

    /// A tap on a folder or a group opens it. `None` if it was on neither.
    pub(super) fn tap_tile(&mut self, x: i32, y: i32, context: &mut Context) -> Option<Outcome> {
        if let Some(item) = self.item_at(x, y, context)
            && let Some(Item::Folder { path, .. }) = context.library.shelf.items.get(item)
        {
            context.library.shelf.filter.folder = path.clone();
            context.library.shelf.arrange();
            return Some(self.redraw());
        }
        if let Some(item) = self.item_at(x, y, context)
            && let Some(Item::Group { group, .. }) = context.library.shelf.items.get(item)
        {
            self.before_group = Some((self.top_row, self.past_head));
            context.library.shelf.filter.group = Some(group.clone());
            context.library.shelf.arrange();
            return Some(self.redraw());
        }
        None
    }
}
