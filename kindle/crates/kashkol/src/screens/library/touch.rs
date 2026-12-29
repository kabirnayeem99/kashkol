//! What a tap does, what is at a point, the rows moved by a screenful, and a
//! book found gone.

use std::path::PathBuf;

use ui::screens::ScreenId;

use super::areas::{folder_search, menu_area, none_buttons, search_area, strip_area};
use super::menu::SortMenu;
use super::{Chip, LibraryScreen};
use crate::canvas::Rect;
use crate::library_filter::{choose_subject, leave_folder, open_folder, open_group};
use crate::screens::{Context, ScreenName, ScreenRequest, head_back_area, overlay, settings};
use crate::view::Item;

/// The title under a cover takes taps too.
const TITLE_UNDER: i32 = 58;
/// The clock at the left of the status line.
const CLOCK_WIDE: i32 = 200;

impl LibraryScreen {
    /// Moves a screenful of rows. False at the end.
    pub(super) fn step(&mut self, context: &Context, down: bool) -> bool {
        let shown = self.shown(context);
        if down {
            if self.top_row + shown.rows(self.top_row, &context.metrics) >= shown.heights.len() {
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

    /// Whether a point is on the row that only shows the tops of its covers.
    pub(super) fn on_peeked(&self, x: i32, y: i32, context: &Context) -> bool {
        let metrics = context.metrics;
        let shown = self.shown(context);
        let first = shown.drawn(self.top_row, &metrics).len();
        let peeked = shown.peeked(self.top_row, &metrics).len();
        (first..first + peeked).any(|slot| shown.cell(self.top_row, slot, &metrics).contains(x, y))
    }

    /// The item of the grid at a point.
    pub(super) fn item_at(&self, x: i32, y: i32, context: &Context) -> Option<usize> {
        let metrics = context.metrics;
        let shown = self.shown(context);
        shown
            .drawn(self.top_row, &metrics)
            .enumerate()
            .find(|&(slot, _)| {
                let mut area = shown.cell(self.top_row, slot, &metrics);
                if !shown.list {
                    area.h += metrics.scale(TITLE_UNDER);
                }
                area.contains(x, y)
            })
            .map(|(_, at)| shown.items[at])
    }

    /// The book being read, or the one in the grid, at a point.
    pub(super) fn book_at(&self, x: i32, y: i32, context: &Context) -> Option<PathBuf> {
        let shown = self.shown(context);
        let index = match shown.current {
            Some(current) if shown.head && strip_area(&context.metrics).contains(x, y) => current,
            _ => Self::book_of(context, self.item_at(x, y, context)?)?,
        };
        context.covers.books.get(index).cloned()
    }

    /// A tap on the status line.
    pub(super) fn tap_status(&mut self, x: i32, context: &mut Context) -> ScreenRequest {
        let metrics = context.metrics;
        // The clock goes back to the top; the rest is the panel.
        if x < metrics.scale(CLOCK_WIDE) && (self.past_head || self.top_row > 0) {
            (self.top_row, self.past_head) = (0, false);
            return self.redraw();
        }
        ScreenRequest::Open(ScreenName::QuickPanel)
    }

    /// A tap on the header: the menu, the way back or the search. `None` if
    /// it was on none of them.
    pub(super) fn tap_header(
        &mut self,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        let metrics = context.metrics;
        if menu_area(&metrics).contains(x, y) {
            return Some(ScreenRequest::Push(Box::new(overlay::open(
                &metrics,
                ScreenId::Menu,
            ))));
        }
        if context.covers.library.filter.group.is_some() && head_back_area(&metrics).contains(x, y)
        {
            open_group(&mut context.covers.library, None);
            return Some(self.redraw());
        }
        let within = !context.covers.library.filter.folder.as_os_str().is_empty();
        if within && head_back_area(&metrics).contains(x, y) {
            leave_folder(&mut context.covers.library);
            return Some(self.redraw());
        }
        let search = if within {
            folder_search(&metrics)
        } else {
            search_area(&metrics)
        };
        if search.contains(x, y) && context.covers.library.filter.group.is_none() {
            return Some(ScreenRequest::Open(ScreenName::Search));
        }
        None
    }

    /// A tap with no books at all.
    pub(super) fn tap_no_books(x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let metrics = context.metrics;
        let [get, computer] = none_buttons(&metrics);
        if get.contains(x, y) {
            return ScreenRequest::Open(ScreenName::Calibre);
        }
        if computer.contains(x, y) {
            return ScreenRequest::Push(settings::open_at(context, ScreenId::Usb));
        }
        ScreenRequest::Nothing
    }

    /// A tap on a chip.
    pub(super) fn tap_chip(&mut self, chip: Chip, context: &mut Context) -> ScreenRequest {
        let library = &mut context.covers.library;
        match chip {
            Chip::Subject(subject) => choose_subject(library, subject),
            Chip::More => return ScreenRequest::Open(ScreenName::Collections),
            Chip::Sort => {
                let button = self.chips.iter().find(|c| c.1 == Chip::Sort);
                let button = button.map_or_else(|| Rect::new(0, 0, 0, 0), |c| c.0);
                return ScreenRequest::Push(Box::new(SortMenu { button }));
            }
        }
        self.redraw()
    }

    /// A tap on a folder or a group opens it. `None` if it was on neither.
    pub(super) fn tap_tile(
        &mut self,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        if let Some(item) = self.item_at(x, y, context)
            && let Some(Item::Folder { path, .. }) = context.covers.library.items.get(item)
        {
            let path = path.clone();
            open_folder(&mut context.covers.library, &path);
            return Some(self.redraw());
        }
        if let Some(item) = self.item_at(x, y, context)
            && let Some(Item::Group { group, .. }) = context.covers.library.items.get(item)
        {
            self.before_group = Some((self.top_row, self.past_head));
            let group = group.clone();
            open_group(&mut context.covers.library, Some(group));
            return Some(self.redraw());
        }
        None
    }
}
