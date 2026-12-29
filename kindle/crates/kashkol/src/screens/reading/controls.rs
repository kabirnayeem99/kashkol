//! What is over the page: the toolbar, the bar of a search, links and marked
//! words.

use reading_data::AppSettings;
use ui::reading::Tap;

use super::OpenBook;
use crate::clock::now;
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::reader::counted::NotePages;
use crate::reader::toolbar_state::ToolbarState;
use crate::screens::book_search::Bar;
use crate::screens::bookmarks::{self, PlaceFinder};
use crate::screens::links;
use crate::screens::words::Words;
use crate::screens::{Context, ScreenName, ScreenRequest, ShownBook, toolbar};

impl OpenBook {
    /// The words on the card of a note or an address. For the tests.
    /// The words last copied, for the tests.
    #[doc(hidden)]
    pub fn copied_text(&self) -> &str {
        self.words.copied()
    }

    #[doc(hidden)]
    pub fn card_text(&self) -> Option<String> {
        self.links.card_text()
    }

    pub(super) fn toolbar_state<'a>(&'a self, notes: &'a NotePages) -> ToolbarState<'a> {
        ToolbarState {
            language: &self.language,
            page: self.page,
            pages: self.pages,
            chapters: &self.chapters,
            preparing: self
                .section_only
                .as_ref()
                .map(|_| (self.beside(false).is_some(), self.beside(true).is_some())),
            marked: self
                .record
                .as_ref()
                .zip(self.place_finder())
                .map(|(record, p)| self.toolbar && bookmarks::is_bookmarked(record, p, self.page)),
            pace: self.pace,
            fixed: self.fixed.is_some(),
            notes,
        }
    }

    /// How the bookmarks' places are told.
    pub(super) fn place_finder(&self) -> Option<PlaceFinder<'_>> {
        match &self.document {
            Some(document) => Some(PlaceFinder::Laid(document)),
            None => self.fixed.as_ref().map(|_| PlaceFinder::Fixed),
        }
    }

    pub fn toolbar_open(&self) -> bool {
        self.toolbar
    }

    pub(super) fn show_toolbar(&mut self, open: bool) -> ScreenRequest {
        self.toolbar = open;
        self.bar_changed = true;
        self.touch_pages();
        ScreenRequest::Update(Refresh::Partial)
    }

    /// Goes where the toolbar says, and stays open.
    fn browse(&mut self, page: u32) -> ScreenRequest {
        if page == self.page {
            return ScreenRequest::Nothing;
        }
        self.go_to(page);
        self.changed = false;
        self.toolbar = true;
        ScreenRequest::Redraw(Refresh::Partial)
    }

    pub(super) fn toggle_bookmark(&mut self, settings: &AppSettings) -> ScreenRequest {
        let chapter = self.chapter_title().to_owned();
        let finder = match &self.document {
            Some(document) => Some(PlaceFinder::Laid(document)),
            None => self.fixed.as_ref().map(|_| PlaceFinder::Fixed),
        };
        if let (Some(record), Some(finder)) = (&mut self.record, finder) {
            let offset = settings.offset_minutes(now());
            bookmarks::toggle(record, finder, self.page, &chapter, offset);
        }
        self.show_toolbar(true)
    }

    /// A tap on the bar of a search's results.
    pub(super) fn found_tap(
        &mut self,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        // Its results are in chapters that may not be there.
        if self.section_only.is_some() {
            return None;
        }
        let mut found = self.found.take()?;
        let bar = found.tap(self, x, y, context);
        if !matches!(bar, Some(Bar::Closed)) {
            self.found = Some(found);
        }
        Some(match bar? {
            Bar::Moved | Bar::Closed => {
                self.changed = false;
                ScreenRequest::Redraw(Refresh::Partial)
            }
            Bar::List(screen) => ScreenRequest::Push(screen),
        })
    }

    pub(super) fn toolbar_tap(&mut self, x: i32, y: i32, metrics: &ScreenMetrics) -> ScreenRequest {
        if let Some(tap) = self.bar.hit(x, y) {
            return self.toolbar_act(tap);
        }
        if toolbar::areas(metrics).iter().any(|a| a.contains(x, y)) {
            ScreenRequest::Nothing
        } else {
            self.show_toolbar(false)
        }
    }

    /// What is being prepared gives way to what was asked for.
    fn touch_pages(&mut self) {
        if let Some(fixed) = &mut self.fixed {
            fixed.touched();
        }
    }

    pub(super) fn toolbar_act(&mut self, tap: Tap) -> ScreenRequest {
        self.touch_pages();
        match tap {
            Tap::Back => ScreenRequest::Back,
            Tap::Appearance => ScreenRequest::Open(ScreenName::Appearance),
            Tap::Contents => ScreenRequest::Open(ScreenName::Contents),
            Tap::Search => ScreenRequest::Open(ScreenName::BookSearch),
            Tap::QuickPanel => ScreenRequest::Open(ScreenName::QuickPanel),
            Tap::Previous | Tap::Next if self.section_only.is_some() => {
                let Some(number) = self.beside(tap == Tap::Next) else {
                    return ScreenRequest::Nothing;
                };
                if !self.show_section(number, false) {
                    return self.lost().unwrap_or(ScreenRequest::Nothing);
                }
                self.mark_place_unsaved();
                ScreenRequest::Redraw(Refresh::Partial)
            }
            Tap::Previous => {
                let page = self.toolbar_state(&self.notes).previous();
                page.map_or(ScreenRequest::Nothing, |p| self.browse(p))
            }
            Tap::Next => {
                let page = self.toolbar_state(&self.notes).next();
                page.map_or(ScreenRequest::Nothing, |p| self.browse(p))
            }
            Tap::Seek(permille) => {
                let page = self.toolbar_state(&self.notes).page_at(permille);
                self.browse(page)
            }
            // The three dots, as the design has them.
            Tap::Menu => ScreenRequest::Open(ScreenName::Statistics),
            // A tap's own business: see `tap`.
            Tap::Bookmark => ScreenRequest::Nothing,
        }
    }

    /// Does what a touch on a link, its card or the way back asks for.
    pub(super) fn follow(&mut self, act: links::Act) -> ScreenRequest {
        match act {
            links::Act::Redraw => {
                // No whole book is on its way for the note.
                if self
                    .section_only
                    .as_ref()
                    .is_some_and(|p| p.failed || p.low)
                {
                    self.links.give_up();
                }
                ScreenRequest::Update(Refresh::Partial)
            }
            links::Act::Forget => ScreenRequest::Update(Refresh::Partial),
            links::Act::Copy(text) => {
                self.words.copy(text);
                ScreenRequest::Update(Refresh::Partial)
            }
            links::Act::Toast(toast) => {
                self.toast = Some(toast);
                ScreenRequest::Redraw(Refresh::Partial)
            }
            links::Act::Return(to) => {
                self.reach(&to);
                self.lost().unwrap_or(ScreenRequest::Redraw(Refresh::Page))
            }
            links::Act::Go(to) => {
                let from = self.document.as_ref().and_then(|d| d.place(self.page).ok());
                let was = (self.section_only.as_ref().map(|p| p.number), self.page);
                if !self.reach(&to) {
                    self.toast = Some(links::BROKEN);
                } else if let Some(from) = from
                    && was != (self.section_only.as_ref().map(|p| p.number), self.page)
                {
                    let mut links = std::mem::take(&mut self.links);
                    links.jumped(from, |last| self.shows(last));
                    self.links = links;
                }
                self.lost().unwrap_or(ScreenRequest::Redraw(Refresh::Page))
            }
        }
    }

    /// Lets `words` act on the book it belongs to.
    pub(super) fn ask<T>(&mut self, f: impl FnOnce(&mut Words, &mut dyn ShownBook) -> T) -> T {
        let mut words = std::mem::take(&mut self.words);
        let result = f(&mut words, self);
        self.words = words;
        result
    }
}
