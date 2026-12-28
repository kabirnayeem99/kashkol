//! What is over the page: the toolbar, the bar of a search, links and marked
//! words.

use reading_data::AppSettings;
use ui::reading::Tap;

use super::Reading;
use crate::layout::Layout;
use crate::screens::book_search::Bar;
use crate::screens::bookmarks::{self, Places};
use crate::screens::links;
use crate::screens::settings::now;
use crate::screens::words::Words;
use crate::screens::{Book, Context, Outcome, Place, Refresh, toolbar};

impl Reading {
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

    pub(super) fn at(&self) -> toolbar::At<'_> {
        toolbar::At {
            language: &self.language,
            page: self.page,
            pages: self.pages,
            chapters: &self.chapters,
            preparing: self
                .part
                .as_ref()
                .map(|_| (self.beside(false).is_some(), self.beside(true).is_some())),
            marked: self
                .place
                .as_ref()
                .zip(self.places())
                .map(|(place, p)| self.toolbar && bookmarks::is_marked(place, p, self.page)),
            pace: self.pace,
            fixed: self.fixed.is_some(),
        }
    }

    /// How the bookmarks' places are told.
    pub(super) fn places(&self) -> Option<Places<'_>> {
        match &self.document {
            Some(document) => Some(Places::Laid(document)),
            None => self.fixed.as_ref().map(|_| Places::Fixed),
        }
    }

    pub fn toolbar_open(&self) -> bool {
        self.toolbar
    }

    pub(super) fn show_toolbar(&mut self, open: bool) -> Outcome {
        self.toolbar = open;
        self.bar_changed = true;
        self.touch_pages();
        Outcome::Update(Refresh::Partial)
    }

    /// Goes where the toolbar says, and stays open.
    fn browse(&mut self, page: u32) -> Outcome {
        if page == self.page {
            return Outcome::Nothing;
        }
        self.go_to(page);
        self.changed = false;
        self.toolbar = true;
        Outcome::Redraw(Refresh::Partial)
    }

    pub(super) fn toggle_bookmark(&mut self, settings: &AppSettings) -> Outcome {
        let chapter = self.chapter_title().to_owned();
        let places = match &self.document {
            Some(document) => Some(Places::Laid(document)),
            None => self.fixed.as_ref().map(|_| Places::Fixed),
        };
        if let (Some(place), Some(places)) = (&mut self.place, places) {
            let offset = settings.offset_minutes(now());
            bookmarks::toggle(place, places, self.page, &chapter, offset);
        }
        self.show_toolbar(true)
    }

    /// A tap on the bar of a search's results.
    pub(super) fn found_tap(&mut self, x: i32, y: i32, context: &mut Context) -> Option<Outcome> {
        // Its results are in chapters that may not be there.
        if self.part.is_some() {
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
                Outcome::Redraw(Refresh::Partial)
            }
            Bar::List(screen) => Outcome::Push(screen),
        })
    }

    pub(super) fn toolbar_tap(&mut self, x: i32, y: i32, layout: &Layout) -> Outcome {
        if let Some(tap) = self.bar.hit(x, y) {
            return self.toolbar_act(tap);
        }
        if toolbar::areas(layout).iter().any(|a| a.contains(x, y)) {
            Outcome::Nothing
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

    pub(super) fn toolbar_act(&mut self, tap: Tap) -> Outcome {
        self.touch_pages();
        match tap {
            Tap::Back => Outcome::Back,
            Tap::Appearance => Outcome::Open(Place::Appearance),
            Tap::Contents => Outcome::Open(Place::Contents),
            Tap::Search => Outcome::Open(Place::BookSearch),
            Tap::QuickPanel => Outcome::Open(Place::QuickPanel),
            Tap::Previous | Tap::Next if self.part.is_some() => {
                let Some(number) = self.beside(tap == Tap::Next) else {
                    return Outcome::Nothing;
                };
                if !self.show_chapter(number, false) {
                    return self.lost().unwrap_or(Outcome::Nothing);
                }
                self.note_place();
                Outcome::Redraw(Refresh::Partial)
            }
            Tap::Previous => {
                let page = self.at().previous();
                page.map_or(Outcome::Nothing, |p| self.browse(p))
            }
            Tap::Next => {
                let page = self.at().next();
                page.map_or(Outcome::Nothing, |p| self.browse(p))
            }
            Tap::Seek(permille) => {
                let page = self.at().page_at(permille);
                self.browse(page)
            }
            // The three dots, as the design has them.
            Tap::Menu => Outcome::Open(Place::Statistics),
            // A tap's own business: see `tap`.
            Tap::Bookmark => Outcome::Nothing,
        }
    }

    /// Does what a touch on a link, its card or the way back asks for.
    pub(super) fn follow(&mut self, act: links::Act) -> Outcome {
        match act {
            links::Act::Redraw => {
                // No whole book is on its way for the note.
                if self.part.as_ref().is_some_and(|p| p.failed || p.low) {
                    self.links.give_up();
                }
                Outcome::Update(Refresh::Partial)
            }
            links::Act::Forget => Outcome::Update(Refresh::Partial),
            links::Act::Copy(text) => {
                self.words.copy(text);
                Outcome::Update(Refresh::Partial)
            }
            links::Act::Notice(notice) => {
                self.notice = Some(notice);
                Outcome::Redraw(Refresh::Partial)
            }
            links::Act::Return(to) => {
                self.reach(&to);
                self.lost().unwrap_or(Outcome::Redraw(Refresh::Page))
            }
            links::Act::Go(to) => {
                let from = self.document.as_ref().and_then(|d| d.place(self.page).ok());
                let was = (self.part.as_ref().map(|p| p.number), self.page);
                if !self.reach(&to) {
                    self.notice = Some(links::BROKEN);
                } else if let Some(from) = from
                    && was != (self.part.as_ref().map(|p| p.number), self.page)
                {
                    let mut links = std::mem::take(&mut self.links);
                    links.jumped(from, |last| self.shows(last));
                    self.links = links;
                }
                self.lost().unwrap_or(Outcome::Redraw(Refresh::Page))
            }
        }
    }

    /// Lets `words` act on the book it belongs to.
    pub(super) fn ask<T>(&mut self, f: impl FnOnce(&mut Words, &mut dyn Book) -> T) -> T {
        let mut words = std::mem::take(&mut self.words);
        let result = f(&mut words, self);
        self.words = words;
        result
    }
}
