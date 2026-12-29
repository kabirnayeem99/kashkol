//! Saving the place, and telling the statistics what was read.

use std::path::Path;
use std::time::{Duration, Instant};

use kashkol_services::stats::Seen;
use kashkol_services::{Lane, Recording, Task};
use reading_data::{AppSettings, PageNumber, Place as Saved};

use super::{OpenBook, reading_line_height};
use crate::canvas::{Canvas, Rect};
use crate::clock::now;
use crate::reader::counted::NotePages;
use crate::reader::reading_time;
use crate::reader::section_log::LogEntry;
use crate::screens::Context;

/// An answer from the statistics later than this is not waited for.
const ANSWER_WAIT: Duration = Duration::from_secs(2);
/// The time left, on its way.
pub(super) type Asked = Task<Option<(u64, u64)>, ()>;

/// What was last told to the statistics.
pub(super) struct Timed {
    pub(super) page: u32,
    pub(super) pages: u32,
    pub(super) paused: bool,
}

impl OpenBook {
    /// Puts the chapter's title beside the place, for the library.
    pub(super) fn note_chapter(&mut self) {
        if self.peek {
            return;
        }
        // A section alone has no list of chapters: the saved title stays
        // until the whole book is there.
        if self.section_only.is_some() {
            return;
        }
        let chapter = self.chapter(self.page);
        if let Some(place) = &mut self.record {
            place.set_chapter_title(chapter.map_or("", |c| &self.chapters[c].1));
            place.set_pages(self.pages);
        }
    }

    /// Tells the statistics what was read before the pages could be counted.
    pub(super) fn tell_log(&mut self, lane: &Lane<Recording>) {
        let Some(document) = &self.document else {
            return;
        };
        let mut unended = None;
        let log = self.log.take();
        let told = log
            .entries()
            .iter()
            .map(|(at, entry)| {
                let seen = match entry {
                    LogEntry::Shown(place) => match document.page_of_place(place) {
                        Some(page) => {
                            unended = Some((page, false));
                            Seen::Page(page + 1)
                        }
                        None => {
                            unended = None;
                            Seen::Unknown
                        }
                    },
                    LogEntry::Hidden => {
                        if let Some((_, paused)) = &mut unended {
                            *paused = true;
                        }
                        Seen::Hidden
                    }
                    LogEntry::Opened => {
                        unended = None;
                        Seen::Opened
                    }
                };
                (*at, seen)
            })
            .collect();
        let file = log.file().map(Path::to_owned);
        let details = self.details.clone();
        drop(reading_time::replay(
            lane,
            self.path.clone(),
            details,
            self.pages,
            told,
            file,
            now(),
        ));
        self.timed = unended.map(|(page, paused)| Timed {
            page,
            pages: self.pages,
            paused,
        });
    }

    /// Marks the place as changed. It is written later, in idle time.
    pub(super) fn mark_place_unsaved(&mut self) {
        self.peek = false;
        if let Some(data) = self.again.take()
            && let Some(path) = self.path.to_str()
        {
            // Only the library's first place depends on it.
            let _ = reading_data::set_read_again(&data, path, true);
        }
        self.note_chapter();
        if let (Some(fixed), Some(place)) = (&self.fixed, &mut self.record) {
            let read = f64::from(self.page + 1) / f64::from(self.pages.max(1));
            place.set_place(&Saved::Page(PageNumber::of_index(self.page)), read);
            fixed.keep(place);
            self.unsaved = true;
            return;
        }
        let (Some(place), Some(document)) = (&mut self.record, &self.document) else {
            return;
        };
        let Ok(xpointer) = document.place(self.page) else {
            return;
        };
        if xpointer.is_empty() {
            return;
        }
        let at = Saved::Xpointer {
            xpointer,
            dom_version: document.dom_version(),
        };
        // Of a section alone no share of the book is known: the old one stays.
        let read = match self.section_only {
            Some(_) => f64::NAN,
            None => f64::from(self.page + 1) / f64::from(self.pages.max(1)),
        };
        place.set_place(&at, read);
        self.unsaved = true;
    }

    /// Keeps the share of the book read without its notes, for the library.
    pub(super) fn note_share(&mut self, settings: &AppSettings) {
        let share = (self.section_only.is_none() && settings.leave_out_notes)
            .then(|| self.notes.share(self.page, self.pages))
            .filter(|_| self.notes != NotePages::default());
        if let Some(record) = &mut self.record {
            record.set_share_without_notes(share);
        }
    }

    /// Asks how long the rest will take, after the page shown has been told
    /// to the statistics.
    pub(super) fn ask_time_left(&mut self, context: &Context) {
        let Some(services) = &context.shared.workers else {
            return;
        };
        let next = self.chapters.iter().map(|c| c.0).find(|&p| p > self.page);
        let after = |end: u32| end.saturating_sub(self.page + 1);
        let notes = self.notes_left_out(&context.shared.settings);
        let book = notes.left(self.page, self.pages);
        let chapter = after(next.unwrap_or(self.pages));
        let task = reading_time::time_left(&services.statistics, chapter, book);
        self.asked = Some((task, Instant::now(), book));
    }

    /// Takes the answer if it has come. The line is drawn again only when
    /// it had no times before: after that they wait for the next page.
    pub(super) fn hear_time_left(
        &mut self,
        canvas: &mut Canvas,
        context: &mut Context,
    ) -> Option<Rect> {
        let &(ref task, at, pages) = self.asked.as_ref()?;
        let Some(left) = task.try_take() else {
            if at.elapsed() > ANSWER_WAIT {
                self.asked = None;
            }
            return None;
        };
        self.asked = None;
        let first = self.left.is_none() && left.is_some();
        self.left = left;
        // The last page has nothing left to tell the pace by.
        match left {
            Some((_, seconds)) if pages > 0 => self.pace = Some(seconds as f64 / f64::from(pages)),
            Some(_) => {}
            None => self.pace = None,
        }
        let settings = &context.shared.settings;
        let told = settings.status_chapter_left || settings.status_book_left;
        let covered = self.toolbar || self.found.is_some() || self.toast.is_some();
        if !first || !told || covered || self.words.is_over() {
            return None;
        }
        self.draw_reading_line(canvas, context);
        let metrics = context.metrics;
        let height = reading_line_height(&metrics);
        Some(Rect::new(
            0,
            metrics.screen.height - height,
            metrics.screen.width,
            height,
        ))
    }
}
