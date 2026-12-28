//! The book as the screens over it see it.

use std::path::Path;

use kashkol_engine::{Document, Look};

use super::Reading;
use super::open::{black_on_white, chapters_of, count};
use crate::canvas::Rect;
use crate::screens::book_search::Found;
use crate::screens::pages::FixedView;
use crate::screens::{Book, Preparation, Refresh};

impl Book for Reading {
    fn path(&self) -> &Path {
        &self.path
    }

    fn language(&self) -> &str {
        &self.language
    }

    fn page(&self) -> u32 {
        self.page
    }

    fn pages(&self) -> u32 {
        self.pages
    }

    fn chapter_title(&self) -> &str {
        self.chapter(self.page)
            .map_or("", |c| self.chapters[c].1.as_str())
    }

    fn page_area(&self) -> Rect {
        self.area
    }

    fn document(&self) -> Option<&Document> {
        self.document.as_ref()
    }

    fn sidecar(&mut self) -> Option<&mut reading_data::Book> {
        self.place.as_mut()
    }

    fn go_to(&mut self, page: u32) {
        let page = page.min(self.pages.saturating_sub(1));
        if page != self.page {
            self.forward = page > self.page;
            self.page = page;
            self.changed = true;
            // Chosen on a screen over the toolbar.
            self.toolbar = false;
            self.words.page_changed();
            self.links.page_changed();
            if let Some(fixed) = &mut self.fixed {
                fixed.go_to(page);
                self.awaited = (!fixed.ready(page)).then_some(Refresh::Partial);
            }
            self.note_place();
        }
    }

    fn contents(&self) -> Vec<kashkol_engine::Chapter> {
        match (&self.document, &self.fixed) {
            (Some(document), _) => document.contents().unwrap_or_default(),
            (None, Some(fixed)) => fixed
                .contents()
                .iter()
                .map(|e| kashkol_engine::Chapter {
                    depth: e.depth,
                    page: e.page,
                    title: e.title.clone(),
                    place: (e.page + 1).to_string(),
                })
                .collect(),
            (None, None) => Vec::new(),
        }
    }

    fn page_of_place(&self, place: &str) -> Option<u32> {
        self.places()?.page_of(place)
    }

    fn fixed_view(&self) -> Option<FixedView> {
        self.fixed.as_ref().map(|f| f.view())
    }

    fn page_ready(&mut self) -> bool {
        let Some(fixed) = &mut self.fixed else {
            return false;
        };
        fixed.collect(self.page);
        fixed.ready(self.page)
    }

    fn set_fixed_view(&mut self, view: FixedView) {
        let Some(fixed) = &mut self.fixed else {
            return;
        };
        fixed.set_view(view, self.page);
        self.awaited = (!fixed.ready(self.page)).then_some(Refresh::Partial);
        if let Some(place) = &mut self.place {
            fixed.keep(place);
            self.unsaved = true;
        }
        self.changed = true;
    }

    fn show_found(&mut self, found: Found) {
        self.found = Some(found);
        self.toolbar = false;
        self.changed = true;
    }

    fn look(&self) -> &Look {
        &self.look
    }

    fn fonts_forced(&self) -> bool {
        self.document
            .as_ref()
            .is_some_and(Document::book_fonts_forced)
    }

    fn set_look(&mut self, look: Look) -> bool {
        let Some(document) = &self.document else {
            return false;
        };
        let look = black_on_white(look);
        let at = document.place(self.page).ok();
        if !self.chapter_first(&look, at.as_deref()) {
            let Some(document) = &self.document else {
                return false;
            };
            if document.set_look(&look).is_err() {
                return false;
            }
        }
        let Some(document) = &self.document else {
            return false;
        };
        let Ok(pages) = count(document) else {
            return false;
        };
        let page = at.and_then(|p| document.page_of_place(&p));
        self.chapters = chapters_of(document);
        self.look = look;
        self.pages = pages;
        self.page = page.unwrap_or(self.page).min(pages.saturating_sub(1));
        self.ready = None;
        self.gave_up = None;
        self.spare = Vec::new();
        self.changed = true;
        self.words.page_changed();
        // The second process is laying out the old look.
        if let Some(part) = &mut self.part {
            part.job = None;
            part.failed = false;
            part.ready = false;
        }
        self.tell_forced_fonts();
        true
    }

    fn preparing(&self) -> Option<Preparation> {
        self.part.as_ref().map(|p| {
            if p.failed {
                Preparation::Failed
            } else {
                Preparation::Running
            }
        })
    }

    fn take_changed(&mut self) -> bool {
        let looked = self.words.end_lookup();
        std::mem::take(&mut self.changed) || looked
    }
}
