//! The only section laid out, the ones beside it, and going to a place.

use kashkol_engine::{Document, WhichSection};

use super::OpenBook;
use super::open::{count, words};
use crate::screens::ScreenRequest;
use crate::screens::busy::Busy;

impl OpenBook {
    /// The number of the section after or before the only one laid out.
    pub(super) fn beside(&self, forward: bool) -> Option<usize> {
        let part = self.section_only.as_ref()?;
        let number = if forward {
            part.number + 1
        } else {
            part.number - 1
        };
        (1..=part.count).contains(&number).then_some(number)
    }

    /// Lays out another section instead, and goes to its start or end. If it
    /// cannot, the one in view comes back; if that cannot either, there is no
    /// document: see [`Reading::lost`].
    pub(super) fn show_section(&mut self, number: usize, at_end: bool) -> bool {
        let Some(part) = &mut self.section_only else {
            return false;
        };
        let at = self.document.as_ref().and_then(|d| d.place(self.page).ok());
        // One book at a time in memory.
        self.document = None;
        let open = |which| {
            Document::open_section(&self.path, &self.style, &self.language, self.dom, which)
                .ok()
                .flatten()
                .and_then(|d| Some((count(&d).ok()?, d)))
        };
        let (opened, moved) = match open(WhichSection::Number(number)) {
            Some(opened) => (Some(opened), true),
            None => (open(WhichSection::Number(part.number)), false),
        };
        let Some((pages, document)) = opened else {
            return false;
        };
        if moved {
            part.number = number;
            self.page = if at_end { pages.saturating_sub(1) } else { 0 };
        } else {
            let page = at.and_then(|p| document.page_of_place(&p));
            self.page = page.unwrap_or(0).min(pages.saturating_sub(1));
        }
        self.pages = pages;
        self.document = Some(document);
        self.forget_pages();
        moved
    }

    /// What takes the screen's place when the book can no longer be shown.
    /// Its place is saved as this screen goes.
    pub(super) fn lost(&self) -> Option<ScreenRequest> {
        self.document.is_none().then(|| {
            ScreenRequest::Replace(Box::new(Busy {
                message: words(&kashkol_engine::Error::Engine).into(),
                detail: String::new(),
                close: true,
            }))
        })
    }

    /// Nothing drawn or selected before holds for the pages now.
    pub(super) fn forget_pages(&mut self) {
        self.ready = None;
        self.gave_up = None;
        self.spare = Vec::new();
        self.words.forget_layout();
        self.mark.forget_layout();
    }

    /// Goes to a place or a link of the book, in whatever section it is.
    pub(super) fn reach(&mut self, to: &str) -> bool {
        let number = self.section_only.as_ref().map(|p| p.number);
        if let Some(section) = kashkol_engine::section_of(to)
            && number.is_some_and(|n| n != section)
            && !self.show_section(section, false)
        {
            return false;
        }
        let Some(page) = self.document.as_ref().and_then(|d| d.page_of_place(to)) else {
            return false;
        };
        self.page = page.min(self.pages.saturating_sub(1));
        self.words.page_changed();
        self.mark_place_unsaved();
        true
    }

    /// Whether a place is on the page shown.
    pub(super) fn shows(&self, place: &str) -> bool {
        let section = kashkol_engine::section_of(place);
        self.section_only
            .as_ref()
            .is_none_or(|p| section == Some(p.number))
            && self.document.as_ref().and_then(|d| d.page_of_place(place)) == Some(self.page)
    }
}
